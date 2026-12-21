//! Starting again what the previous core ran, after a restart: the Claudes with their
//! conversation, and the shells in their folder with what they showed. Other programs are
//! not started, as when a terminal window opens again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use nerdr_core_protocol::{Connection, ErrorKind};
use nerdr_core_protocol::methods::{Empty, RestoreTake, TerminalStart};
use nerdr_core_protocol::restore::Previous;
use nerdr_core_protocol::terminal::{self as proto, LabelParams, StartParams};

use crate::claude_code::ClaudeCode;
use crate::id::{SessionId, TerminalId};
use crate::launch::{self, Launch};
use crate::link::{self, ConnectError, Core, IfDown};
use crate::roster::Roster;
use crate::terminal::{PARENT, Terminal, mark_conversation};

/// The label for each Claude whose conversation is not the one the registry has. The next
/// core cannot look in the registry, since the processes are gone. A Claude in a shell is
/// its foreground, and once you leave it, the tab is a shell again.
pub fn conversation_labels(roster: &Roster) -> Vec<LabelParams> {
    roster
        .terminals()
        .iter()
        .filter(|t| t.exit().is_none())
        .filter_map(|t| {
            let has = t.labels.conversation.as_ref();
            let now = t.claude.then(|| roster.registered(&t.id)).flatten().map(|r| &r.conversation);
            (has != now).then(|| mark_conversation(&t.id, now))
        })
        .collect()
}

/// One terminal to start again. `params` has no session, since the id of the new one is
/// known only once the first terminal in it has started.
#[derive(Debug)]
pub struct Step {
    pub old: TerminalId,
    pub old_session: SessionId,
    pub session_name: String,
    pub params: StartParams,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub started: usize,
    /// The folder is gone, or the Claude had no conversation.
    pub skipped: usize,
    pub failed: Vec<Failed>,
}

#[derive(Debug)]
pub struct Failed {
    pub session_name: String,
    pub error: nerdr_core_protocol::Error,
}

#[derive(Debug)]
pub enum RestoreError {
    Connect(ConnectError),
    NoCore,
    Take(nerdr_core_protocol::Error),
}

/// Only what nerdr started. The rest was started by a program, like a test, and belongs to it.
pub fn plan(previous: &Previous, claude_code: &ClaudeCode, env: &BTreeMap<String, String>) -> (Vec<Step>, usize) {
    let mut steps = Vec::new();
    let mut skipped = 0;
    for old in &previous.terminals {
        let t = Terminal::from_core(old, &previous.sessions);
        if !t.labels.by_nerdr {
            continue;
        }
        // A Claude terminal without a conversation cannot continue, and a shell without is a shell.
        let params = if t.labels.conversation.is_some() || t.labels.for_claude { claude(&t, old, claude_code) } else { shell(old) };
        let Some(params) = params else {
            skipped += 1;
            continue;
        };
        let labels = params.labels.clone().into_iter().chain(old.labels.clone()).collect();
        steps.push(Step {
            old: t.id,
            old_session: t.session,
            session_name: t.session_name,
            params: StartParams { labels, env: Some(env.clone()), ..params },
        });
    }
    (steps, skipped)
}

/// In the folder the conversation is under, since that is where `--resume` looks for it.
fn claude(t: &Terminal, old: &proto::Terminal, claude_code: &ClaudeCode) -> Option<StartParams> {
    let conversation = t.labels.conversation.as_ref()?;
    let folder = claude_code.find(conversation).map_or_else(|| PathBuf::from(&old.start_cwd), |c| c.folder);
    if !folder.is_dir() {
        return None;
    }
    let launch = Launch { conversation: Some(conversation), ..Launch::default() };
    Some(StartParams { session_name: None, ..launch::claude(&folder, launch) })
}

fn shell(old: &proto::Terminal) -> Option<StartParams> {
    let folder = [&old.cwd, &old.start_cwd].into_iter().map(Path::new).find(|f| f.is_dir())?;
    Some(StartParams { replay: Some(old.id.clone()), ..launch::shell(folder, None) })
}

