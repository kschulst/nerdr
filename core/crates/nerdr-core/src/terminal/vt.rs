use super::display::Display;
use super::foreground::path_from_pwd;
use super::history::History;
use super::input::Encoders;
use super::render::{render_hold, Renderer};
use super::Event;
use ghostty_sys::*;
use nerdr_core_protocol::terminal::{State, Status, StatusKind};
use std::ptr;

/// Enough history for an agent's `read`; the library default is one page.
const SCROLLBACK_MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct Effects {
    pub(super) replies: Vec<u8>,
    size: GhosttySizeReportSize,
    scheme: Option<GhosttyColorScheme>,
    pub(super) renderer: Renderer,
    pub(super) history: History,
    events: Vec<Event>,
    /// `terminal.input` calls taken so far; see `Event::Status`.
    pub(super) inputs: u64,
}

/// Below this perceived luminance a background counts as dark.
const DARK_BELOW: f64 = 0.5;
const REPORT_COLOR_SCHEME_MODE: GhosttyMode = 2031;

/// One libghostty terminal. Lives and dies on the terminal thread.
pub struct Vt {
    pub(super) term: GhosttyTerminal,
    pub(super) cols: u16,
    pub(super) rows: u16,
    pub(super) effects: Box<Effects>,
    pub(super) encoders: Encoders,
}

extern "C" fn report_size(
    _: GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    out: *mut GhosttySizeReportSize,
) -> bool {
    let effects = unsafe { &*(userdata as *const Effects) };
    unsafe { *out = effects.size };
    true
}

extern "C" fn report_scheme(
    _: GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    out: *mut GhosttyColorScheme,
) -> bool {
    let effects = unsafe { &*(userdata as *const Effects) };
    match effects.scheme {
        Some(scheme) => {
            unsafe { *out = scheme };
            true
        }
        None => false,
    }
}

extern "C" fn bell(_: GhosttyTerminal, userdata: *mut std::ffi::c_void) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    effects.events.push(Event::Bell);
}

fn string_data(term: GhosttyTerminal, data: GhosttyTerminalData) -> String {
    let mut s = GhosttyString::default();
    let r = unsafe { ghostty_terminal_get(term, data, &mut s as *mut _ as *mut std::ffi::c_void) };
    if r != GHOSTTY_SUCCESS || s.ptr.is_null() {
        return String::new();
    }
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.ptr, s.len) }).into_owned()
}

extern "C" fn title_changed(term: GhosttyTerminal, userdata: *mut std::ffi::c_void) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    effects
        .events
        .push(Event::Title(string_data(term, GHOSTTY_TERMINAL_DATA_TITLE)));
}

extern "C" fn pwd_changed(term: GhosttyTerminal, userdata: *mut std::ffi::c_void) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    let raw = string_data(term, GHOSTTY_TERMINAL_DATA_PWD);
    if let Some(path) = path_from_pwd(&raw) {
        effects.events.push(Event::Cwd(path));
    }
}

fn text(s: &GhosttyString) -> Option<String> {
    if s.ptr.is_null() || s.len == 0 {
        return None;
    }
    Some(String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.ptr, s.len) }).into_owned())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `Some(None)` is a `clear`, and `None` a report this core does not know how to read.
fn status_of(
    state: GhosttyProgramStatusState,
    kind: GhosttyProgramStatusKind,
    [app, title, message]: [Option<String>; 3],
) -> Option<Option<Status>> {
    let state = match state {
        GHOSTTY_PROGRAM_STATUS_STATE_IDLE => State::Idle,
        GHOSTTY_PROGRAM_STATUS_STATE_WORKING => State::Working,
        GHOSTTY_PROGRAM_STATUS_STATE_DONE => State::Done,
        GHOSTTY_PROGRAM_STATUS_STATE_BLOCKED => State::Blocked,
        GHOSTTY_PROGRAM_STATUS_STATE_ERROR => State::Error,
        GHOSTTY_PROGRAM_STATUS_STATE_CLEAR => return Some(None),
        _ => return None,
    };
    let kind = match kind {
        GHOSTTY_PROGRAM_STATUS_KIND_PERMISSION => Some(StatusKind::Permission),
        GHOSTTY_PROGRAM_STATUS_KIND_QUESTION => Some(StatusKind::Question),
        GHOSTTY_PROGRAM_STATUS_KIND_AUTH => Some(StatusKind::Auth),
        _ => None,
    };
    Some(Some(Status {
        state,
        kind,
        message,
        title,
        app,
        changed: 0,
    }))
}

