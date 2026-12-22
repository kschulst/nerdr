//! What Claude Code writes on disk: the registry of the running Claudes in
//! `<dir>/sessions/<pid>.json` and the transcripts in
//! `<dir>/projects/<folder>/<id>.jsonl`.
//!
//! The formats are internal to Claude Code and not documented. Fields that are
//! missing or have unknown values give no state, never an error. Claude Code
//! rewrites the title and the folder near the end of a transcript after each
//! turn, so only the tail is read. The files can be several megabytes.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use nerdr_core_protocol::input::from_terminal;
use serde::Deserialize;

use crate::agent::Registered;
use crate::id::ConversationId;
use crate::time::Timestamp;

const TAIL: u64 = 256 * 1024;

/// A conversation Claude Code has a transcript of.
#[derive(Debug, PartialEq)]
pub struct Conversation {
    pub id: ConversationId,
    pub folder: PathBuf,
    pub title: String,
    pub changed: Timestamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryEntry {
    #[serde(default)]
    updated_at: u64,
    status_updated_at: Option<u64>,
    session_id: Option<String>,
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    last_prompt: Option<String>,
    cwd: Option<PathBuf>,
}

/// The folder Claude Code keeps its files in.
#[derive(Clone, Debug)]
pub struct ClaudeCode {
    dir: PathBuf,
}

impl ClaudeCode {
    /// The same folder Claude Code uses: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
    pub fn from_env() -> ClaudeCode {
        let dir = std::env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".claude")
        });
        ClaudeCode::at(dir)
    }

    pub fn at(dir: impl Into<PathBuf>) -> ClaudeCode {
        ClaudeCode { dir: dir.into() }
    }

    fn registry(&self) -> PathBuf {
        self.dir.join("sessions")
    }

    fn projects(&self) -> PathBuf {
        self.dir.join("projects")
    }

    /// The conversation of the Claude with this pid.
    pub fn registered(&self, pid: u32) -> Option<Registered> {
        let text = fs::read_to_string(self.registry().join(format!("{pid}.json"))).ok()?;
        let entry: RegistryEntry = serde_json::from_str(&text).ok()?;
        Some(Registered {
            conversation: ConversationId::parse(&entry.session_id?)?,
            changed: entry.status_updated_at.or(Some(entry.updated_at)).map(Timestamp::from_millis),
        })
    }

    /// Living, interactive Claudes in the registry that no terminal in the core
    /// has.
    pub fn outside_core(&self, known_pids: &[u32]) -> usize {
        self.living().filter(|(pid, _)| !known_pids.contains(pid)).count()
    }

    /// Also those in another core or outside nerdr, which this core knows nothing of.
    pub fn running(&self) -> HashSet<ConversationId> {
        self.living().filter_map(|(_, e)| ConversationId::parse(&e.session_id?)).collect()
    }

    /// One that crashed leaves the file behind, so the process must live.
    fn living(&self) -> impl Iterator<Item = (u32, RegistryEntry)> {
        fs::read_dir(self.registry()).into_iter().flatten().flatten().filter_map(|file| {
            let path = file.path();
            let pid = path.file_stem()?.to_str()?.parse::<u32>().ok()?;
            let entry: RegistryEntry = path
                .extension()
                .is_some_and(|e| e == "json")
                .then(|| serde_json::from_str(&fs::read_to_string(&path).ok()?).ok())??;
            (is_interactive(&entry) && is_alive(pid)).then_some((pid, entry))
        })
    }

    /// The `count` most recently changed conversations, newest first, without
    /// those in `except` or running in any Claude. Conversations without a folder that exists are left
    /// out, since they cannot continue there, and so are conversations without a
    /// single message.
    pub fn recent(&self, count: usize, except: &HashSet<ConversationId>) -> Vec<Conversation> {
        let running = self.running();
        let mut files: Vec<(SystemTime, ConversationId, PathBuf)> = fs::read_dir(self.projects())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|project| fs::read_dir(project.path()).ok())
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let id = ConversationId::parse(path.file_name()?.to_str()?.strip_suffix(".jsonl")?)?;
                let changed = file.metadata().ok()?.modified().ok()?;
                Some((changed, id, path))
            })
            .filter(|(_, id, _)| !except.contains(id) && !running.contains(id))
            .collect();
        files.sort_by_key(|f| Reverse(f.0));

        files.into_iter().filter_map(|(changed, id, path)| conversation(&path, id, changed)).take(count).collect()
    }

    /// The conversation with `id`, however old it is.
    pub fn find(&self, id: &ConversationId) -> Option<Conversation> {
        fs::read_dir(self.projects()).ok()?.flatten().find_map(|project| {
            let path = project.path().join(format!("{id}.jsonl"));
            let changed = fs::metadata(&path).ok()?.modified().ok()?;
            conversation(&path, id.clone(), changed)
        })
    }

    /// Every conversation and its file. The agents a Claude started are in a folder
    /// under the project folder, and are not among them.
    pub fn transcripts(&self) -> Vec<(ConversationId, PathBuf)> {
        fs::read_dir(self.projects())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|project| fs::read_dir(project.path()).ok())
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let id = ConversationId::parse(path.file_name()?.to_str()?.strip_suffix(".jsonl")?)?;
                Some((id, path))
            })
            .collect()
    }

    /// The file of the conversation with `id`, in any project folder.
    pub fn transcript(&self, id: &ConversationId) -> Option<PathBuf> {
        fs::read_dir(self.projects())
            .ok()?
            .flatten()
            .map(|p| p.path().join(format!("{id}.jsonl")))
            .find(|path| path.is_file())
    }

    /// The folders Claude Code has run in, last used first. Each folder in the
    /// projects folder belongs to one folder, and it is in the newest
    /// conversation there. Folders that no longer exist are left out.
    pub fn used_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<(SystemTime, PathBuf)> = fs::read_dir(self.projects())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|project| {
                let (changed, path) = fs::read_dir(project.path())
                    .ok()?
                    .flatten()
                    .filter(|file| file.path().extension().is_some_and(|e| e == "jsonl"))
                    .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
                    .max()?;
                let folder = tail(&path)?.lines().rev().find_map(|l| serde_json::from_str::<TranscriptLine>(l).ok()?.cwd)?;
                folder.is_dir().then_some((changed, folder))
            })
            .collect();
        folders.sort_by_key(|f| Reverse(f.0));
        let mut seen = HashSet::new();
        folders.into_iter().map(|(_, f)| f).filter(|f| seen.insert(f.clone())).collect()
    }
}