/// One after the other, so the first in a session makes it and the next ones join it.
pub fn start(c: &mut Connection, steps: Vec<Step>) -> Outcome {
    let mut outcome = Outcome::default();
    let mut sessions: HashMap<SessionId, String> = HashMap::new();
    let mut terminals: HashMap<String, String> = HashMap::new();
    for step in steps {
        let mut params = step.params;
        match sessions.get(&step.old_session) {
            Some(new) => params.session = Some(new.clone()),
            None => params.session_name = Some(step.session_name.clone()),
        }
        // The parent has a lower id and started first, if it came back.
        match params.labels.get(PARENT).and_then(|p| terminals.get(p)) {
            Some(new) => {
                params.labels.insert(PARENT.into(), new.clone());
            }
            None => {
                params.labels.remove(PARENT);
            }
        }
        match c.call::<TerminalStart>(&params) {
            Ok(t) => {
                sessions.insert(step.old_session, t.session);
                terminals.insert(step.old.to_string(), t.id);
                outcome.started += 1;
            }
            Err(error) => outcome.failed.push(Failed { session_name: step.session_name, error }),
        }
    }
    outcome
}

/// What the previous run of `core` ran, unless someone took it first. `env` is what the
/// terminals get, as the user's shell has it now.
pub fn restore_all(core: &Core, env: &BTreeMap<String, String>) -> Result<Outcome, RestoreError> {
    let (mut c, _) = link::connect_blocking(core, IfDown::Leave).map_err(RestoreError::Connect)?.ok_or(RestoreError::NoCore)?;
    let Some(previous) = take(&mut c).map_err(RestoreError::Take)? else {
        return Ok(Outcome::default());
    };
    let (steps, skipped) = plan(&previous, &ClaudeCode::from_env(), env);
    Ok(Outcome { skipped, ..start(&mut c, steps) })
}

pub fn take(c: &mut Connection) -> Result<Option<Previous>, nerdr_core_protocol::Error> {
    older_has_none(c.call::<RestoreTake>(&Empty {}).map(|r| r.previous))
}

