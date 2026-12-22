//! Starting a Claude in the core: the command, the labels, the name of the
//! session and the environment. With a session each, the terminals you make
//! next to a Claude belong to it, and not to everyone working in the same folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use nerdr_core_protocol::input::from_terminal;
use nerdr_core_protocol::terminal::StartParams;

use crate::dirs;
use crate::id::{ConversationId, SessionId, TerminalId};
use crate::terminal::Labels;

/// Why the chat folder could not be made. The views write the text.
#[derive(Debug)]
pub enum ChatFolderError {
    HomeNotFound,
    Io(io::Error),
}

impl std::fmt::Display for ChatFolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChatFolderError::HomeNotFound => f.write_str("could not find the home folder"),
            ChatFolderError::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ChatFolderError {}

impl From<io::Error> for ChatFolderError {
    fn from(e: io::Error) -> Self {
        ChatFolderError::Io(e)
    }
}

/// Always the same folder, so Claude Code only asks the first time whether you
/// trust it, and the conversations stand together.
pub fn chat_folder() -> Result<PathBuf, ChatFolderError> {
    let folder = dirs::data_dir().map(|d| d.join("chat")).ok_or(ChatFolderError::HomeNotFound)?;
    fs::create_dir_all(&folder)?;
    write_instructions(&folder)?;
    Ok(folder)
}

/// Written from the binary, so the instructions follow the version of nerdr that
/// starts the chat.
const INSTRUCTIONS: &str = include_str!("chat.md");

fn write_instructions(folder: &Path) -> io::Result<()> {
    let file = folder.join("CLAUDE.md");
    if fs::read_to_string(&file).ok().as_deref() != Some(INSTRUCTIONS) {
        fs::write(file, INSTRUCTIONS)?;
    }
    Ok(())
}

/// The name a new session asks for. The core adds `-2`, `-3` when it is taken.
fn session_name(folder: &Path) -> String {
    folder.file_name().map_or_else(|| "claude".into(), |n| n.to_string_lossy().into())
}

/// The core's own environment is from when it started, so a `PATH` or a token
/// you have changed since, only comes with from here. A name the core does not
/// accept would stop the whole start.
pub fn own_env() -> BTreeMap<String, String> {
    env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| !name.is_empty() && !name.contains('='))
        .collect()
}

/// Claude Code writes clickable links only to terminals it recognises, and
/// `FORCE_HYPERLINK` is how it is told about one it does not. A value the user
/// has set, also to `0`, stays. Writes a file, so not for the app's main thread.
pub fn with_links(env: &mut BTreeMap<String, String>) {
    with_links_and(env, without_links_script);
}

fn with_links_and(env: &mut BTreeMap<String, String>, script: impl FnOnce() -> Option<PathBuf>) {
    if env.contains_key("FORCE_HYPERLINK") {
        return;
    }
    env.insert("FORCE_HYPERLINK".into(), "1".into());
    // Node tools read the variable before they look for a terminal, and would write link
    // codes into files and into what Claude reads. Claude Code runs the script before each
    // Bash command. One the user has set is left alone.
    if !env.contains_key("CLAUDE_ENV_FILE")
        && let Some(script) = script()
    {
        env.insert("CLAUDE_ENV_FILE".into(), script.to_string_lossy().into());
    }
}

fn without_links_script() -> Option<PathBuf> {
    const SCRIPT: &str = "unset FORCE_HYPERLINK\n";
    let path = dirs::data_dir()?.join("claude-uten-lenker.sh");
    if fs::read_to_string(&path).ok().as_deref() != Some(SCRIPT) {
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(&path, SCRIPT).ok()?;
    }
    Some(path)
}

/// With links unless they are turned off in the app, which the commands follow too, so a
/// Claude started from another terminal or again by `nerdr oppgrader` has them as well.
/// Reads a file, so not for the app's main thread.
pub fn with_links_from_settings(mut params: StartParams) -> StartParams {
    let text = dirs::settings_file().and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
    if !links_off(&text)
        && let Some(env) = &mut params.env
    {
        with_links(env);
    }
    params
}