/// The first line of `last_answer`, without the markdown characters.
pub fn last_reply(transcript: &Path) -> Option<String> {
    last_answer(transcript)?.lines().map(without_markdown).find(|l| !l.is_empty())
}

/// The last thing Claude wrote to you. Agents Claude has started write in the
/// same file, but that is not to you.
pub fn last_answer(transcript: &Path) -> Option<String> {
    let text = tail(transcript)?;
    text.lines().rev().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find_map(|v| {
        if v["type"] != "assistant" || v["isSidechain"] == true {
            return None;
        }
        v["message"]["content"].as_array()?.iter().rev().find(|c| c["type"] == "text")?["text"].as_str().map(str::to_string)
    })
}

/// Whether the turn that answers the last message from `sender` is written, or without a
/// sender, the last message from anyone. Claude Code reports that it is done before it
/// writes the turn, and ends the turn with a `turn_duration` line. A message from `sender`
/// that is not in the file waits in the queue of Claude Code. It can also be further back
/// than the tail, so `whole_file` reads all of it.
pub fn turn_written(transcript: &Path, sender: Option<&str>, whole_file: bool) -> bool {
    let prefix = sender.map(|s| from_terminal(s, ""));
    let text = if whole_file { fs::read_to_string(transcript).ok() } else { tail(transcript) };
    let Some(text) = text else { return false };
    let mut ended = false;
    for v in text.lines().rev().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()) {
        if v["isSidechain"] == true {
            continue;
        }
        if v["type"] == "system" && v["subtype"] == "turn_duration" {
            ended = true;
        } else if let Some(prompt) = prompt(&v)
            && prefix.as_ref().is_none_or(|p| prompt.starts_with(p.as_str()))
        {
            return ended;
        }
    }
    sender.is_none() && ended
}

