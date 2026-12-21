use super::ffi::{self, mode};
use super::keys;
use super::vt::{Vt, FOCUS_EVENT};
use ghostty_sys::*;
use nerdr_core_protocol::input::{InputEvent, KeyEvent, MouseAction, MouseEvent};
use std::ffi::c_void;
use std::ptr;

const TEXT_PLAIN: &str = "text/plain";

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    UnsafePaste,
    Invalid(String),
    Internal(String),
}

/// libghostty's encoders live as long as the terminal: the mouse encoder remembers the
/// last cell so a motion inside one cell is not reported twice.
pub struct Encoders {
    key: GhosttyKeyEncoder,
    key_event: GhosttyKeyEvent,
    mouse: GhosttyMouseEncoder,
    mouse_event: GhosttyMouseEvent,
    buttons_down: u32,
}

impl Encoders {
    pub fn new() -> Encoders {
        let mut e = Encoders {
            key: ptr::null_mut(),
            key_event: ptr::null_mut(),
            mouse: ptr::null_mut(),
            mouse_event: ptr::null_mut(),
            buttons_down: 0,
        };
        unsafe {
            let r = [
                ghostty_key_encoder_new(ptr::null(), &mut e.key),
                ghostty_key_event_new(ptr::null(), &mut e.key_event),
                ghostty_mouse_encoder_new(ptr::null(), &mut e.mouse),
                ghostty_mouse_event_new(ptr::null(), &mut e.mouse_event),
            ];
            assert!(r.iter().all(|r| *r == GHOSTTY_SUCCESS), "input encoders");
            let track = true;
            let r = ghostty_mouse_encoder_set(
                e.mouse,
                GHOSTTY_MOUSE_ENCODER_OPT_TRACK_LAST_CELL,
                &track as *const bool as *const c_void,
            );
            assert_eq!(r, GHOSTTY_SUCCESS);
        }
        e
    }
}

impl Drop for Encoders {
    fn drop(&mut self) {
        unsafe {
            ghostty_key_event_free(self.key_event);
            ghostty_key_encoder_free(self.key);
            ghostty_mouse_event_free(self.mouse_event);
            ghostty_mouse_encoder_free(self.mouse);
        }
    }
}

fn internal(what: &str, r: GhosttyResult) -> InputError {
    InputError::Internal(format!("{what} failed with {r}"))
}

fn check(what: &str, r: GhosttyResult) -> Result<(), InputError> {
    if r == GHOSTTY_SUCCESS {
        Ok(())
    } else {
        Err(internal(what, r))
    }
}

fn encode_with(
    what: &str,
    call: impl FnMut(*mut u8, usize, &mut usize) -> GhosttyResult,
) -> Result<Vec<u8>, InputError> {
    ffi::encode_with(call).map_err(|r| internal(what, r))
}

impl Vt {
    /// Encodes the events into the same buffer the query replies use. If one of them
    /// is refused, none are written.
    pub fn input(&mut self, events: &[InputEvent]) -> Result<(), InputError> {
        let mark = self.effects.replies.len();
        for event in events {
            if let Err(e) = self.encode(event) {
                self.effects.replies.truncate(mark);
                return Err(e);
            }
        }
        if self.effects.replies.len() > mark {
            self.effects.inputs += 1;
        }
        Ok(())
    }

    fn encode(&mut self, event: &InputEvent) -> Result<(), InputError> {
        match event {
            InputEvent::Text { text } => {
                self.effects.replies.extend_from_slice(text.as_bytes());
                Ok(())
            }
            InputEvent::Key(k) => self.key(k),
            InputEvent::Paste { text, allow_unsafe } => self.paste(text, *allow_unsafe),
            InputEvent::Mouse(m) => self.mouse(m),
            InputEvent::Focus { focused } => self.focus(*focused),
        }
    }

