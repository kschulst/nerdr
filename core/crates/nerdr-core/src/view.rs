use crate::server::stop_signal_set;
use nerdr_core_protocol::methods::{TerminalAttach, TerminalResize};
use nerdr_core_protocol::screen::{
    Color, CursorShape, Row, Run, Screen, ScreenParams, Style, Underline,
};
use nerdr_core_protocol::terminal::{AttachParams, ResizeParams, Role};
use nerdr_core_protocol::{paths, Connection, Error};
use std::fmt::Write as _;
use std::io::Write as _;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::Duration;

const ENTER: &str = "\x1b[?1049h";
const RESTORE: &str = "\x1b[?2026l\x1b[0m\x1b[0 q\x1b[?25h\x1b[?1049l";

fn color(out: &mut String, base: u8, c: Color) {
    match c {
        Color::Palette(n) => {
            let _ = write!(out, ";{base};5;{n}");
        }
        Color::Rgb(c) => {
            let _ = write!(out, ";{base};2;{};{};{}", c.r, c.g, c.b);
        }
    }
}

fn sgr(style: &Style) -> String {
    let mut out = String::from("\x1b[0");
    if let Some(c) = style.fg {
        color(&mut out, 38, c);
    }
    if let Some(c) = style.bg {
        color(&mut out, 48, c);
    }
    if let Some(c) = style.underline_color {
        color(&mut out, 58, c);
    }
    let flags = [
        (style.bold, "1"),
        (style.faint, "2"),
        (style.italic, "3"),
        (style.blink, "5"),
        (style.inverse, "7"),
        (style.invisible, "8"),
        (style.strikethrough, "9"),
        (style.overline, "53"),
    ];
    for (_, code) in flags.iter().filter(|(on, _)| *on) {
        let _ = write!(out, ";{code}");
    }
    out.push_str(match style.underline {
        None => "",
        Some(Underline::Single) => ";4",
        Some(Underline::Double) => ";4:2",
        Some(Underline::Curly) => ";4:3",
        Some(Underline::Dotted) => ";4:4",
        Some(Underline::Dashed) => ";4:5",
    });
    out.push('m');
    out
}

/// Returns the columns used. Stops at the first cell that does not fit in `limit`.
fn paint_run(out: &mut String, run: &Run, from: usize, limit: usize) -> (usize, bool) {
    let width = run.width as usize;
    let mut text = String::new();
    let mut col = from;
    let mut clipped = false;
    if run.cluster {
        if col + width <= limit {
            text.push_str(&run.text);
            col += width;
        } else {
            clipped = true;
        }
    } else {
        for ch in run.text.chars() {
            if col + width > limit {
                clipped = true;
                break;
            }
            text.push(ch);
            col += width;
        }
    }
    if !text.is_empty() {
        out.push_str(&sgr(&run.style));
        if let Some(uri) = &run.style.link {
            let _ = write!(out, "\x1b]8;;{uri}\x1b\\");
        }
        out.push_str(&text);
        if run.style.link.is_some() {
            out.push_str("\x1b]8;;\x1b\\");
        }
    }
    (col, clipped)
}

fn paint_row(out: &mut String, y: usize, row: &Row, columns: usize) {
    let _ = write!(out, "\x1b[{};1H\x1b[0m", y + 1);
    let mut col = 0;
    for run in &row.runs {
        let (end, clipped) = paint_run(out, run, col, columns);
        col = end;
        if clipped {
            break;
        }
    }
    out.push_str("\x1b[0m");
    // Erasing at the last column with a wrap pending would take the last character too.
    if col < columns {
        out.push_str("\x1b[K");
    }
}

/// Escape sequences that draw `rows` of `screen` (all of it when `None`) on a host of
/// `host` columns and rows, and leave the cursor where the program has it. A host with fewer
/// rows than the screen shows the rows that end at the cursor; columns are clipped on the right.
pub fn top_row(screen: &Screen, host: (u16, u16)) -> usize {
    (screen.cursor.y as usize + 1).saturating_sub(host.1 as usize)
}