/// What the user wrote, not a tool result or a message Claude Code adds itself.
fn prompt(v: &serde_json::Value) -> Option<String> {
    if v["type"] != "user" || v["isMeta"] == true {
        return None;
    }
    let content = &v["message"]["content"];
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    let texts: Vec<&str> = content.as_array()?.iter().filter(|c| c["type"] == "text").filter_map(|c| c["text"].as_str()).collect();
    (!texts.is_empty()).then(|| texts.concat())
}

fn without_markdown(line: &str) -> String {
    let line = line.trim().trim_start_matches('#').trim_start();
    let line = ["- ", "* ", "> "].iter().find_map(|p| line.strip_prefix(p)).unwrap_or(line);
    line.replace("**", "").replace('`', "").trim().to_string()
}

fn conversation(path: &Path, id: ConversationId, changed: SystemTime) -> Option<Conversation> {
    let (folder, title) = read_title(&tail(path)?)?;
    folder.is_dir().then_some(Conversation { id, folder, title, changed: Timestamp::from_system(changed) })
}

fn tail(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let from = length.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // In the middle of the file the first line is only a piece, and is skipped.
    Some(if from > 0 { text.split_once('\n').map_or("", |(_, r)| r).to_string() } else { text.into_owned() })
}

/// The title is the one the user has given, else the one Claude made, else the
/// last message. The last of each counts.
fn read_title(text: &str) -> Option<(PathBuf, String)> {
    let (mut folder, mut own, mut ai, mut message) = (None, None, None, None);
    for line in text.lines().filter_map(|l| serde_json::from_str::<TranscriptLine>(l).ok()) {
        folder = line.cwd.or(folder);
        match line.kind.as_deref() {
            Some("custom-title") => own = line.custom_title.or(own),
            Some("ai-title") => ai = line.ai_title.or(ai),
            Some("last-prompt") => message = line.last_prompt.or(message),
            _ => {}
        }
    }
    let message = message.and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string));
    Some((folder?, own.or(ai).or(message)?))
}

fn is_interactive(e: &RegistryEntry) -> bool {
    e.kind.as_deref().is_none_or(|k| k == "interactive")
}