    fn key(&mut self, k: &KeyEvent) -> Result<(), InputError> {
        let text = k.text.as_deref().unwrap_or("");
        let mods = keys::mods(&k.mods);
        // The client has already decided whether option typed a character: if it did, it
        // sends the character in `text` and no alt.
        let option_as_alt = GHOSTTY_OPTION_AS_ALT_TRUE;
        let unshifted = k
            .unshifted
            .or_else(|| keys::us_unshifted(k.key))
            .map_or(0, |c| c as u32);
        let consumed = if text.is_empty() {
            0
        } else {
            mods & GHOSTTY_MODS_SHIFT as GhosttyMods
        };
        let bytes = unsafe {
            let enc = self.encoders.key;
            let ev = self.encoders.key_event;
            check(
                "key encoder",
                ghostty_key_encoder_set_from_terminal(enc, self.term),
            )?;
            check(
                "option as alt",
                ghostty_key_encoder_set(
                    enc,
                    GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT,
                    &option_as_alt as *const _ as *const c_void,
                ),
            )?;
            ghostty_key_event_set_action(ev, keys::key_action(k.action));
            ghostty_key_event_set_key(ev, keys::ghostty_key(k.key));
            ghostty_key_event_set_mods(ev, mods);
            ghostty_key_event_set_consumed_mods(ev, consumed);
            ghostty_key_event_set_unshifted_codepoint(ev, unshifted);
            let utf8 = if text.is_empty() {
                GhosttyString::default()
            } else {
                GhosttyString {
                    ptr: text.as_ptr(),
                    len: text.len(),
                }
            };
            ghostty_key_event_set_utf8(ev, utf8);
            encode_with("key", |buf, len, written| {
                ghostty_key_encoder_encode(enc, ev, buf, len, written)
            })?
        };
        self.effects.replies.extend_from_slice(&bytes);
        Ok(())
    }

    fn paste(&mut self, text: &str, allow_unsafe: bool) -> Result<(), InputError> {
        unsafe extern "C" fn read(
            userdata: *mut c_void,
            _mime: GhosttyString,
            writer: GhosttyWriter,
        ) -> bool {
            let text = unsafe { &*(userdata as *const String) };
            match writer.write {
                Some(write) => unsafe { write(writer.userdata, text.as_ptr(), text.len()) },
                None => false,
            }
        }
        let owned = text.to_string();
        let mime = GhosttyString {
            ptr: TEXT_PLAIN.as_ptr(),
            len: TEXT_PLAIN.len(),
        };
        let paste = GhosttyPaste {
            size: std::mem::size_of::<GhosttyPaste>(),
            location: GHOSTTY_CLIPBOARD_LOCATION_STANDARD,
            source: GHOSTTY_PASTE_SOURCE_CLIPBOARD,
            mimes: &mime,
            mimes_len: 1,
            reader: GhosttyMimeReader {
                read: Some(read),
                userdata: &owned as *const String as *mut c_void,
            },
            allow_unsafe,
        };
        let r = unsafe { ghostty_terminal_paste(self.term, &paste, ptr::null_mut()) };
        match r {
            GHOSTTY_SUCCESS => Ok(()),
            GHOSTTY_REJECTED => Err(InputError::UnsafePaste),
            r => Err(internal("paste", r)),
        }
    }

    fn mouse(&mut self, m: &MouseEvent) -> Result<(), InputError> {
        if m.col >= self.cols || m.row >= self.rows {
            return Err(InputError::Invalid(format!(
                "cell {},{} is outside the {}x{} screen",
                m.col, m.row, self.cols, self.rows
            )));
        }
        // The cell size the pty reports, so pixel reports (1016) agree with it.
        let (cell_w, cell_h) = (
            self.effects.size.cell_width.max(1),
            self.effects.size.cell_height.max(1),
        );
        let size = GhosttyMouseEncoderSize {
            size: std::mem::size_of::<GhosttyMouseEncoderSize>(),
            screen_width: self.cols as u32 * cell_w,
            screen_height: self.rows as u32 * cell_h,
            cell_width: cell_w,
            cell_height: cell_h,
            ..Default::default()
        };
        let counted = m.button.is_some_and(|b| !keys::is_wheel(b));
        let e = &mut self.encoders;
        let any_pressed = e.buttons_down > 0;
        let bytes = unsafe {
            check(
                "mouse encoder",
                ghostty_mouse_encoder_set_from_terminal(e.mouse, self.term),
            )?;
            check(
                "mouse size",
                ghostty_mouse_encoder_set(
                    e.mouse,
                    GHOSTTY_MOUSE_ENCODER_OPT_SIZE,
                    &size as *const _ as *const c_void,
                ),
            )?;
            check(
                "mouse buttons",
                ghostty_mouse_encoder_set(
                    e.mouse,
                    GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED,
                    &any_pressed as *const bool as *const c_void,
                ),
            )?;
            let ev = e.mouse_event;
            ghostty_mouse_event_set_action(ev, keys::mouse_action(m.action));
            match m.button {
                Some(b) => ghostty_mouse_event_set_button(ev, keys::mouse_button(b)),
                None => ghostty_mouse_event_clear_button(ev),
            };
            ghostty_mouse_event_set_mods(ev, keys::mods(&m.mods));
            ghostty_mouse_event_set_position(
                ev,
                GhosttyMousePosition {
                    x: (m.col as u32 * cell_w + cell_w / 2) as f32,
                    y: (m.row as u32 * cell_h + cell_h / 2) as f32,
                },
            );
            let enc = e.mouse;
            encode_with("mouse", |buf, len, written| {
                ghostty_mouse_encoder_encode(enc, ev, buf, len, written)
            })?
        };
        if counted {
            match m.action {
                MouseAction::Press => e.buttons_down += 1,
                MouseAction::Release => e.buttons_down = e.buttons_down.saturating_sub(1),
                MouseAction::Motion => {}
            }
        }
        self.effects.replies.extend_from_slice(&bytes);
        Ok(())
    }