pub fn paint(screen: &Screen, rows: Option<&[u16]>, host: (u16, u16)) -> String {
    let (columns, lines) = (host.0 as usize, host.1 as usize);
    let top = top_row(screen, host);
    let mut out = String::new();
    let clusters = screen
        .rows
        .iter()
        .any(|r| r.runs.iter().any(|run| run.cluster));
    if clusters {
        // Without it the host splits a cluster into one cell per character.
        out.push_str("\x1b[?2027h");
    }
    out.push_str("\x1b[?2026h");
    if rows.is_none() {
        out.push_str("\x1b[0m\x1b[2J");
    }
    let all: Vec<u16>;
    let wanted = match rows {
        Some(rows) => rows,
        None => {
            all = (0..screen.rows.len() as u16).collect();
            &all
        }
    };
    for &y in wanted {
        let line = (y as usize).checked_sub(top).filter(|&l| l < lines);
        if let (Some(line), Some(row)) = (line, screen.rows.get(y as usize)) {
            paint_row(&mut out, line, row, columns);
        }
    }
    let cursor = screen.cursor;
    let cursor_line = (cursor.y as usize).saturating_sub(top);
    let shown = cursor.visible && (cursor.x as usize) < columns && cursor_line < lines;
    let shape = match (cursor.shape, cursor.blinking) {
        (CursorShape::Block, true) => 1,
        (CursorShape::Block | CursorShape::BlockHollow, false) | (CursorShape::BlockHollow, _) => 2,
        (CursorShape::Underline, true) => 3,
        (CursorShape::Underline, false) => 4,
        (CursorShape::Bar, true) => 5,
        (CursorShape::Bar, false) => 6,
    };
    if (cursor.x as usize) < columns && cursor_line < lines {
        let _ = write!(out, "\x1b[{};{}H", cursor_line + 1, cursor.x + 1);
    }
    let _ = write!(out, "\x1b[{shape} q");
    out.push_str(if shown { "\x1b[?25h" } else { "\x1b[?25l" });
    out.push_str("\x1b[?2026l");
    out
}

fn host_size() -> Option<(u16, u16)> {
    // SAFETY: `ws` is a valid out pointer for TIOCGWINSZ.
    let ws = unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        (libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) == 0).then_some(ws)?
    };
    (ws.ws_col > 0 && ws.ws_row > 0).then_some((ws.ws_col, ws.ws_row))
}

fn write_host(text: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

fn restore_on_signal() -> Result<(), String> {
    let set = stop_signal_set();
    // SAFETY: `set` is valid. Blocked before the thread starts, so only it sees the signals.
    unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) };
    std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            let mut signal = 0;
            // SAFETY: `set` is valid and `signal` is a valid out pointer.
            if unsafe { libc::sigwait(&set, &mut signal) } == 0 {
                let _ = write_host(RESTORE);
                std::process::exit(0);
            }
        })
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The hidden `view` command: a test client that draws a terminal on the one it runs in.
pub fn run(id: &str, control: bool) -> ExitCode {
    match watch(id, control) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("nerdr-core: {message}");
            ExitCode::from(1)
        }
    }
}

fn watch(id: &str, control: bool) -> Result<(), String> {
    restore_on_signal()?;
    let path = paths::socket_path().map_err(|e| e.to_string())?;
    let stream = UnixStream::connect(&path)
        .map_err(|e| format!("the core is not running at {}: {e}", path.display()))?;
    let timeouts = stream.try_clone().map_err(|e| e.to_string())?;
    let mut conn = Connection::new(stream).map_err(|e| e.to_string())?;
    conn.hello().map_err(|e| e.to_string())?;
    let role = if control {
        Role::Control
    } else {
        Role::Observe
    };
    let terminal = conn
        .call::<TerminalAttach>(&AttachParams {
            id: id.into(),
            role,
        })
        .map_err(|e| e.to_string())?;
    write_host(ENTER).map_err(|e| e.to_string())?;
    let result = show(
        &mut conn,
        &timeouts,
        id,
        control,
        (terminal.cols, terminal.rows),
    );
    let _ = write_host(RESTORE);
    result
}