/// Only the root record, which is the program itself, is kept: `Terminal.status` is one value.
extern "C" fn program_status(
    _: GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    report: *const GhosttyTerminalProgramStatus,
) {
    let (effects, report) = unsafe { (&mut *(userdata as *mut Effects), &*report) };
    if report.id.len != 0 {
        return;
    }
    let texts = [&report.app, &report.title, &report.message].map(text);
    if let Some(mut status) = status_of(report.state, report.kind, texts) {
        if let Some(status) = &mut status {
            status.changed = now_ms();
        }
        effects.events.push(Event::Status {
            status,
            after_inputs: effects.inputs,
        });
    }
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
    pub fn new(cols: u16, rows: u16, display: &Display) -> Vt {
        let mut term: GhosttyTerminal = ptr::null_mut();
        let mut effects = Box::new(Effects {
            replies: Vec::new(),
            size: GhosttySizeReportSize::default(),
            scheme: None,
            renderer: Renderer::new(),
            history: History::new(),
            events: Vec::new(),
            inputs: 0,
        });
        unsafe {
            let r = ghostty_terminal_new(ptr::null(), &mut term, cols, rows);
            assert_eq!(r, GHOSTTY_SUCCESS, "ghostty_terminal_new");
            let userdata = &mut *effects as *mut Effects as *const std::ffi::c_void;
            let write: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void, *const u8, usize) =
                write_pty;
            let size: extern "C" fn(
                GhosttyTerminal,
                *mut std::ffi::c_void,
                *mut GhosttySizeReportSize,
            ) -> bool = report_size;
            let scheme: extern "C" fn(
                GhosttyTerminal,
                *mut std::ffi::c_void,
                *mut GhosttyColorScheme,
            ) -> bool = report_scheme;
            let hold: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void, bool) = render_hold;
            let bell_callback: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void) = bell;
            let title_callback: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void) =
                title_changed;
            let pwd_callback: extern "C" fn(GhosttyTerminal, *mut std::ffi::c_void) = pwd_changed;
            let status_callback: extern "C" fn(
                GhosttyTerminal,
                *mut std::ffi::c_void,
                *const GhosttyTerminalProgramStatus,
            ) = program_status;
            let limit = SCROLLBACK_MAX_BYTES;
            for (option, value) in [
                (GHOSTTY_TERMINAL_OPT_USERDATA, userdata),
                (
                    GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                    write as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_BELL,
                    bell_callback as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
                    title_callback as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
                    pwd_callback as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS,
                    status_callback as *const std::ffi::c_void,
                ),
                (GHOSTTY_TERMINAL_OPT_SIZE, size as *const std::ffi::c_void),
                (
                    GHOSTTY_TERMINAL_OPT_COLOR_SCHEME,
                    scheme as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
                    hold as *const std::ffi::c_void,
                ),
                (
                    GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                    &limit as *const usize as *const std::ffi::c_void,
                ),
            ] {
                assert_eq!(ghostty_terminal_set(term, option, value), GHOSTTY_SUCCESS);
            }
        }
        let mut vt = Vt {
            term,
            cols,
            rows,
            effects,
            encoders: Encoders::new(),
        };
        vt.effects.size.columns = cols;
        vt.effects.size.rows = rows;
        vt.apply_display(display);
        vt
    }

    /// Replies are for the PTY, as with `feed`.
    pub fn resize(&mut self, cols: u16, rows: u16) -> &mut Vec<u8> {
        if (cols, rows) != (self.cols, self.rows) {
            self.effects.history.update(self.term);
            self.effects.history.renumber_on_next_update();
            self.cols = cols;
            self.rows = rows;
            self.effects.size.columns = cols;
            self.effects.size.rows = rows;
            self.resize_term();
            self.effects.history.update(self.term);
        }
        &mut self.effects.replies
    }

    pub fn set_display(&mut self, display: &Display) -> &mut Vec<u8> {
        let before = self.effects.scheme;
        self.apply_display(display);
        let reporting = {
            let mut config = GhosttyTerminalModeConfig {
                mode: REPORT_COLOR_SCHEME_MODE,
                value: false,
            };
            let r = unsafe {
                ghostty_terminal_get(
                    self.term,
                    GHOSTTY_TERMINAL_DATA_MODE,
                    &mut config as *mut _ as *mut std::ffi::c_void,
                )
            };
            r == GHOSTTY_SUCCESS && config.value
        };
        if let (true, Some(scheme)) = (reporting, self.effects.scheme) {
            if before != Some(scheme) {
                let mut buf = [0u8; 16];
                let mut written = 0usize;
                let r = unsafe {
                    ghostty_color_scheme_report_encode(
                        scheme,
                        buf.as_mut_ptr(),
                        buf.len(),
                        &mut written,
                    )
                };
                assert_eq!(r, GHOSTTY_SUCCESS, "color scheme report");
                self.effects.replies.extend_from_slice(&buf[..written]);
            }
        }
        &mut self.effects.replies
    }

    fn apply_display(&mut self, display: &Display) {
        fn set(
            term: GhosttyTerminal,
            option: GhosttyTerminalOption,
            value: *const GhosttyColorRgb,
        ) {
            let r = unsafe { ghostty_terminal_set(term, option, value.cast()) };
            assert_eq!(r, GHOSTTY_SUCCESS, "color option {option}");
        }
        let or_null =
            |c: &Option<GhosttyColorRgb>| c.as_ref().map_or(ptr::null(), |c| c as *const _);
        set(
            self.term,
            GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND,
            or_null(&display.foreground),
        );
        set(
            self.term,
            GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND,
            or_null(&display.background),
        );
        set(
            self.term,
            GHOSTTY_TERMINAL_OPT_COLOR_CURSOR,
            or_null(&display.cursor),
        );
        if display.palette.is_empty() {
            set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, ptr::null());
        } else {
            let mut palette = [GhosttyColorRgb::default(); 256];
            unsafe { ghostty_color_palette_default(palette.as_mut_ptr()) };
            let n = display.palette.len().min(256);
            palette[..n].copy_from_slice(&display.palette[..n]);
            set(
                self.term,
                GHOSTTY_TERMINAL_OPT_COLOR_PALETTE,
                palette.as_ptr(),
            );
        }
        self.effects.scheme = display.background.map(|bg| {
            if unsafe { ghostty_color_perceived_luminance(&bg) } < DARK_BELOW {
                GHOSTTY_COLOR_SCHEME_DARK
            } else {
                GHOSTTY_COLOR_SCHEME_LIGHT
            }
        });
        self.effects.size.cell_width = display.cell_px.0;
        self.effects.size.cell_height = display.cell_px.1;
        self.resize_term();
    }

    fn resize_term(&mut self) {
        let size = self.effects.size;
        let r = unsafe {
            ghostty_terminal_resize(
                self.term,
                self.cols,
                self.rows,
                size.cell_width,
                size.cell_height,
            )
        };
        assert_eq!(r, GHOSTTY_SUCCESS, "ghostty_terminal_resize");
    }

    #[cfg(test)]
    pub(super) fn set_scrollback_limit(&mut self, bytes: usize) {
        let r = unsafe {
            ghostty_terminal_set(
                self.term,
                GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                &bytes as *const usize as *const std::ffi::c_void,
            )
        };
        assert_eq!(r, GHOSTTY_SUCCESS);
    }

    pub fn feed(&mut self, bytes: &[u8]) -> &mut Vec<u8> {
        unsafe { ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) };
        self.effects.history.update(self.term);
        &mut self.effects.replies
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        super::coalesce(std::mem::take(&mut self.effects.events))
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
    use nerdr_core_protocol::input::InputEvent;

    #[test]
    fn device_attributes_are_answered_without_a_client() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let reply = vt.feed(b"\x1b[c").clone();
        assert!(reply.starts_with(b"\x1b[?"), "{reply:?}");
    }

    fn numbered(n: u32) -> Vt {
        let mut vt = Vt::new(80, 24, &Display::default());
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
        let mut vt = Vt::new(20, 5, &Display::default());
        let long = "word ".repeat(10);
        vt.feed(long.trim_end().as_bytes());
        vt.feed(b"\r\nnext");
        assert_eq!(vt.text(Some(10)), format!("{}\nnext", long.trim_end()));
        assert_eq!(vt.text(None), format!("{}\nnext", long.trim_end()));
    }

    #[test]
    fn a_hard_line_break_stays() {
        let mut vt = Vt::new(20, 5, &Display::default());
        vt.feed(b"one\r\ntwo");
        assert_eq!(vt.text(Some(10)), "one\ntwo");
    }

    #[test]
    fn asking_for_more_lines_than_exist_gives_everything() {
        let text = numbered(30).text(Some(1000));
        assert_eq!(text.lines().count(), 30);
        assert!(text.starts_with("line 1\n"));
    }

    fn rgb(r: u8, g: u8, b: u8) -> GhosttyColorRgb {
        GhosttyColorRgb { r, g, b }
    }

    fn themed(bg: GhosttyColorRgb) -> Display {
        Display {
            foreground: Some(rgb(0x10, 0x20, 0x30)),
            background: Some(bg),
            cell_px: (9, 18),
            ..Display::default()
        }
    }

    fn answer(vt: &mut Vt, query: &[u8]) -> String {
        String::from_utf8(std::mem::take(vt.feed(query))).unwrap()
    }

    const WHITE: GhosttyColorRgb = GhosttyColorRgb {
        r: 255,
        g: 255,
        b: 255,
    };
    const BLACK: GhosttyColorRgb = GhosttyColorRgb { r: 0, g: 0, b: 0 };

    #[test]
    fn without_a_display_the_background_is_not_answered() {
        let mut vt = Vt::new(80, 24, &Display::default());
        assert_eq!(answer(&mut vt, b"\x1b]11;?\x07"), "");
    }

    #[test]
    fn the_displays_colors_answer_osc_10_11_and_4() {
        let mut display = themed(WHITE);
        display.palette = vec![rgb(0, 0, 0), rgb(0xff, 0, 0)];
        let mut vt = Vt::new(80, 24, &display);
        assert_eq!(
            answer(&mut vt, b"\x1b]11;?\x07"),
            "\x1b]11;rgb:ffff/ffff/ffff\x07"
        );
        assert_eq!(
            answer(&mut vt, b"\x1b]10;?\x1b\\"),
            "\x1b]10;rgb:1010/2020/3030\x1b\\"
        );
        assert_eq!(
            answer(&mut vt, b"\x1b]4;1;?\x07"),
            "\x1b]4;1;rgb:ffff/0000/0000\x07"
        );
    }

    #[test]
    fn the_programs_own_background_wins_over_the_display() {
        let mut vt = Vt::new(80, 24, &themed(WHITE));
        vt.feed(b"\x1b]11;#000000\x07");
        assert_eq!(
            answer(&mut vt, b"\x1b]11;?\x07"),
            "\x1b]11;rgb:0000/0000/0000\x07"
        );
    }

    #[test]
    fn size_reports_follow_resize_and_the_cell_size() {
        let mut vt = Vt::new(80, 24, &themed(BLACK));
        vt.resize(100, 30);
        assert_eq!(answer(&mut vt, b"\x1b[18t"), "\x1b[8;30;100t");
        assert_eq!(answer(&mut vt, b"\x1b[16t"), "\x1b[6;18;9t");
        assert_eq!(answer(&mut vt, b"\x1b[14t"), "\x1b[4;540;900t");
    }

    #[test]
    fn a_display_set_after_the_terminal_started_changes_the_answers() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.set_display(&themed(WHITE));
        assert_eq!(
            answer(&mut vt, b"\x1b]11;?\x07"),
            "\x1b]11;rgb:ffff/ffff/ffff\x07"
        );
    }

    #[test]
    fn the_color_scheme_query_follows_the_background() {
        let mut vt = Vt::new(80, 24, &themed(WHITE));
        assert_eq!(answer(&mut vt, b"\x1b[?996n"), "\x1b[?997;2n");
        vt.set_display(&themed(BLACK));
        assert_eq!(answer(&mut vt, b"\x1b[?996n"), "\x1b[?997;1n");
    }

    #[test]
    fn a_program_that_asked_for_scheme_changes_hears_about_them() {
        let mut vt = Vt::new(80, 24, &themed(WHITE));
        vt.feed(b"\x1b[?2031h");
        vt.effects.replies.clear();
        assert_eq!(vt.set_display(&themed(WHITE)).len(), 0);
        let reply = vt.set_display(&themed(BLACK)).clone();
        assert_eq!(reply, b"\x1b[?997;1n");
    }

    #[test]
    fn an_unchanged_size_does_nothing() {
        let mut vt = Vt::new(80, 24, &themed(WHITE));
        vt.feed(b"\x1b[?2048h");
        let replies = vt.effects.replies.len();
        vt.resize(80, 24);
        assert_eq!(vt.effects.replies.len(), replies);
    }

    fn statuses(vt: &mut Vt) -> Vec<Option<Status>> {
        vt.take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Status { status, .. } => Some(status),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_status_query_is_answered_before_device_attributes() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let reply = answer(&mut vt, b"\x1b]7501;?\x07\x1b[c");
        assert!(reply.starts_with("\x1b]7501;?"), "{reply:?}");
        assert!(
            reply.contains("states=idle,working,done,blocked,error"),
            "{reply:?}"
        );
        assert!(reply.find("\x1b[?").unwrap() > reply.find("7501").unwrap());
    }

    #[test]
    fn a_report_becomes_a_status_with_the_text_decoded() {
        let mut vt = Vt::new(80, 24, &Display::default());
        // "Edit a.rs" and "Claude"
        vt.feed(b"\x1b]7501;state=blocked:kind=permission:app=claude-code:title=Q2xhdWRl:msg=RWRpdCBhLnJz\x07");
        let mut got = statuses(&mut vt);
        let changed = got[0].as_ref().unwrap().changed;
        assert!(changed > 0);
        got[0].as_mut().unwrap().changed = 0;
        assert_eq!(
            got,
            [Some(Status {
                state: State::Blocked,
                kind: Some(StatusKind::Permission),
                message: Some("Edit a.rs".into()),
                title: Some("Claude".into()),
                app: Some("claude-code".into()),
                changed: 0,
            })]
        );
    }

    #[test]
    fn clear_and_a_full_reset_give_no_status_and_a_child_record_gives_nothing() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b]7501;state=working\x07");
        vt.feed(b"\x1b]7501;state=blocked:id=sub\x07");
        vt.feed(b"\x1b]7501;state=clear:id=sub\x07");
        assert_eq!(statuses(&mut vt).len(), 1);
        vt.feed(b"\x1b]7501;state=clear\x07");
        assert_eq!(statuses(&mut vt), [None]);
        vt.feed(b"\x1b]7501;state=idle\x07\x1bc");
        assert_eq!(statuses(&mut vt).last(), Some(&None));
    }

    #[test]
    fn a_bad_report_is_dropped() {
        let mut vt = Vt::new(80, 24, &Display::default());
        for report in [
            &b"\x1b]7501;state=sleeping\x07"[..],
            b"\x1b]7501;state=idle:msg=AAE=\x07",
        ] {
            vt.feed(report);
            let got = statuses(&mut vt);
            assert!(got.is_empty(), "{report:?} gave {got:?}");
        }
    }

    #[test]
    fn every_status_in_one_read_is_kept_and_tagged_with_the_inputs_before_it() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(
            b"\x1b]7501;state=working\x07\x1b]7501;state=blocked\x07\x1b]7501;state=working\x07",
        );
        let tags = |vt: &mut Vt| -> Vec<u64> {
            vt.take_events()
                .into_iter()
                .filter_map(|e| match e {
                    Event::Status { after_inputs, .. } => Some(after_inputs),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(tags(&mut vt), [0, 0, 0]);
        vt.input(&[InputEvent::Text { text: "x".into() }]).unwrap();
        vt.feed(b"\x1b]7501;state=idle\x07");
        assert_eq!(tags(&mut vt), [1]);
    }
}