fn is_alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nerdr-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_modified(path: &Path, seconds: u64) {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    fn id(s: &str) -> ConversationId {
        ConversationId::parse(s).unwrap()
    }

    #[test]
    fn the_conversation_is_looked_up_by_pid() {
        let dir = temp("registered");
        fs::create_dir_all(dir.join("sessions")).unwrap();
        fs::write(dir.join("sessions/5.json"), r#"{"status":"idle","updatedAt":10,"statusUpdatedAt":8,"sessionId":"abc"}"#).unwrap();
        fs::write(dir.join("sessions/6.json"), r#"{"status":"idle","updatedAt":10}"#).unwrap();
        let code = ClaudeCode::at(&dir);
        let expected = Registered { conversation: id("abc"), changed: Some(Timestamp::from_millis(8)) };
        assert_eq!(code.registered(5), Some(expected));
        assert_eq!(code.registered(6), None);
        assert_eq!(code.registered(7), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_fields_and_values_give_no_state_and_never_an_error() {
        let dir = temp("unknown");
        fs::create_dir_all(dir.join("sessions")).unwrap();
        let write = |pid: u32, json: &str| fs::write(dir.join(format!("sessions/{pid}.json")), json).unwrap();
        write(1, r#"{"sessionId":"abc","status":"something-new","extra":{"a":[1,2]}}"#);
        write(2, r#"{"sessionId":123}"#);
        write(3, "not json");
        write(4, r#"{"sessionId":"../x"}"#);
        write(5, r#"{"sessionId":"abc","updatedAt":"later"}"#);
        let code = ClaudeCode::at(&dir);
        assert_eq!(code.registered(1), Some(Registered { conversation: id("abc"), changed: Some(Timestamp::default()) }));
        for pid in 2..=5 {
            assert_eq!(code.registered(pid), None, "{pid}");
        }
        assert_eq!(code.outside_core(&[]), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn outside_core_counts_living_claudes_without_a_terminal() {
        let dir = temp("outside");
        fs::create_dir_all(dir.join("sessions")).unwrap();
        let me = std::process::id();
        fs::write(dir.join(format!("sessions/{me}.json")), r#"{"kind":"interactive"}"#).unwrap();
        fs::write(dir.join("sessions/4000000000.json"), r#"{"kind":"interactive"}"#).unwrap();
        let code = ClaudeCode::at(&dir);
        assert_eq!(code.outside_core(&[]), 1);
        assert_eq!(code.outside_core(&[me]), 0);
        fs::write(dir.join(format!("sessions/{me}.json")), r#"{"kind":"print"}"#).unwrap();
        assert_eq!(code.outside_core(&[]), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn own_title_wins_over_the_one_claude_made() {
        let t = r#"{"type":"user","cwd":"/a/nerdr","message":{}}
{"type":"ai-title","aiTitle":"Første"}
{"type":"custom-title","customTitle":"Min tittel"}
{"type":"ai-title","aiTitle":"Andre"}"#;
        assert_eq!(read_title(t), Some(("/a/nerdr".into(), "Min tittel".into())));
    }

    #[test]
    fn without_a_title_the_first_line_of_the_last_message_is_used() {
        let t = "{\"type\":\"last-prompt\",\"lastPrompt\":\"\\n  Fiks testene\\nog mer\",\"cwd\":\"/a\"}";
        assert_eq!(read_title(t), Some(("/a".into(), "Fiks testene".into())));
    }

    #[test]
    fn without_a_folder_or_without_messages_there_is_nothing() {
        assert_eq!(read_title(r#"{"type":"ai-title","aiTitle":"Uten mappe"}"#), None);
        assert_eq!(read_title("{\"type\":\"user\",\"cwd\":\"/a\"}\n{\"type\":\"last-prompt\"}"), None);
    }

    #[test]
    fn the_answer_is_the_last_text_from_claude_and_the_reply_its_first_line() {
        let dir = temp("reply");
        let project = dir.join("projects/-a-nerdr");
        fs::create_dir_all(&project).unwrap();
        let path = project.join("abc.jsonl");
        let lines = [
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Gammelt svar"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"\n## **Ferdig**: `cargo test` er grønn\nMer"},{"type":"tool_use"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"Fra en agent"}]}}"#,
            r#"{"type":"user","message":{"content":"halla"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use"}]}}"#,
        ];
        fs::write(&path, lines.join("\n")).unwrap();
        let code = ClaudeCode::at(&dir);
        assert_eq!(code.transcript(&id("abc")), Some(path.clone()));
        assert_eq!(code.transcript(&id("annen")), None);
        assert_eq!(last_reply(&path).as_deref(), Some("Ferdig: cargo test er grønn"));
        assert_eq!(last_answer(&path).as_deref(), Some("\n## **Ferdig**: `cargo test` er grønn\nMer"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_turn_is_written_when_turn_duration_comes_after_the_last_prompt() {
        let dir = temp("turn");
        let path = dir.join("abc.jsonl");
        let written = |lines: &[&str], sender: Option<&str>| {
            fs::write(&path, lines.join("\n")).unwrap();
            turn_written(&path, sender, false)
        };
        let prompt = r#"{"type":"user","message":{"content":"halla"}}"#;
        let from_t3 = r#"{"type":"user","message":{"content":[{"type":"text","text":"[nerdr from t3] hei"}]}}"#;
        let from_t30 = r#"{"type":"user","message":{"content":"[nerdr from t30] hei"}}"#;
        let answer = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hei"}]}}"#;
        let tool_result = r#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#;
        let meta = r#"{"type":"user","isMeta":true,"message":{"content":"<local-command>"}}"#;
        let agent = r#"{"type":"user","isSidechain":true,"message":{"content":"til agenten"}}"#;
        let end = r#"{"type":"system","subtype":"turn_duration","durationMs":700}"#;

        assert!(written(&[prompt, answer, end], None));
        assert!(written(&[prompt, answer, end, meta, agent], None));
        assert!(!written(&[prompt, answer, end, prompt], None));
        assert!(!written(&[prompt, tool_result, answer], None));
        assert!(written(&[answer, end], None));
        assert!(!written(&[answer], None));
        // The message from t3 is still in the queue while the turn before it ends.
        assert!(!written(&[prompt, answer, end], Some("t3")));
        assert!(!written(&[from_t3, answer], Some("t3")));
        assert!(written(&[from_t3, answer, end, prompt], Some("t3")));
        assert!(written(&[from_t3, answer, end, from_t30], Some("t3")));
        assert!(written(&[from_t30, answer, end, from_t3], Some("t30")));
        assert!(!written(&[from_t3, answer, end, from_t30], Some("t30")));
        assert!(!turn_written(&dir.join("finnes-ikke.jsonl"), None, false));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn newest_first_without_those_that_run() {
        let dir = temp("recent");
        let project = dir.join("projects/-a-nerdr");
        fs::create_dir_all(&project).unwrap();
        let folder = dir.display().to_string();
        let write = |id: &str, title: &str, seconds: u64| {
            let path = project.join(format!("{id}.jsonl"));
            fs::write(&path, format!("{{\"cwd\":\"{folder}\"}}\n{{\"type\":\"ai-title\",\"aiTitle\":\"{title}\"}}\n")).unwrap();
            set_modified(&path, seconds);
        };
        write("gammel", "Gammel", 100);
        write("ny", "Ny", 300);
        write("kjorer", "Kjører", 200);
        write("rart; navn", "Rart navn", 400);

        let code = ClaudeCode::at(&dir);
        let titles: Vec<_> = code.recent(10, &HashSet::from([id("kjorer")])).into_iter().map(|c| c.title).collect();
        assert_eq!(titles, ["Ny", "Gammel"]);
        assert_eq!(code.recent(1, &HashSet::new()).len(), 1);
        assert_eq!(code.find(&id("gammel")).map(|c| c.title).as_deref(), Some("Gammel"));
        assert_eq!(ConversationId::parse("../-a-nerdr/ny"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_claude_in_another_core_runs_too() {
        let dir = temp("elsewhere");
        let project = dir.join("projects/-a-nerdr");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(dir.join("sessions")).unwrap();
        let folder = dir.display().to_string();
        for (id, title) in [("her", "Her"), ("der", "Der")] {
            fs::write(project.join(format!("{id}.jsonl")), format!("{{\"cwd\":\"{folder}\"}}\n{{\"type\":\"ai-title\",\"aiTitle\":\"{title}\"}}\n")).unwrap();
        }
        let me = std::process::id();
        fs::write(dir.join(format!("sessions/{me}.json")), r#"{"kind":"interactive","sessionId":"der"}"#).unwrap();
        fs::write(dir.join("sessions/4000000000.json"), r#"{"kind":"interactive","sessionId":"her"}"#).unwrap();

        let code = ClaudeCode::at(&dir);
        assert_eq!(code.running(), HashSet::from([id("der")]));
        let titles: Vec<_> = code.recent(10, &HashSet::new()).into_iter().map(|c| c.title).collect();
        assert_eq!(titles, ["Her"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn used_folders_last_used_first_also_without_messages() {
        let dir = temp("folders");
        let write = |project: &str, id: &str, folder: &Path, seconds: u64| {
            fs::create_dir_all(dir.join("projects").join(project)).unwrap();
            fs::create_dir_all(folder).unwrap();
            let path = dir.join("projects").join(project).join(format!("{id}.jsonl"));
            fs::write(&path, format!("{{\"type\":\"user\",\"cwd\":\"{}\"}}\n", folder.display())).unwrap();
            set_modified(&path, seconds);
        };
        let (a, b) = (dir.join("folders/a"), dir.join("folders/b"));
        write("-a", "1", &a, 100);
        write("-a", "2", &a, 300);
        write("-b", "1", &b, 200);
        write("-gone", "1", &dir.join("folders/gone"), 400);
        fs::remove_dir(dir.join("folders/gone")).unwrap();

        assert_eq!(ClaudeCode::at(&dir).used_folders(), [a, b]);
        fs::remove_dir_all(dir).unwrap();
    }
}
