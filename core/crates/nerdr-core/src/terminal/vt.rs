use ghostty_sys::*;
use std::ptr;

/// Enough history for an agent's `read`; the library default is one page.
const SCROLLBACK_MAX_BYTES: usize = 16 * 1024 * 1024;

struct Effects {
    replies: Vec<u8>,
}

/// One libghostty terminal. Lives and dies on the terminal thread.
pub struct Vt {
    term: GhosttyTerminal,
    cols: u16,
    rows: u16,
    effects: Box<Effects>,
}

extern "C" fn write_pty(
    _: GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    data: *const u8,
    len: usize,
) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    effects
        .replies
        .extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
}

impl Vt {
    pub fn new(cols: u16, rows: u16) -> Vt {
        let mut term: GhosttyTerminal = ptr::null_mut();
        let mut effects = Box::new(Effects {
            replies: Vec::new(),
        });
        unsafe {
            let r = ghostty_terminal_new(ptr::null(), &mut term, cols, rows);
            assert_eq!(r, GHOSTTY_SUCCESS, "ghostty_terminal_new");
            let userdata = &mut *effects as *mut Effects as *const std::ffi::c_void;
            let write: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void, *const u8, usize) =
                write_pty;
            let limit = SCROLLBACK_MAX_BYTES;
            for (option, value) in [
                (GHOSTTY_TERMINAL_OPT_USERDATA, userdata),
                (
                    GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                    write as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                    &limit as *const usize as *const std::ffi::c_void,
                ),
            ] {
                assert_eq!(ghostty_terminal_set(term, option, value), GHOSTTY_SUCCESS);
            }
        }
        Vt {
            term,
            cols,
            rows,
            effects,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> &mut Vec<u8> {
        unsafe { ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) };
        &mut self.effects.replies
    }

    pub fn text(&self, lines: Option<u32>) -> String {
        let text = match lines {
            None => self.format(Some(self.active_selection())),
            Some(_) => self.format(None),
        };
        match lines {
            None => text,
            Some(n) => {
                let all: Vec<&str> = text.lines().collect();
                all[all.len().saturating_sub(n as usize)..].join("\n")
            }
        }
    }

    fn active_selection(&self) -> GhosttySelection {
        let point = |x: u16, y: u32| GhosttyPoint {
            tag: GHOSTTY_POINT_TAG_ACTIVE,
            value: GhosttyPointValue {
                coordinate: GhosttyPointCoordinate { x, y },
            },
        };
        let mut selection = GhosttySelection::default();
        unsafe {
            let a = ghostty_terminal_grid_ref(self.term, point(0, 0), &mut selection.start);
            let b = ghostty_terminal_grid_ref(
                self.term,
                point(self.cols - 1, self.rows as u32 - 1),
                &mut selection.end,
            );
            assert_eq!((a, b), (GHOSTTY_SUCCESS, GHOSTTY_SUCCESS));
        }
        selection
    }

    fn format(&self, selection: Option<GhosttySelection>) -> String {
        let mut formatter: GhosttyFormatter = ptr::null_mut();
        unsafe {
            let r = ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.term);
            assert_eq!(r, GHOSTTY_SUCCESS, "ghostty_formatter_terminal_new");
            // A line the terminal wrapped is one line for a reader that is not a screen.
            let unwrap = true;
            let r = ghostty_formatter_set(
                formatter,
                GHOSTTY_FORMATTER_OPT_UNWRAP,
                &unwrap as *const bool as *const std::ffi::c_void,
            );
            assert_eq!(r, GHOSTTY_SUCCESS, "formatter unwrap");
            if let Some(s) = &selection {
                let r = ghostty_formatter_set(
                    formatter,
                    GHOSTTY_FORMATTER_OPT_SELECTION,
                    s as *const GhosttySelection as *const std::ffi::c_void,
                );
                assert_eq!(r, GHOSTTY_SUCCESS, "formatter selection");
            }
            let mut needed = 0usize;
            let r = ghostty_formatter_format_buf(formatter, ptr::null_mut(), 0, &mut needed);
            let mut buf = vec![0u8; needed];
            if r == GHOSTTY_OUT_OF_SPACE {
                let mut written = 0usize;
                let r = ghostty_formatter_format_buf(
                    formatter,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut written,
                );
                assert_eq!(r, GHOSTTY_SUCCESS, "format");
                buf.truncate(written);
            } else {
                assert_eq!(r, GHOSTTY_SUCCESS, "format size");
                buf.clear();
            }
            ghostty_formatter_free(formatter);
            String::from_utf8_lossy(&buf).into_owned()
        }
    }
}

impl Drop for Vt {
    fn drop(&mut self) {
        unsafe { ghostty_terminal_free(self.term) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_attributes_are_answered_without_a_client() {
        let mut vt = Vt::new(80, 24);
        let reply = vt.feed(b"\x1b[c").clone();
        assert!(reply.starts_with(b"\x1b[?"), "{reply:?}");
    }

    fn numbered(n: u32) -> Vt {
        let mut vt = Vt::new(80, 24);
        for i in 1..=n {
            vt.feed(format!("line {i}\r\n").as_bytes());
        }
        vt
    }

    #[test]
    fn the_last_lines_of_history_and_screen() {
        let text = numbered(30).text(Some(3));
        assert_eq!(text, "line 28\nline 29\nline 30");
    }

    #[test]
    fn without_lines_it_is_the_visible_screen() {
        let text = numbered(30).text(None);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            (lines.first().copied(), lines.last().copied()),
            (Some("line 8"), Some("line 30"))
        );
    }

    #[test]
    fn a_soft_wrapped_line_is_one_line() {
        let mut vt = Vt::new(20, 5);
        let long = "word ".repeat(10);
        vt.feed(long.trim_end().as_bytes());
        vt.feed(b"\r\nnext");
        assert_eq!(vt.text(Some(10)), format!("{}\nnext", long.trim_end()));
        assert_eq!(vt.text(None), format!("{}\nnext", long.trim_end()));
    }

    #[test]
    fn a_hard_line_break_stays() {
        let mut vt = Vt::new(20, 5);
        vt.feed(b"one\r\ntwo");
        assert_eq!(vt.text(Some(10)), "one\ntwo");
    }

    #[test]
    fn asking_for_more_lines_than_exist_gives_everything() {
        let text = numbered(30).text(Some(1000));
        assert_eq!(text.lines().count(), 30);
        assert!(text.starts_with("line 1\n"));
    }
}