/// How often a control viewer looks at the host size while the terminal is quiet.
const HOST_POLL: Duration = Duration::from_millis(100);

fn is_timeout(error: &Error) -> bool {
    matches!(error, Error::Io(e) if matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ))
}

fn show(
    conn: &mut Connection,
    timeouts: &UnixStream,
    id: &str,
    control: bool,
    fallback: (u16, u16),
) -> Result<(), String> {
    let mut screen = Screen::default();
    let mut received = false;
    let mut drawn_on = None;
    let mut resized_to = None;
    loop {
        let _ = timeouts.set_read_timeout(control.then_some(HOST_POLL));
        let waited = conn.notification();
        let _ = timeouts.set_read_timeout(None);
        let update = match waited {
            Ok(n) if n.method == "terminal.screen" => {
                let update: ScreenParams =
                    serde_json::from_value(n.params).map_err(|e| e.to_string())?;
                if update.id != id {
                    continue;
                }
                Some(update)
            }
            Ok(_) => continue,
            Err(e) if is_timeout(&e) => None,
            Err(e) => return Err(e.to_string()),
        };
        let host = host_size().unwrap_or(fallback);
        if control && resized_to != Some(host) {
            conn.call::<TerminalResize>(&ResizeParams {
                id: id.into(),
                cols: host.0,
                rows: host.1,
            })
            .map_err(|e| e.to_string())?;
            resized_to = Some(host);
        }
        let mut changed = Vec::new();
        let mut full = false;
        if let Some(update) = update {
            changed = update.lines.iter().map(|l| l.y).collect();
            full = update.full;
            screen.apply(update);
            received = true;
        }
        if !received {
            continue;
        }
        let view = (host, top_row(&screen, host));
        let everything = full || drawn_on != Some(view);
        if !everything && changed.is_empty() {
            continue;
        }
        let text = paint(&screen, (!everything).then_some(&changed), host);
        write_host(&text).map_err(|e| e.to_string())?;
        drawn_on = Some(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::diff;
    use crate::terminal::display::Display;
    use crate::terminal::vt::Vt;
    use std::time::Instant;

    fn screen_of(vt: &mut Vt) -> Screen {
        let frame = vt.frame(Instant::now());
        let mut screen = Screen::default();
        screen.apply(diff("t", None, &frame).unwrap());
        screen
    }

    fn feed(vt: &mut Vt, text: &str) {
        vt.feed(text.as_bytes());
    }

    fn unwrapped(screen: &Screen) -> Vec<Row> {
        screen
            .rows
            .iter()
            .map(|r| Row {
                wrapped: false,
                ..r.clone()
            })
            .collect()
    }

    fn row_text(row: &Row) -> String {
        row.runs.iter().map(|r| r.text.as_str()).collect()
    }

    const STYLED: &str = concat!(
        "\x1b[1;31mred bold\x1b[0m \x1b[38;2;10;20;30;48;5;4mrgb on palette\x1b[0m\r\n",
        "\x1b[3;2mitalic faint\x1b[0m \x1b[4:3;58;2;1;2;3mcurly\x1b[0m \x1b[9mstrike\x1b[0m ",
        "\x1b[53moverline\x1b[0m \x1b[7minverse\x1b[0m \x1b[8mhidden\x1b[0m\r\n",
        "漢字 æøå \x1b[44m   \x1b[0m|\r\n",
        "\x1b]8;;http://example.com/a\x1b\\link\x1b]8;;\x1b\\ plain\r\n",
        "\x1b[?2027h👨‍👩‍👧 x e\u{301}\r\n",
        "\x1b[6 q\x1b[3;7H",
    );

    #[test]
    fn a_painted_screen_reads_back_cell_for_cell() {
        let mut source = Vt::new(40, 8, &Display::default());
        feed(&mut source, STYLED);
        let screen = screen_of(&mut source);
        assert!(screen
            .rows
            .iter()
            .any(|r| r.runs.iter().any(|run| run.cluster)));

        let mut host = Vt::new(40, 8, &Display::default());
        feed(&mut host, &paint(&screen, None, (40, 8)));
        let shown = screen_of(&mut host);
        assert_eq!(unwrapped(&shown), unwrapped(&screen));
        assert_eq!(shown.cursor, screen.cursor);
    }

    #[test]
    fn a_hidden_cursor_stays_hidden() {
        let mut source = Vt::new(10, 3, &Display::default());
        feed(&mut source, "ab\x1b[?25l\x1b[2 q");
        let screen = screen_of(&mut source);
        let mut host = Vt::new(10, 3, &Display::default());
        feed(&mut host, &paint(&screen, None, (10, 3)));
        assert_eq!(screen_of(&mut host).cursor, screen.cursor);
        assert!(!screen.cursor.visible);
    }

    #[test]
    fn painting_only_the_changed_rows_ends_in_the_same_screen() {
        let mut source = Vt::new(30, 6, &Display::default());
        let mut host = Vt::new(30, 6, &Display::default());
        let mut client = Screen::default();
        let mut last = None;
        let mut steps: Vec<String> = (0..20).map(|n| format!("line {n}\r\n")).collect();
        steps.extend([
            "\x1b[1;32mgreen\x1b[0m\r\n".into(),
            "\x1b[2J\x1b[Hafter clear".into(),
            "\x1b[?1049h\x1b[Halt screen".into(),
            "\x1b[?1049lback".into(),
        ]);
        for step in steps {
            feed(&mut source, &step);
            let frame = source.frame(Instant::now());
            let Some(update) = diff("t", last.as_deref(), &frame) else {
                continue;
            };
            last = Some(frame);
            let changed: Vec<u16> = update.lines.iter().map(|l| l.y).collect();
            let full = update.full;
            client.apply(update);
            feed(
                &mut host,
                &paint(&client, (!full).then_some(&changed), (30, 6)),
            );
            let shown = screen_of(&mut host);
            assert_eq!(unwrapped(&shown), unwrapped(&client), "after {step:?}");
            assert_eq!(shown.cursor, client.cursor, "after {step:?}");
        }
    }

    #[test]
    fn a_screen_larger_than_the_host_is_clipped() {
        let mut source = Vt::new(80, 24, &Display::default());
        let long = "abcdefghij".repeat(8);
        for n in 0..24 {
            feed(&mut source, &format!("{n:02}{long}\r\n"));
        }
        feed(&mut source, &format!("\x1b[1;1H{}漢\r\n", "a".repeat(39)));
        let screen = screen_of(&mut source);

        let mut host = Vt::new(40, 10, &Display::default());
        feed(&mut host, &paint(&screen, None, (40, 10)));
        let shown = screen_of(&mut host);
        assert_eq!(shown.rows.len(), 10);
        assert!(shown.rows.iter().all(|r| !r.wrapped));
        assert_eq!(row_text(&shown.rows[0]), "a".repeat(39));
        let expected: String = row_text(&screen.rows[1]).chars().take(40).collect();
        assert_eq!(row_text(&shown.rows[1]), expected);
    }

    #[test]
    fn a_host_with_fewer_rows_shows_the_rows_ending_at_the_cursor() {
        let mut source = Vt::new(20, 12, &Display::default());
        for n in 0..9 {
            feed(&mut source, &format!("row {n}\r\n"));
        }
        feed(&mut source, "prompt>");
        let screen = screen_of(&mut source);
        assert_eq!(screen.cursor.y, 9);

        let mut host = Vt::new(20, 5, &Display::default());
        feed(&mut host, &paint(&screen, None, (20, 5)));
        let shown = screen_of(&mut host);
        assert_eq!(row_text(&shown.rows[0]), "row 5");
        assert_eq!(row_text(&shown.rows[4]), "prompt>");
        assert_eq!((shown.cursor.x, shown.cursor.y), (7, 4));
    }
}
