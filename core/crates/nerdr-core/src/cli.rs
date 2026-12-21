use crate::autostart::connect_or_start;
use nerdr_core_protocol::identity::{CoreInfo, CoreRenameParams};
use nerdr_core_protocol::input::{
    from_terminal, InputEvent, InputParams, Key, KeyAction, KeyEvent,
};
use nerdr_core_protocol::methods::{
    CoreGet, CoreRename, EventsSubscribe, Method, SessionList, SessionRename, TerminalInput,
    TerminalLabel, TerminalList, TerminalRead, TerminalStart, TerminalStop, TerminalWait,
};
use nerdr_core_protocol::session::{RenameParams, Session, SessionListResult};
use nerdr_core_protocol::terminal::{
    Exit, IdParams, LabelParams, ListResult, ReadParams, ReadResult, StartParams, State, Status,
    Terminal, WaitParams,
};
use nerdr_core_protocol::{Connection, Error};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;

pub const USAGE: &str = "usage: nerdr-core server
       nerdr-core ls [--json]
       nerdr-core start [--json] [--session ID | --session-name NAME] [--env] [--] <command> [args...]
       nerdr-core read [--json] <id> [--lines N]
       nerdr-core send [--json] <id> [<text>] [--enter]
       nerdr-core stop [--json] <id>
       nerdr-core label [--json] <id> [key=value]... [--remove key]...
       nerdr-core wait [--json] <id> --status idle[,done...] [--timeout SECONDS] [--since-input]
       nerdr-core sessions [--json]
       nerdr-core rename [--json] <session or terminal id> <name>
       nerdr-core list [--json] [--all]
       nerdr-core name [--json] [<new name>]
       nerdr-core forget <id>
       nerdr-core events
       nerdr-core --version";

#[derive(Debug, PartialEq, Eq)]
pub struct Cli {
    pub json: bool,
    pub cmd: Cmd,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    /// `take_over` is the file a core before this one wrote before it ran this binary.
    Server {
        take_over: Option<String>,
    },
    /// Hidden: exits with success when this binary reads handovers of the format.
    CanTakeOver(u32),
    Version,
    Help,
    Ls,
    /// `env` gives the core this shell's environment.
    Start {
        command: Vec<String>,
        session: Option<String>,
        session_name: Option<String>,
        env: bool,
    },
    Sessions,
    Rename(RenameParams),
    /// `all` also gives the state left by cores that never had a name.
    List {
        all: bool,
    },
    /// Without a name, the one the core has.
    Name(Option<String>),
    /// The state of a core that does not run.
    Forget(String),
    Read(ReadParams),
    Send {
        id: String,
        text: Option<String>,
        enter: bool,
    },
    Stop(IdParams),
    Label(LabelParams),
    /// `since_input` is for a wait that follows a `send`.
    Wait(WaitParams),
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
    let mut since_input = false;
    let mut session = None;
    let mut session_name = None;
    let mut env = false;
    let mut all = false;
    let mut status: Option<Vec<State>> = None;
    let mut timeout_ms = None;
    let mut remove: Vec<String> = Vec::new();
    let mut take_over = None;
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
            "--env" if is_start => env = true,
            "--all" if name == "list" => all = true,
            "--session" | "--session-name" if is_start => {
                i += 1;
                let Some(value) = rest.get(i) else {
                    return usage(format!("{arg} needs a value"));
                };
                let slot = if arg == "--session" {
                    &mut session
                } else {
                    &mut session_name
                };
                *slot = Some(value.clone());
            }
            "--since-input" if name == "wait" => since_input = true,
            "--status" if name == "wait" => {
                i += 1;
                let Some(list) = rest.get(i) else {
                    return usage("--status needs a state");
                };
                status = Some(states(list)?);
            }
            "--timeout" if name == "wait" => {
                i += 1;
                let seconds = rest
                    .get(i)
                    .and_then(|n| n.parse::<f64>().ok())
                    .filter(|s| s.is_finite() && *s >= 0.0);
                let Some(seconds) = seconds else {
                    return usage("--timeout needs a number of seconds");
                };
                timeout_ms = Some((seconds * 1000.0).round() as u64);
            }
            "--control" if name == "view" => control = true,
            "--take-over" if name == "server" => {
                i += 1;
                let Some(file) = rest.get(i) else {
                    return usage("--take-over needs a file");
                };
                take_over = Some(file.clone());
            }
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
            Cmd::Server { take_over }
        }
        "can-take-over" => match positional.as_slice() {
            [format] => match format.parse() {
                Ok(format) => Cmd::CanTakeOver(format),
                Err(_) => return usage("can-take-over needs a format number"),
            },
            _ => return usage("can-take-over takes one format number"),
        },
        "ls" => {
            no_args(&positional)?;
            Cmd::Ls
        }
        "start" if positional.is_empty() => return usage("start needs a command"),
        "start" if session.is_some() && session_name.is_some() => {
            return usage("give --session or --session-name, not both");
        }
        "start" => Cmd::Start {
            command: positional,
            session,
            session_name,
            env,
        },
        "sessions" => {
            no_args(&positional)?;
            Cmd::Sessions
        }
        "list" => {
            no_args(&positional)?;
            Cmd::List { all }
        }
        "forget" => Cmd::Forget(one_id(positional)?),
        "name" => match <[String; 1]>::try_from(positional) {
            Ok([name]) => Cmd::Name(Some(name)),
            Err(rest) if rest.is_empty() => Cmd::Name(None),
            Err(_) => return usage("name takes at most one name"),
        },
        "rename" => match <[String; 2]>::try_from(positional) {
            Ok([id, name]) => Cmd::Rename(RenameParams { id, name }),
            Err(_) => return usage("rename takes a session or terminal id and a name"),
        },
        "read" => Cmd::Read(ReadParams {
            id: one_id(positional)?,
            lines,
        }),
        "events" => {
            no_args(&positional)?;
            Cmd::Events
        }
        "wait" => {
            let Some(status) = status else {
                return usage("wait needs --status");
            };
            Cmd::Wait(WaitParams {
                id: one_id(positional)?,
                status,
                timeout_ms,
                since_input,
            })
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
            Cmd::Label(LabelParams { id, set, remove })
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
        "stop" => Cmd::Stop(IdParams {
            id: one_id(positional)?,
        }),
        "view" => Cmd::View {
            id: one_id(positional)?,
            control,
        },
        other => return usage(format!("unknown command {other}")),
    };
    Ok(Cli { json, cmd })
}