/// A core from before restarts were kept has nothing to give, and the card about a new core
/// already says so.
fn older_has_none(taken: Result<Option<Previous>, nerdr_core_protocol::Error>) -> Result<Option<Previous>, nerdr_core_protocol::Error> {
    match taken {
        Err(nerdr_core_protocol::Error::Rpc(e)) if e.data.kind == ErrorKind::MethodNotFound => Ok(None),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Registered;
    use crate::id::ConversationId;
    use nerdr_core_protocol::session::Session;
    use nerdr_core_protocol::terminal::{ListResult, Process, State, Status};

    const BY_NERDR: (&str, &str) = ("nerdr.startet", "1");
    const FOR_CLAUDE: (&str, &str) = ("nerdr.claude", "1");

    fn core_terminal(id: &str, folder: &str, labels: &[(&str, &str)]) -> proto::Terminal {
        proto::Terminal {
            id: id.into(),
            session: "s1".into(),
            command: vec!["sh".into()],
            cwd: folder.into(),
            start_cwd: folder.into(),
            pid: 1,
            cols: 80,
            rows: 24,
            labels: labels.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            started: 0,
            exit: None,
            title: String::new(),
            foreground: None,
            status: None,
        }
    }

    fn previous(terminals: Vec<proto::Terminal>) -> Previous {
        Previous { saved: 0, terminals, sessions: vec![Session { id: "s1".into(), name: "api".into() }] }
    }

    fn nowhere() -> ClaudeCode {
        ClaudeCode::at("/does/not/exist")
    }

    #[test]
    fn a_claude_continues_its_conversation_and_a_shell_gets_its_screen() {
        let claude = [BY_NERDR, FOR_CLAUDE, ("nerdr.samtale", "abc"), (PARENT, "t9")];
        let p = previous(vec![core_terminal("t1", "/tmp", &claude), core_terminal("t2", "/tmp", &[BY_NERDR])]);
        let env = BTreeMap::from([("PATH".to_string(), "/bin".to_string())]);
        let (steps, skipped) = plan(&p, &nowhere(), &env);
        assert_eq!(skipped, 0);
        let [c, s] = &steps[..] else { panic!("{steps:?}") };
        assert!(c.params.command.windows(2).any(|a| a == ["--resume", "abc"]));
        assert_eq!((c.params.replay.as_deref(), c.params.session_name.as_deref()), (None, None));
        assert_eq!(c.params.labels.get("nerdr.samtale").map(String::as_str), Some("abc"));
        assert_eq!(c.params.env.as_ref(), Some(&env));
        assert_eq!((c.session_name.as_str(), c.old_session.as_str()), ("api", "s1"));
        assert_eq!(s.params.replay.as_deref(), Some("t2"));
        assert_eq!(s.params.command[1], "-l");
    }

    #[test]
    fn what_cannot_start_again_is_skipped() {
        let p = previous(vec![
            core_terminal("t1", "/does/not/exist", &[BY_NERDR]),
            core_terminal("t2", "/tmp", &[BY_NERDR, FOR_CLAUDE]),
            core_terminal("t3", "/tmp", &[]),
        ]);
        let (steps, skipped) = plan(&p, &nowhere(), &BTreeMap::new());
        assert!(steps.is_empty());
        assert_eq!(skipped, 2);
    }

    #[test]
    fn a_core_without_restore_take_has_nothing_and_other_errors_stay() {
        use nerdr_core_protocol::{Error, RpcError};
        let older = Err(Error::Rpc(RpcError::new(ErrorKind::MethodNotFound, "unknown method")));
        assert!(matches!(older_has_none(older), Ok(None)));
        let failed = Err(Error::Rpc(RpcError::new(ErrorKind::Internal, "x")));
        assert!(older_has_none(failed).is_err());
    }

    #[test]
    fn a_shell_starts_where_it_was_or_where_it_started() {
        let mut t = core_terminal("t1", "/tmp", &[BY_NERDR]);
        t.cwd = "/does/not/exist".into();
        assert_eq!(shell(&t).map(|p| p.cwd).as_deref(), Some("/tmp"));
    }

    #[test]
    fn only_claudes_with_another_conversation_get_a_label() {
        let registered = |pid: u32| {
            let id = match pid {
                1 => "new",
                7 => "in-shell",
                _ => return None,
            };
            Some(Registered { conversation: ConversationId::parse(id).unwrap(), changed: None })
        };
        let marked = core_terminal("t1", "/tmp", &[FOR_CLAUDE, ("nerdr.samtale", "new")]);
        let old = core_terminal("t2", "/tmp", &[FOR_CLAUDE, ("nerdr.samtale", "old")]);
        let shell = core_terminal("t3", "/tmp", &[]);
        let mut in_shell = core_terminal("t4", "/tmp", &[]);
        in_shell.pid = 6;
        in_shell.status = Some(Status { state: State::Idle, kind: None, message: None, title: None, app: Some("claude-code".into()), changed: 0 });
        in_shell.foreground = Some(Process { pid: 7, name: "claude".into() });
        let left_the_shell = core_terminal("t5", "/tmp", &[("nerdr.samtale", "gone")]);
        let mut status_kept = core_terminal("t6", "/tmp", &[("nerdr.samtale", "gone")]);
        status_kept.pid = 6;
        status_kept.status = in_shell.status.clone();
        status_kept.foreground = Some(Process { pid: 8, name: "zsh".into() });
        let mut roster = Roster::default();
        let list = ListResult { terminals: vec![marked, old, shell, in_shell, left_the_shell, status_kept], sessions: Vec::new() };
        roster.replace(&list, &registered);
        let labels: Vec<_> = conversation_labels(&roster)
            .into_iter()
            .map(|l| (l.id, l.set.get("nerdr.samtale").cloned(), l.remove.len()))
            .collect();
        assert_eq!(
            labels,
            [
                ("t2".into(), Some("new".into()), 0),
                ("t4".into(), Some("in-shell".into()), 0),
                ("t5".into(), None, 1),
                ("t6".into(), None, 1)
            ]
        );
    }
}