    fn focus(&mut self, focused: bool) -> Result<(), InputError> {
        if !unsafe { mode(self.term, FOCUS_EVENT) } {
            return Ok(());
        }
        let event = if focused {
            GHOSTTY_FOCUS_GAINED
        } else {
            GHOSTTY_FOCUS_LOST
        };
        let bytes = encode_with("focus", |buf, len, written| unsafe {
            ghostty_focus_encode(event, buf, len, written)
        })?;
        self.effects.replies.extend_from_slice(&bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::display::Display;
    use super::*;
    use nerdr_core_protocol::input::{Key, KeyAction, Mod, MouseButton};

    fn key(key: Key, mods: &[Mod]) -> InputEvent {
        InputEvent::Key(KeyEvent {
            key,
            mods: mods.to_vec(),
            action: KeyAction::Press,
            text: None,
            unshifted: None,
        })
    }

    fn text(s: &str) -> InputEvent {
        InputEvent::Text { text: s.into() }
    }

    fn paste(s: &str, allow_unsafe: bool) -> InputEvent {
        InputEvent::Paste {
            text: s.into(),
            allow_unsafe,
        }
    }

    fn mouse(action: MouseAction, button: Option<MouseButton>, col: u16, row: u16) -> InputEvent {
        InputEvent::Mouse(MouseEvent {
            action,
            button,
            col,
            row,
            mods: vec![],
        })
    }

    fn sent(vt: &mut Vt, events: &[InputEvent]) -> Result<Vec<u8>, InputError> {
        vt.input(events)?;
        Ok(std::mem::take(vt.feed(b"")))
    }

    #[test]
    fn enter_is_cr_and_shift_enter_is_kitty_after_the_program_asks() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let shift_enter = [key(Key::Enter, &[Mod::Shift])];
        assert_eq!(sent(&mut vt, &shift_enter).unwrap(), b"\x1b[27;2;13~");
        vt.feed(b"\x1b[>1u");
        assert_eq!(sent(&mut vt, &shift_enter).unwrap(), b"\x1b[13;2u");
        assert_eq!(sent(&mut vt, &[key(Key::Enter, &[])]).unwrap(), b"\r");
    }

    #[test]
    fn ctrl_c_is_0x03() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let out = sent(&mut vt, &[key(Key::KeyC, &[Mod::Ctrl])]).unwrap();
        assert_eq!(out, b"\x03");
    }