fn links_off(settings: &str) -> bool {
    settings.lines().any(|l| l.split_once('=').is_some_and(|(k, v)| k.trim() == "links" && v.trim() == "off"))
}

/// How the Claude is started. Without anything it is a new conversation without
/// a name.
#[derive(Clone, Copy, Default)]
pub struct Launch<'a> {
    /// An earlier conversation that continues.
    pub conversation: Option<&'a ConversationId>,
    pub name: Option<&'a str>,
    pub model: Option<&'a str>,
    /// The first message.
    pub prompt: Option<&'a str>,
    /// The terminal that started this one, for the batch.
    pub parent: Option<&'a TerminalId>,
}

/// The arguments to `terminal.start`. A logged-in, interactive shell reads the
/// startup file, so a `claude` function there works, and the arguments reach
/// `claude` as `"$@"` without being quoted.
fn command(launch: Launch) -> Vec<String> {
    command_in(&users_shell(), launch)
}

fn users_shell() -> String {
    env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())
}

fn command_in(shell: &str, launch: Launch) -> Vec<String> {
    let mut out: Vec<String> =
        [shell, "-l", "-i", "-c", r#"claude "$@""#, "claude"].into_iter().map(String::from).collect();
    if let Some(id) = launch.conversation {
        out.extend(["--resume".into(), id.to_string()]);
    }
    if let Some(name) = launch.name {
        out.extend(["-n".into(), name.into()]);
    }
    if let Some(model) = launch.model {
        out.extend(["--model".into(), model.into()]);
    }
    out.extend(launch.prompt.map(|prompt| match launch.parent {
        Some(parent) => from_terminal(parent.as_str(), prompt),
        None => prompt.into(),
    }));
    out
}

/// A Claude in a new session. Without a name the session is named after the folder.
pub fn claude(folder: &Path, launch: Launch) -> StartParams {
    StartParams {
        command: command(launch),
        cwd: folder.display().to_string(),
        labels: Labels::for_claude_start(launch.parent, launch.name.is_some()),
        session_name: Some(launch.name.map_or_else(|| session_name(folder), String::from)),
        env: Some(own_env()),
        ..StartParams::default()
    }
}

/// A shell in `session`, or in a new session when there is none.
pub fn shell(folder: &Path, session: Option<&SessionId>) -> StartParams {
    StartParams {
        command: vec![users_shell(), "-l".into()],
        cwd: folder.display().to_string(),
        labels: Labels::for_shell_start(),
        session: session.map(ToString::to_string),
        env: Some(own_env()),
        ..StartParams::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_folder_gets_the_instructions_built_in() {
        let folder = env::temp_dir().join(format!("nerdr-chat-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("CLAUDE.md"), "old").unwrap();
        write_instructions(&folder).unwrap();
        assert_eq!(fs::read_to_string(folder.join("CLAUDE.md")).unwrap(), INSTRUCTIONS);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn session_name_is_the_folder_name() {
        assert_eq!(session_name(Path::new("/h/git/nit.æ")), "nit.æ");
        assert_eq!(session_name(Path::new("/")), "claude");
    }

    #[test]
    fn env_is_what_nerdr_has() {
        let env = own_env();
        assert_eq!(env.get("PATH").map(String::as_str), std::env::var("PATH").ok().as_deref());
        assert!(env.keys().all(|n| !n.is_empty() && !n.contains('=')));
    }

    #[test]
    fn links_are_on_unless_the_user_chose() {
        let script = || Some(PathBuf::from("/x/uten.sh"));
        let mut env = BTreeMap::new();
        with_links_and(&mut env, script);
        assert_eq!(env.get("FORCE_HYPERLINK").map(String::as_str), Some("1"));
        assert_eq!(env.get("CLAUDE_ENV_FILE").map(String::as_str), Some("/x/uten.sh"));
        let mut env = BTreeMap::from([("FORCE_HYPERLINK".to_string(), "0".to_string())]);
        with_links_and(&mut env, script);
        assert_eq!(env.get("FORCE_HYPERLINK").map(String::as_str), Some("0"));
        assert!(!env.contains_key("CLAUDE_ENV_FILE"));
        let mut env = BTreeMap::from([("CLAUDE_ENV_FILE".to_string(), "/egen.sh".to_string())]);
        with_links_and(&mut env, script);
        assert_eq!(env.get("CLAUDE_ENV_FILE").map(String::as_str), Some("/egen.sh"));
    }

    #[test]
    fn links_are_off_only_when_the_settings_say_so() {
        assert!(links_off("theme=dark\n links = off \n"));
        assert!(!links_off("theme=dark\nlinks=on\n"));
        assert!(!links_off(""));
    }

    #[test]
    fn command_gives_the_arguments_unchanged_to_claude() {
        let prompt = "it's $HOME, `ls` og \"to\"\nlinjer \\ ! *";
        let conversation = ConversationId::parse("abc").unwrap();
        let launch = Launch {
            conversation: Some(&conversation),
            name: Some("ticket 11"),
            model: Some("sonnet"),
            prompt: Some(prompt),
            parent: None,
        };
        let command = command_in("/bin/zsh", launch);
        assert_eq!(command[..4], ["/bin/zsh", "-l", "-i", "-c"]);
        let script = command[4].replacen("claude", r"printf '%s\0'", 1);
        let out = std::process::Command::new("sh").args(["-c", &script]).args(&command[5..]).output().unwrap();
        let args: Vec<String> = String::from_utf8(out.stdout).unwrap().split_terminator('\0').map(String::from).collect();
        assert_eq!(args, ["--resume", "abc", "-n", "ticket 11", "--model", "sonnet", prompt]);
        assert_eq!(command_in("sh", Launch::default()).len(), 6);
    }

    #[test]
    fn claude_gets_its_own_session_and_the_shell_one_that_exists() {
        let c = claude(Path::new("/h/nerdr"), Launch::default());
        assert_eq!((c.cwd.as_str(), c.session_name.as_deref(), c.session.as_deref()), ("/h/nerdr", Some("nerdr"), None));
        assert_eq!(c.labels, Labels::for_claude_start(None, false));
        let named = claude(Path::new("/h/nerdr"), Launch { name: Some("ticket 11"), ..Launch::default() });
        assert_eq!(named.session_name.as_deref(), Some("ticket 11"));
        assert!(Labels::parse(&named.labels).named);

        let s = shell(Path::new("/h/nerdr"), Some(&SessionId::from("s2")));
        assert_eq!((s.session.as_deref(), s.session_name.as_deref()), (Some("s2"), None));
        assert_eq!(shell(Path::new("/h/nerdr"), None).session, None);
        assert_eq!(s.labels, Labels::for_shell_start());
    }

    #[test]
    fn the_parent_is_a_label_on_the_claude() {
        let parent = TerminalId::from("t3");
        let c = claude(Path::new("/h/nerdr"), Launch { parent: Some(&parent), ..Launch::default() });
        assert_eq!(Labels::parse(&c.labels).parent, Some(parent));
    }

    #[test]
    fn a_task_from_another_claude_is_marked() {
        let parent = TerminalId::from("t3");
        let from_claude = Launch { prompt: Some("push"), parent: Some(&parent), ..Launch::default() };
        assert_eq!(command_in("sh", from_claude).last().map(String::as_str), Some("[nerdr from t3] push"));
        let from_user = Launch { prompt: Some("push"), ..Launch::default() };
        assert_eq!(command_in("sh", from_user).last().map(String::as_str), Some("push"));
    }
}