fn states(list: &str) -> Result<Vec<State>, Usage> {
    list.split(',')
        .map(
            |name| match serde_json::from_value(Value::String(name.into())) {
                Ok(State::Other) | Err(_) => usage(format!(
                    "{name:?} is not a status; use idle, working, done, blocked or error"
                )),
                Ok(state) => Ok(state),
            },
        )
        .collect()
}

pub fn status_text(status: Option<&Status>) -> String {
    let Some(status) = status else {
        return String::new();
    };
    let mut text = status.state.as_str().to_string();
    if let Some(kind) = status.kind {
        text.push(' ');
        text.push_str(kind.as_str());
    }
    text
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

fn core_line(core: &CoreInfo) -> String {
    match &core.name {
        Some(name) => format!("{}  {}\n", core.id, one_line(name)),
        None => format!("{}\n", core.id),
    }
}

pub fn table(list: &ListResult) -> String {
    if list.terminals.is_empty() {
        return String::new();
    }
    let session_name = |id: &str| {
        list.sessions
            .iter()
            .find(|s| s.id == id)
            .map_or(id.to_string(), |s| one_line(&s.name))
    };
    let rows: Vec<[String; 9]> = list
        .terminals
        .iter()
        .map(|t| {
            [
                t.id.clone(),
                session_name(&t.session),
                t.pid.to_string(),
                state(t.exit.as_ref()),
                status_text(t.status.as_ref()),
                t.cwd.clone(),
                one_line(&t.title),
                labels(&t.labels),
                t.command.join(" "),
            ]
        })
        .collect();
    let header = [
        "ID", "SESSION", "PID", "STATE", "STATUS", "CWD", "TITLE", "LABELS", "COMMAND",
    ]
    .map(String::from);
    let mut widths = [0; 8];
    for (col, w) in widths.iter_mut().enumerate() {
        *w = std::iter::once(&header)
            .chain(&rows)
            .map(|r| r[col].len())
            .max()
            .unwrap_or(0);
    }
    let mut out = String::new();
    for row in std::iter::once(&header).chain(&rows) {
        for (cell, w) in row[..8].iter().zip(widths) {
            out.push_str(&format!("{cell:<w$}  "));
        }
        out.push_str(&row[8]);
        out.push('\n');
    }
    out
}

pub fn run(cli: Cli) -> ExitCode {
    match &cli.cmd {
        Cmd::Version => {
            println!("nerdr-core {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Cmd::Help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Cmd::CanTakeOver(format) => {
            return if *format == crate::handover::FORMAT {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        Cmd::Server { take_over } => {
            return match crate::server::run(take_over.as_deref().map(std::path::Path::new)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&format!("nerdr-core: {e}")),
            };
        }
        Cmd::View { id, control } => return crate::view::run(id, *control),
        Cmd::Forget(id) => {
            return match crate::list::forget(id) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&format!("nerdr-core: {e}")),
            };
        }
        // Before connecting, since a list should not start a core.
        Cmd::List { all } => {
            return match crate::list::cores(*all) {
                Ok(list) if cli.json => {
                    println_json(&json!(list));
                    ExitCode::SUCCESS
                }
                Ok(list) => {
                    print(&crate::list::table(&list));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&format!("nerdr-core: {e}")),
            };
        }
        _ => {}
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

/// What the call returns, as the text a person gets without `--json`.
type Human = fn(Value) -> Result<String, Error>;

fn execute(conn: &mut Connection, cli: Cli) -> Result<(), Failure> {
    if let Cmd::Events = cli.cmd {
        conn.request(EventsSubscribe::NAME, json!({}))?;
        loop {
            let n = conn.notification()?;
            println_json(&to_value(&n)?);
        }
    }
    let (method, params, human) = request(cli.cmd)?;
    let value = conn.request(method, params)?;
    if cli.json {
        println_json(&value);
    } else {
        print(&human(value)?);
    }
    Ok(())
}

fn request(cmd: Cmd) -> Result<(&'static str, Value, Human), Failure> {
    Ok(match cmd {
        Cmd::Server { .. }
        | Cmd::CanTakeOver(_)
        | Cmd::Version
        | Cmd::Help
        | Cmd::View { .. }
        | Cmd::Events
        | Cmd::List { .. }
        | Cmd::Forget(_) => {
            unreachable!("handled before the request")
        }
        Cmd::Ls => (TerminalList::NAME, json!({}), |v| {
            Ok(table(&from_value::<ListResult>(v)?))
        }),
        Cmd::Sessions => (SessionList::NAME, json!({}), |v| {
            let list: SessionListResult = from_value(v)?;
            Ok(list.sessions.iter().map(session_line).collect())
        }),
        Cmd::Name(None) => (CoreGet::NAME, json!({}), |v| Ok(core_line(&from_value(v)?))),
        Cmd::Name(Some(name)) => (
            CoreRename::NAME,
            to_value(&CoreRenameParams { name })?,
            |v| Ok(core_line(&from_value(v)?)),
        ),
        Cmd::Rename(params) => (SessionRename::NAME, to_value(&params)?, |v| {
            Ok(session_line(&from_value(v)?))
        }),
        Cmd::Start {
            command,
            session,
            session_name,
            env,
        } => {
            let cwd = std::env::current_dir()
                .map_err(|e| Failure::Usage(format!("cannot read the current directory: {e}")))?;
            let params = StartParams {
                command,
                cwd: cwd.to_string_lossy().into_owned(),
                session,
                session_name,
                env: env.then(|| {
                    std::env::vars_os()
                        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                        .collect()
                }),
                ..Default::default()
            };
            (TerminalStart::NAME, to_value(&params)?, |v| {
                Ok(format!("{}\n", from_value::<Terminal>(v)?.id))
            })
        }
        Cmd::Read(params) => (TerminalRead::NAME, to_value(&params)?, |v| {
            let mut text = from_value::<ReadResult>(v)?.text;
            if !text.ends_with('\n') {
                text.push('\n');
            }
            Ok(text)
        }),
        Cmd::Send { id, text, enter } => {
            let mut events = Vec::new();
            let sender = std::env::var("NERDR_CORE_TERMINAL")
                .ok()
                .filter(|t| !t.is_empty());
            if let Some(mut text) = text {
                if let Some(sender) = sender {
                    text = from_terminal(&sender, &text);
                }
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
            (
                TerminalInput::NAME,
                to_value(&InputParams { id, events })?,
                |_| Ok(String::new()),
            )
        }
        Cmd::Label(params) => (TerminalLabel::NAME, to_value(&params)?, |v| {
            let t: Terminal = from_value(v)?;
            Ok(t.labels.iter().map(|(k, v)| format!("{k}={v}\n")).collect())
        }),
        Cmd::Wait(params) => (TerminalWait::NAME, to_value(&params)?, |v| {
            let t: Terminal = from_value(v)?;
            let mut line = status_text(t.status.as_ref());
            if let Some(message) = t.status.and_then(|s| s.message) {
                line.push_str(&format!(": {}", one_line(&message)));
            }
            Ok(format!("{line}\n"))
        }),
        Cmd::Stop(params) => (TerminalStop::NAME, to_value(&params)?, |v| {
            let t: Terminal = from_value(v)?;
            Ok(format!("{}: {}\n", t.id, state(t.exit.as_ref())))
        }),
    })
}

fn session_line(s: &Session) -> String {
    format!("{}  {}\n", s.id, one_line(&s.name))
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
                session: None,
                session_name: None,
                env: false,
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
                cmd: Cmd::Read(ReadParams {
                    id: "t1".into(),
                    lines: Some(5)
                })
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
            cmd: Cmd::Label(LabelParams { id, set, remove }),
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
            session: "s1".into(),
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

    fn list(terminals: Vec<Terminal>) -> ListResult {
        ListResult {
            terminals,
            sessions: vec![Session {
                id: "s1".into(),
                name: "api".into(),
            }],
        }
    }

    #[test]
    fn start_takes_a_session_or_a_name_for_one_and_the_environment() {
        let Cmd::Start {
            command,
            session,
            session_name,
            env,
        } = parsed("start --session s2 --env zsh --session x").cmd
        else {
            panic!("not a start")
        };
        assert_eq!(command, ["zsh", "--session", "x"]);
        assert_eq!(
            (session.as_deref(), session_name, env),
            (Some("s2"), None, true)
        );
        let Cmd::Start { session_name, .. } = parsed("start --session-name api zsh").cmd else {
            panic!("not a start")
        };
        assert_eq!(session_name.as_deref(), Some("api"));
        for bad in [
            "start --session s1 --session-name api zsh",
            "start --session",
            "ls --session s1",
            "ls --env",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn rename_takes_a_session_and_a_name() {
        assert_eq!(
            parsed("rename s1 web").cmd,
            Cmd::Rename(RenameParams {
                id: "s1".into(),
                name: "web".into()
            })
        );
        assert!(parse(&args("rename s1")).is_err());
        assert!(parse(&args("rename s1 a b")).is_err());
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
    fn table_shows_the_session_by_name_labels_and_status() {
        let mut t = terminal("t1", None);
        t.labels = BTreeMap::from([("a".into(), "1".into()), ("b".into(), "2".into())]);
        t.status = Some(Status {
            state: State::Blocked,
            kind: Some(nerdr_core_protocol::terminal::StatusKind::Permission),
            message: None,
            title: None,
            app: None,
            changed: 0,
        });
        let out = table(&list(vec![t]));
        let (header, row) = (out.lines().next().unwrap(), out.lines().nth(1).unwrap());
        assert!(header.starts_with("ID  SESSION  PID"), "{out}");
        assert!(header.contains("STATE    STATUS"), "{out}");
        assert!(row.starts_with("t1  api      42"), "{out}");
        assert!(row.contains("blocked permission"), "{out}");
        assert!(row.contains("a=1,b=2  sleep 9"), "{out}");
    }

    #[test]
    fn table_aligns_columns_and_is_empty_without_terminals() {
        assert_eq!(table(&list(vec![])), "");
        let t = table(&list(vec![
            terminal("t1", None),
            terminal(
                "t10",
                Some(Exit {
                    code: Some(4),
                    signal: None,
                }),
            ),
        ]));
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 3);
        let column = lines[0].find("COMMAND").unwrap();
        assert!(lines
            .iter()
            .all(|l| l[column..].starts_with(|c: char| c != ' ')));
        assert!(lines[2].contains("exited 4"));
    }

    #[test]
    fn wait_takes_states_a_timeout_in_seconds_and_since_input() {
        assert_eq!(
            parsed("wait t1 --status idle,done --timeout 1.5 --since-input").cmd,
            Cmd::Wait(WaitParams {
                id: "t1".into(),
                status: vec![State::Idle, State::Done],
                timeout_ms: Some(1500),
                since_input: true,
            })
        );
        assert_eq!(
            parsed("wait --status blocked t2").cmd,
            Cmd::Wait(WaitParams {
                id: "t2".into(),
                status: vec![State::Blocked],
                timeout_ms: None,
                since_input: false,
            })
        );
        for bad in [
            "wait t1",
            "wait t1 --status sleeping",
            "wait t1 --status",
            "wait t1 --status idle --timeout soon",
            "wait t1 --status idle --timeout -1",
            "ls --since-input",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }
}