    #[test]
    fn arrow_keys_follow_cursor_key_mode() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let up = [key(Key::ArrowUp, &[])];
        assert_eq!(sent(&mut vt, &up).unwrap(), b"\x1b[A");
        vt.feed(b"\x1b[?1h");
        assert_eq!(sent(&mut vt, &up).unwrap(), b"\x1bOA");
    }

    #[test]
    fn alt_sends_an_escape_prefix() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let out = sent(&mut vt, &[key(Key::KeyB, &[Mod::Alt])]).unwrap();
        assert_eq!(out, b"\x1bb");
    }

    #[test]
    fn a_key_with_text_sends_the_text() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let event = InputEvent::Key(KeyEvent {
            key: Key::BracketLeft,
            mods: vec![],
            action: KeyAction::Press,
            text: Some("å".into()),
            unshifted: None,
        });
        assert_eq!(sent(&mut vt, &[event]).unwrap(), "å".as_bytes());
    }

    #[test]
    fn text_is_utf8_as_is() {
        let mut vt = Vt::new(80, 24, &Display::default());
        assert_eq!(
            sent(&mut vt, &[text("blåbær")]).unwrap(),
            "blåbær".as_bytes()
        );
    }

    #[test]
    fn text_is_not_bracketed_even_when_the_program_asked_for_paste_brackets() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b[?2004h");
        assert_eq!(sent(&mut vt, &[text("hei")]).unwrap(), b"hei");
    }

    #[test]
    fn paste_is_bracketed_only_when_asked() {
        let mut vt = Vt::new(80, 24, &Display::default());
        assert_eq!(
            sent(&mut vt, &[paste("a\nb", false)]),
            Err(InputError::UnsafePaste)
        );
        assert_eq!(sent(&mut vt, &[paste("a\nb", true)]).unwrap(), b"a\rb");
        assert_eq!(sent(&mut vt, &[paste("ab", false)]).unwrap(), b"ab");
        vt.feed(b"\x1b[?2004h");
        assert_eq!(
            sent(&mut vt, &[paste("a\nb", false)]).unwrap(),
            b"\x1b[200~a\nb\x1b[201~"
        );
    }

    #[test]
    fn a_paste_that_ends_the_bracket_is_refused_even_when_bracketed() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b[?2004h");
        assert_eq!(
            sent(&mut vt, &[paste("x\x1b[201~rm -rf", false)]),
            Err(InputError::UnsafePaste)
        );
    }

    #[test]
    fn a_rejected_paste_writes_none_of_the_events() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let events = [text("x"), paste("a\nb", false)];
        assert_eq!(vt.input(&events), Err(InputError::UnsafePaste));
        assert!(vt.feed(b"").is_empty());
    }

    #[test]
    fn focus_is_sent_only_with_mode_1004() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let events = [InputEvent::Focus { focused: true }];
        assert_eq!(sent(&mut vt, &events).unwrap(), b"");
        vt.feed(b"\x1b[?1004h");
        assert_eq!(sent(&mut vt, &events).unwrap(), b"\x1b[I");
        let lost = [InputEvent::Focus { focused: false }];
        assert_eq!(sent(&mut vt, &lost).unwrap(), b"\x1b[O");
    }

    #[test]
    fn mouse_is_sent_only_with_tracking_and_in_the_programs_format() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let press = [mouse(MouseAction::Press, Some(MouseButton::Left), 2, 3)];
        assert_eq!(sent(&mut vt, &press).unwrap(), b"");
        vt.feed(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(sent(&mut vt, &press).unwrap(), b"\x1b[<0;3;4M");
        let release = [mouse(MouseAction::Release, Some(MouseButton::Left), 2, 3)];
        assert_eq!(sent(&mut vt, &release).unwrap(), b"\x1b[<0;3;4m");
    }

    #[test]
    fn the_wheel_is_reported_only_to_a_program_that_tracks_the_mouse() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let wheel = [mouse(MouseAction::Press, Some(MouseButton::WheelUp), 0, 0)];
        assert_eq!(sent(&mut vt, &wheel).unwrap(), b"");
        vt.feed(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(sent(&mut vt, &wheel).unwrap(), b"\x1b[<64;1;1M");
    }

    #[test]
    fn a_drag_is_motion_with_the_button_held() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b[?1002h\x1b[?1006h");
        let events = [
            mouse(MouseAction::Press, Some(MouseButton::Left), 0, 0),
            mouse(MouseAction::Motion, Some(MouseButton::Left), 1, 0),
            mouse(MouseAction::Motion, Some(MouseButton::Left), 1, 0),
        ];
        assert_eq!(
            sent(&mut vt, &events).unwrap(),
            b"\x1b[<0;1;1M\x1b[<32;2;1M"
        );
    }

    #[test]
    fn a_click_after_hovering_is_press_and_release_where_the_mouse_is() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h");
        let events = [
            mouse(MouseAction::Motion, None, 4, 2),
            mouse(MouseAction::Press, Some(MouseButton::Left), 4, 2),
            mouse(MouseAction::Release, Some(MouseButton::Left), 4, 2),
        ];
        assert_eq!(
            String::from_utf8_lossy(&sent(&mut vt, &events).unwrap()),
            "\x1b[<35;5;3M\x1b[<0;5;3M\x1b[<0;5;3m"
        );
    }

    #[test]
    fn in_pixels_the_mouse_is_in_the_middle_of_its_cell() {
        let display = Display {
            cell_px: (8, 16),
            ..Display::default()
        };
        let mut vt = Vt::new(80, 24, &display);
        vt.feed(b"\x1b[?1000h\x1b[?1006h\x1b[?1016h");
        let press = [mouse(MouseAction::Press, Some(MouseButton::Left), 4, 2)];
        assert_eq!(
            String::from_utf8_lossy(&sent(&mut vt, &press).unwrap()),
            "\x1b[<0;36;40M"
        );
    }

    #[test]
    fn a_cell_outside_the_screen_is_invalid() {
        let mut vt = Vt::new(80, 24, &Display::default());
        let out = mouse(MouseAction::Press, Some(MouseButton::Left), 80, 0);
        assert!(matches!(vt.input(&[out]), Err(InputError::Invalid(_))));
    }
}
