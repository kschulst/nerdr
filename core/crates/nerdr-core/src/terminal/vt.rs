use super::display::Display;
use super::ffi::{encode_with, mode, terminal_get};
use super::foreground::path_from_pwd;
use super::history::History;
use super::input::Encoders;
use super::render::{render_hold, Renderer};
use super::Event;
use ghostty_sys::*;
use nerdr_core_protocol::events::Clipboard;
use nerdr_core_protocol::terminal::{State, Status, StatusKind};
use std::ptr;

/// Enough history for an agent's `read`; the library default is one page.
const SCROLLBACK_MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct Effects {
    pub(super) replies: Vec<u8>,
    pub(super) size: GhosttySizeReportSize,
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

/// Text only, and no clearing: the client's clipboard is the user's, so a program may add to
/// it but not empty it.
extern "C" fn clipboard_write(
    _: GhosttyTerminal,
    userdata: *mut std::ffi::c_void,
    write: *const GhosttyClipboardWrite,
) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    let write = unsafe { &*write };
    let contents = match write.contents_len {
        0 => &[][..],
        n => unsafe { std::slice::from_raw_parts(write.contents, n) },
    };
    let text = contents
        .iter()
        .find(|c| bytes(&c.mime).starts_with(b"text/plain"))
        .and_then(|c| std::str::from_utf8(bytes(&c.data)).ok());
    let clipboard = match write.location {
        GHOSTTY_CLIPBOARD_LOCATION_STANDARD => Some(Clipboard::Standard),
        GHOSTTY_CLIPBOARD_LOCATION_SELECTION | GHOSTTY_CLIPBOARD_LOCATION_PRIMARY => {
            Some(Clipboard::Primary)
        }
        _ => None,
    };
    let result = match (clipboard, text) {
        (Some(clipboard), Some(text)) if !text.is_empty() => {
            effects
                .events
                .push(Event::Clipboard(clipboard, text.to_owned()));
            GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS
        }
        _ => GHOSTTY_CLIPBOARD_WRITE_RESULT_UNSUPPORTED,
    };
    let reply = GhosttyClipboardWriteReply {
        size: std::mem::size_of::<GhosttyClipboardWriteReply>(),
        result,
        remember: false,
    };
    if let Some(answer) = write.reply {
        unsafe { answer(write, &reply) };
    }
}

fn bytes(s: &GhosttyString) -> &[u8] {
    if s.ptr.is_null() {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(s.ptr, s.len) }
}

