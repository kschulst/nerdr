use crate::autostart::connect_or_start;
use nerdr_core_protocol::input::{InputEvent, InputParams, Key, KeyAction, KeyEvent};
use nerdr_core_protocol::methods::{
    EventsSubscribe, Method, TerminalInput, TerminalLabel, TerminalList, TerminalRead,
    TerminalStart, TerminalStop,
};
use nerdr_core_protocol::terminal::{
    Exit, IdParams, LabelParams, ListResult, ReadParams, ReadResult, StartParams, Terminal,
};
use nerdr_core_protocol::{Connection, Error};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;

pub const USAGE: &str = "usage: nerdr-core server
       nerdr-core ls [--json]
       nerdr-core start [--json] [--] <command> [args...]
       nerdr-core read [--json] <id> [--lines N]
       nerdr-core send [--json] <id> [<text>] [--enter]
       nerdr-core stop [--json] <id>
       nerdr-core label [--json] <id> [key=value]... [--remove key]...
       nerdr-core events
       nerdr-core --version";

#[derive(Debug, PartialEq, Eq)]
pub struct Cli {
    pub json: bool,
    pub cmd: Cmd,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    Server,
    Version,
    Help,
    Ls,
    Start {
        command: Vec<String>,
    },
    Read {
        id: String,
        lines: Option<u32>,
    },
    Send {
        id: String,
        text: Option<String>,
        enter: bool,
    },
    Stop {
        id: String,
    },
    Label {
        id: String,
        set: BTreeMap<String, String>,
        remove: Vec<String>,
    },
    /// Hidden: prints every `events.*` notification as a JSON line, for trying the events by hand.
    Events,
    /// Hidden: a test client that draws a terminal on the one it runs in.
    View {
        id: String,
        control: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Usage(pub String);

fn usage<T>(message: impl Into<String>) -> Result<T, Usage> {
    Err(Usage(message.into()))
}

pub fn parse(args: &[String]) -> Result<Cli, Usage> {
    let Some((name, rest)) = args.split_first() else {
        return usage("missing command");
    };
    let mut json = false;
    let mut lines = None;
    let mut enter = false;
    let mut control = false;
    let mut remove: Vec<String> = Vec::new();
    let mut positional: Vec<String> = Vec::new();
    let is_start = name == "start";
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        // Everything from the first word of `start` on belongs to the program.
        if is_start && (arg == "--" || !arg.starts_with('-')) {
            let from = if arg == "--" { i + 1 } else { i };
            positional.extend(rest[from..].iter().cloned());
            break;
        }
        match arg {
            "--json" => json = true,
            "--enter" if name == "send" => enter = true,
            "--control" if name == "view" => control = true,
            "--remove" if name == "label" => {
                i += 1;
                let Some(key) = rest.get(i) else {
                    return usage("--remove needs a key");
                };
                remove.push(key.clone());
            }
            "--lines" if name == "read" => {
                i += 1;
                let Some(n) = rest.get(i).and_then(|n| n.parse().ok()) else {
                    return usage("--lines needs a number");
                };
                lines = Some(n);
            }
            _ if arg.starts_with('-') => return usage(format!("unknown flag {arg}")),
            _ => positional.push(arg.to_string()),
        }
        i += 1;
    }

    let one_id = |mut p: Vec<String>| match (p.pop(), p.is_empty()) {
        (Some(id), true) => Ok(id),
        (None, _) => usage(format!("{name} needs a terminal id")),
        _ => usage(format!("{name} takes one terminal id")),
    };
    let no_args = |p: &[String]| match p.first() {
        None => Ok(()),
        Some(extra) => usage(format!("unexpected argument {extra}")),
    };
    let cmd = match name.as_str() {
        "--version" | "-V" => Cmd::Version,
        "--help" | "-h" => Cmd::Help,
        "server" => {
            no_args(&positional)?;
            Cmd::Server
        }
        "ls" => {
            no_args(&positional)?;
            Cmd::Ls
        }
        "start" if positional.is_empty() => return usage("start needs a command"),
        "start" => Cmd::Start {
            command: positional,
        },
        "read" => Cmd::Read {
            id: one_id(positional)?,
            lines,
        },
        "events" => {
            no_args(&positional)?;
            Cmd::Events
        }
        "label" => {
            let mut p = positional.into_iter();
            let Some(id) = p.next() else {
                return usage("label needs a terminal id");
            };
            let mut set = BTreeMap::new();
            for pair in p {
                let Some((key, value)) = pair.split_once('=') else {
                    return usage(format!("{pair:?} is not key=value"));
                };
                set.insert(key.to_string(), value.to_string());
            }
            Cmd::Label { id, set, remove }
        }
        "send" => {
            let mut p = positional.into_iter();
            let Some(id) = p.next() else {
                return usage("send needs a terminal id");
            };
            let text = p.next();
            if p.next().is_some() {
                return usage("send takes the text as one argument, so quote it");
            }
            if text.is_none() && !enter {
                return usage("send needs text or --enter");
            }
            Cmd::Send { id, text, enter }
        }
        "stop" => Cmd::Stop {
            id: one_id(positional)?,
        },
        "view" => Cmd::View {
            id: one_id(positional)?,
            control,
        },
        other => return usage(format!("unknown command {other}")),
    };
    Ok(Cli { json, cmd })
}

pub fn state(exit: Option<&Exit>) -> String {
    match exit {
        None => "running".into(),
        Some(Exit {
            signal: Some(s), ..
        }) => format!("signal {s}"),
        Some(Exit { code, .. }) => format!("exited {}", code.unwrap_or(0)),
    }
}

fn labels(labels: &BTreeMap<String, String>) -> String {
    let pairs: Vec<String> = labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.join(",")
}

/// A program chooses its title, and a newline in it would break the table.
fn one_line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub fn table(terminals: &[Terminal]) -> String {
    if terminals.is_empty() {
        return String::new();
    }
    let rows: Vec<[String; 7]> = terminals
        .iter()
        .map(|t| {
            [
                t.id.clone(),
                t.pid.to_string(),
                state(t.exit.as_ref()),
                t.cwd.clone(),
                one_line(&t.title),
                labels(&t.labels),
                t.command.join(" "),
            ]
        })
        .collect();
    let header = ["ID", "PID", "STATE", "CWD", "TITLE", "LABELS", "COMMAND"].map(String::from);
    let mut widths = [0; 6];
    for (col, w) in widths.iter_mut().enumerate() {
        *w = std::iter::once(&header)
            .chain(&rows)
            .map(|r| r[col].len())
            .max()
            .unwrap_or(0);
    }
    let mut out = String::new();
    for row in std::iter::once(&header).chain(&rows) {
        for (cell, w) in row[..6].iter().zip(widths) {
            out.push_str(&format!("{cell:<w$}  "));
        }
        out.push_str(&row[6]);
        out.push('\n');
    }
    out
}

pub fn run(cli: Cli) -> ExitCode {
    if let Cmd::View { id, control } = &cli.cmd {
        return crate::view::run(id, *control);
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return fail(&format!("nerdr-core: {e}")),
    };
    let (mut conn, _) = match connect_or_start(&exe) {
        Ok(c) => c,
        Err(e) => return fail(&format!("nerdr-core: {e}")),
    };
    let json = cli.json;
    match execute(&mut conn, cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(m)) => fail(&format!("nerdr-core: {m}")),
        Err(Failure::Core(Error::Rpc(e))) if json => {
            let _ = writeln!(
                std::io::stderr(),
                "{}",
                serde_json::to_string(&e).unwrap_or_default()
            );
            ExitCode::from(1)
        }
        Err(Failure::Core(e)) => fail(&format!("nerdr-core: {e}")),
    }
}

enum Failure {
    Usage(String),
    Core(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Failure {
        Failure::Core(e)
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "{message}");
    ExitCode::from(1)
}

/// A closed pipe (`nerdr-core ls | head -1`) is not an error for us.
fn print(text: &str) {
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

fn println_json(value: &Value) {
    print(&format!("{value}\n"));
}

fn execute(conn: &mut Connection, cli: Cli) -> Result<(), Failure> {
    let Cli { json, cmd } = cli;
    match cmd {
        Cmd::Server | Cmd::Version | Cmd::Help | Cmd::View { .. } => {
            unreachable!("handled before connecting")
        }
        Cmd::Ls => {
            let value = conn.request(TerminalList::NAME, json!({}))?;
            if json {
                println_json(&value);
                return Ok(());
            }
            let list: ListResult = from_value(value)?;
            print(&table(&list.terminals));
        }
        Cmd::Start { command } => {
            let cwd = std::env::current_dir()
                .map_err(|e| Failure::Usage(format!("cannot read the current directory: {e}")))?;
            let params = StartParams {
                command,
                cwd: cwd.to_string_lossy().into_owned(),
                cols: None,
                rows: None,
                labels: Default::default(),
            };
            let value = conn.request(TerminalStart::NAME, to_value(&params)?)?;
            if json {
                println_json(&value);
                return Ok(());
            }
            let terminal: Terminal = from_value(value)?;
            print(&format!("{}\n", terminal.id));
        }
        Cmd::Read { id, lines } => {
            let value = conn.request(TerminalRead::NAME, to_value(&ReadParams { id, lines })?)?;
            if json {
                println_json(&value);
                return Ok(());
            }
            let read: ReadResult = from_value(value)?;
            print(&read.text);
            if !read.text.ends_with('\n') {
                print("\n");
            }
        }
        Cmd::Send { id, text, enter } => {
            let mut events = Vec::new();
            if let Some(text) = text {
                events.push(InputEvent::Paste {
                    text,
                    allow_unsafe: true,
                });
            }
            if enter {
                events.push(InputEvent::Key(KeyEvent {
                    key: Key::Enter,
                    mods: vec![],
                    action: KeyAction::Press,
                    text: None,
                    unshifted: None,
                }));
            }
            let value =
                conn.request(TerminalInput::NAME, to_value(&InputParams { id, events })?)?;
            if json {
                println_json(&value);
            }
        }
        Cmd::Label { id, set, remove } => {
            let params = LabelParams { id, set, remove };
            let value = conn.request(TerminalLabel::NAME, to_value(&params)?)?;
            if json {
                println_json(&value);
                return Ok(());
            }
            let t: Terminal = from_value(value)?;
            for (key, value) in &t.labels {
                print(&format!("{key}={value}\n"));
            }
        }
        Cmd::Events => {
            conn.request(EventsSubscribe::NAME, json!({}))?;
            loop {
                let n = conn.notification()?;
                println_json(&to_value(&n)?);
            }
        }
        Cmd::Stop { id } => {
            let value = conn.request(TerminalStop::NAME, to_value(&IdParams { id })?)?;
            if json {
                println_json(&value);
                return Ok(());
            }
            let t: Terminal = from_value(value)?;
            print(&format!("{}: {}\n", t.id, state(t.exit.as_ref())));
        }
    }
    Ok(())
}

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value, Error> {
    Ok(serde_json::to_value(v)?)
}

fn from_value<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Error> {
    Ok(serde_json::from_value(v)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn parsed(s: &str) -> Cli {
        parse(&args(s)).unwrap()
    }

    fn start(json: bool, command: &[&str]) -> Cli {
        Cli {
            json,
            cmd: Cmd::Start {
                command: command.iter().map(|s| s.to_string()).collect(),
            },
        }
    }

    #[test]
    fn start_passes_everything_after_the_program_name_on() {
        assert_eq!(parsed("start zsh -l"), start(false, &["zsh", "-l"]));
        assert_eq!(
            parsed("start --json jq --json"),
            start(true, &["jq", "--json"])
        );
        assert_eq!(parsed("start -- -x"), start(false, &["-x"]));
    }

    #[test]
    fn read_and_ls_take_their_flags_anywhere() {
        assert_eq!(
            parsed("read t1 --lines 5"),
            Cli {
                json: false,
                cmd: Cmd::Read {
                    id: "t1".into(),
                    lines: Some(5)
                }
            }
        );
        assert_eq!(
            parsed("ls --json"),
            Cli {
                json: true,
                cmd: Cmd::Ls
            }
        );
    }

    #[test]
    fn send_takes_text_and_enter_in_any_order() {
        let send = |text: Option<&str>, enter| Cli {
            json: false,
            cmd: Cmd::Send {
                id: "t1".into(),
                text: text.map(String::from),
                enter,
            },
        };
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse(&words(&["send", "t1", "hei du", "--enter"])),
            Ok(send(Some("hei du"), true))
        );
        assert_eq!(
            parse(&words(&["send", "--enter", "t1"])),
            Ok(send(None, true))
        );
        assert!(parse(&words(&["send", "t1"])).is_err());
        assert!(parse(&words(&["send", "t1", "a", "b"])).is_err());
    }

    #[test]
    fn label_takes_pairs_and_removals_in_any_order() {
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let Cli {
            cmd: Cmd::Label { id, set, remove },
            ..
        } = parse(&words(&[
            "label", "t1", "a=1", "--remove", "b", "c=x=y", "--remove", "d",
        ]))
        .unwrap()
        else {
            panic!("not a label")
        };
        assert_eq!(id, "t1");
        assert_eq!(
            set,
            BTreeMap::from([("a".into(), "1".into()), ("c".into(), "x=y".into())])
        );
        assert_eq!(remove, ["b", "d"]);
        assert!(parse(&words(&["label", "t1", "novalue"])).is_err());
        assert!(parse(&words(&["label", "t1", "--remove"])).is_err());
        assert!(parse(&words(&["label"])).is_err());
        assert!(parse(&words(&["ls", "--remove", "a"])).is_err());
    }

    #[test]
    fn table_shows_labels_before_the_command() {
        let mut t = terminal("t1", None);
        t.labels = BTreeMap::from([("a".into(), "1".into()), ("b".into(), "2".into())]);
        let out = table(&[t]);
        let row = out.lines().nth(1).unwrap();
        assert!(row.contains("a=1,b=2  sleep 9"), "{row}");
    }

    #[test]
    fn view_takes_an_id_and_control() {
        let view = |control| Cli {
            json: false,
            cmd: Cmd::View {
                id: "t1".into(),
                control,
            },
        };
        assert_eq!(parsed("view t1"), view(false));
        assert_eq!(parsed("view --control t1"), view(true));
        assert!(parse(&args("view")).is_err());
        assert!(parse(&args("ls --control")).is_err());
    }

    #[test]
    fn bad_usage_is_reported() {
        for bad in [
            "start",
            "read",
            "stop t1 t2",
            "read t1 --lines x",
            "read t1 --lines",
            "frob",
            "ls --nope",
            "ls extra",
            "",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }

    fn terminal(id: &str, exit: Option<Exit>) -> Terminal {
        Terminal {
            id: id.into(),
            command: vec!["sleep".into(), "9".into()],
            cwd: "/tmp".into(),
            start_cwd: "/tmp".into(),
            pid: 42,
            cols: 80,
            rows: 24,
            labels: Default::default(),
            started: 0,
            exit,
            title: String::new(),
            foreground: None,
            status: None,
        }
    }

    #[test]
    fn state_names_how_the_program_ended() {
        assert_eq!(state(None), "running");
        assert_eq!(
            state(Some(&Exit {
                code: Some(4),
                signal: None
            })),
            "exited 4"
        );
        assert_eq!(
            state(Some(&Exit {
                code: None,
                signal: Some(15)
            })),
            "signal 15"
        );
    }

    #[test]
    fn table_aligns_columns_and_is_empty_without_terminals() {
        assert_eq!(table(&[]), "");
        let t = table(&[
            terminal("t1", None),
            terminal(
                "t10",
                Some(Exit {
                    code: Some(4),
                    signal: None,
                }),
            ),
        ]);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 3);
        let column = lines[0].find("COMMAND").unwrap();
        assert!(lines
            .iter()
            .all(|l| l[column..].starts_with(|c: char| c != ' ')));
        assert!(lines[2].contains("exited 4"));
    }
}