fn string_data(term: GhosttyTerminal, data: GhosttyTerminalData) -> String {
    unsafe { terminal_get::<GhosttyString>(term, data) }
        .and_then(|s| text(&s))
        .unwrap_or_default()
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

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub(super) const FOCUS_EVENT: GhosttyMode = 1004;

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
            // Typed through the bindgen aliases, so a signature that drifts from the C header
            // fails to compile.
            macro_rules! callback {
                ($f:expr, $ty:ty) => {{
                    let f: $ty = Some($f);
                    f.map_or(ptr::null(), |f| f as *const std::ffi::c_void)
                }};
            }
            let limit = SCROLLBACK_MAX_BYTES;
            for (option, value) in [
                (GHOSTTY_TERMINAL_OPT_USERDATA, userdata),
                (
                    GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                    callback!(write_pty, GhosttyTerminalWritePtyFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_BELL,
                    callback!(bell, GhosttyTerminalBellFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE,
                    callback!(clipboard_write, GhosttyTerminalClipboardWriteFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
                    callback!(title_changed, GhosttyTerminalTitleChangedFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
                    callback!(pwd_changed, GhosttyTerminalPwdChangedFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS,
                    callback!(program_status, GhosttyTerminalProgramStatusFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_SIZE,
                    callback!(report_size, GhosttyTerminalSizeFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_COLOR_SCHEME,
                    callback!(report_scheme, GhosttyTerminalColorSchemeFn),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
                    callback!(render_hold, GhosttyTerminalRenderHoldFn),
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
        let reporting = unsafe { mode(self.term, REPORT_COLOR_SCHEME_MODE) };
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
        match lines {
            None => self.format(Some(self.active_selection()), None),
            Some(n) => {
                let text = self.format(None, None);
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

    /// History and screen as VT, to be written to a new terminal. Unwrapped, so the lines fit
    /// whatever width that terminal has. No extras: the palette and modes are the new
    /// terminal's own.
    pub fn dump(&self) -> Vec<u8> {
        self.format(None, Some(GHOSTTY_FORMATTER_EXTRAS_NONE))
            .into_bytes()
    }

    /// For a new core that goes on with the same program, so the modes it asked for come
    /// along. The palette is the display's, which a client sets again.
    pub fn dump_with_state(&mut self) -> Vec<u8> {
        let extras = GHOSTTY_FORMATTER_EXTRAS_ALL & !GHOSTTY_FORMATTER_EXTRA_PALETTE;
        let active = self.format(None, Some(extras)).into_bytes();
        let screen: Option<GhosttyTerminalScreen> =
            unsafe { terminal_get(self.term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN) };
        if screen != Some(GHOSTTY_TERMINAL_SCREEN_ALTERNATE) {
            return active;
        }
        // The formatter sees only the active screen, and the program goes back to the
        // primary one when it is done. Fed again, this vt is as the next core gets it.
        let events = std::mem::take(&mut self.effects.events);
        self.feed(b"\x1b[?1049l").clear();
        let mut both = self.dump();
        self.feed(&active).clear();
        self.effects.events = events;
        both.extend(active);
        both
    }

    /// VT with `extras` when set, plain text otherwise.
    fn format(&self, selection: Option<GhosttySelection>, vt: Option<u32>) -> String {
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
            if let Some(extras) = vt {
                let emit: GhosttyFormatterFormat = GHOSTTY_FORMATTER_FORMAT_VT;
                let extras: GhosttyFormatterExtras = extras;
                for (option, value) in [
                    (GHOSTTY_FORMATTER_OPT_EMIT, &emit as *const u32),
                    (GHOSTTY_FORMATTER_OPT_EXTRAS, &extras as *const u32),
                ] {
                    let r = ghostty_formatter_set(formatter, option, value.cast());
                    assert_eq!(r, GHOSTTY_SUCCESS, "formatter vt");
                }
            }
            if let Some(s) = &selection {
                let r = ghostty_formatter_set(
                    formatter,
                    GHOSTTY_FORMATTER_OPT_SELECTION,
                    s as *const GhosttySelection as *const std::ffi::c_void,
                );
                assert_eq!(r, GHOSTTY_SUCCESS, "formatter selection");
            }
            let buf = encode_with(|buf, len, written| {
                ghostty_formatter_format_buf(formatter, buf, len, written)
            });
            ghostty_formatter_free(formatter);
            let buf = buf.expect("format");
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

    fn numbered(n: u32) -> Vt {
        let mut vt = Vt::new(80, 24, &Display::default());
        for i in 1..=n {
            vt.feed(format!("line {i}\r\n").as_bytes());
        }
        vt
    }

    #[test]
    fn the_dump_on_the_alternate_screen_has_the_primary_one_behind_it() {
        let mut old = Vt::new(80, 24, &Display::default());
        old.feed(b"main\r\n\x1b[?1049halt");
        let before = old.text(None);
        let dump = old.dump_with_state();
        assert_eq!(old.text(None), before);

        let mut new = Vt::new(80, 24, &Display::default());
        new.feed(&dump);
        assert_eq!(new.text(None), before);
        new.feed(b"\x1b[?1049l");
        assert_eq!(new.text(None), "main");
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

    fn clipboards(vt: &mut Vt) -> Vec<(Clipboard, String)> {
        vt.take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Clipboard(c, text) => Some((c, text)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn osc_52_gives_the_decoded_text_and_every_write_in_one_read() {
        let mut vt = Vt::new(80, 24, &Display::default());
        // "marked with" and "ø"
        vt.feed(b"\x1b]52;c;bWFya2VkIHdpdGg=\x07\x1b]52;p;w7g=\x1b\\");
        assert_eq!(
            clipboards(&mut vt),
            [
                (Clipboard::Standard, "marked with".into()),
                (Clipboard::Primary, "\u{f8}".into())
            ]
        );
    }

    #[test]
    fn iterm_copy_takes_the_same_way() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b]1337;Copy=:b3Jk\x07");
        assert_eq!(clipboards(&mut vt), [(Clipboard::Standard, "ord".into())]);
    }

    #[test]
    fn osc_52_neither_clears_nor_reads_the_clipboard() {
        let mut vt = Vt::new(80, 24, &Display::default());
        vt.feed(b"\x1b]52;c;\x07\x1b]52;c;?\x07");
        assert_eq!(clipboards(&mut vt), []);
        assert!(vt.effects.replies.is_empty());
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
