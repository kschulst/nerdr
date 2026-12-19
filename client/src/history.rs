//! Everything you and Claude have written in the conversations Claude Code keeps, to
//! search in. Tool calls, their results, agents Claude started and what Claude Code
//! puts into your messages are left out, for they hit almost any word.
//!
//! The transcripts only grow, so each is read from where the last read stopped.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::Value;

use crate::claude_code::ClaudeCode;
use crate::id::ConversationId;
use crate::time::Timestamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Claude,
    /// Another Claude, which `nerdr ny` and `nerdr-core send` mark.
    Agent,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub who: Who,
    pub at: Timestamp,
    pub text: String,
    /// `text` with each char lowercased on its own, so the chars stand at the same places.
    lower: String,
}

#[derive(Clone, Debug, Default)]
pub struct Conversation {
    pub folder: Option<PathBuf>,
    pub branch: Option<String>,
    own_title: Option<String>,
    ai_title: Option<String>,
    last_prompt: Option<String>,
    pub started: Option<Timestamp>,
    pub changed: Timestamp,
    pub messages: Arc<Vec<Message>>,
    /// The repo and the number.
    pub prs: Vec<(String, u64)>,
    /// Lines added and removed.
    pub lines: Option<(u64, u64)>,
    pub folder_exists: bool,
    read: u64,
    /// The length of the transcript when its start and end were read.
    summarized: u64,
}

impl Conversation {
    pub fn title(&self) -> Option<&str> {
        self.own_title.as_deref().or(self.ai_title.as_deref()).or(self.last_prompt.as_deref())
    }

    /// Messages from you, which is how long it has gone on.
    pub fn turns(&self) -> usize {
        self.messages.iter().filter(|m| m.who == Who::You).count()
    }
}

#[derive(Clone, Default)]
pub struct History {
    pub conversations: HashMap<ConversationId, Conversation>,
}

/// How often a long read shows what it has so far. The first comes sooner, so the newest
/// are there before you have read the list.
const PROGRESS: Duration = Duration::from_millis(250);
const FIRST_PROGRESS: Duration = Duration::from_millis(50);

impl History {
    /// The title, the first and last prompt, the folder and the branch of every
    /// conversation, from the start and end of the transcripts, so you can find a session
    /// without reading what was written in it. A transcript is read again when it has grown.
    /// The newest first, and `progress` gets what is read so far now and then, since opening
    /// every transcript can take seconds where a scanner checks each file.
    pub fn refresh_summaries(&mut self, claude_code: &ClaudeCode, mut progress: impl FnMut(&History)) {
        read_utc_offset();
        let (mut shown, mut wait) = (Instant::now(), FIRST_PROGRESS);
        let files = newest_first(claude_code);
        for (id, path, length, modified) in &files {
            let (path, length) = (path.as_path(), *length);
            let c = self.conversations.entry(id.clone()).or_default();
            if length == c.summarized || length == c.read {
                continue;
            }
            summarize(path, length, c);
            c.summarized = length;
            c.changed = c.changed.max(Timestamp::from_system(*modified));
            c.folder_exists = c.folder.as_ref().is_some_and(|f| f.is_dir());
            if shown.elapsed() >= wait {
                progress(self);
                shown = Instant::now();
                wait = PROGRESS;
            }
        }
        self.keep_only(&files);
    }

    /// Reads what is new since the last time. A file that got shorter is read again.
    pub fn refresh(&mut self, claude_code: &ClaudeCode) {
        self.refresh_with(claude_code, |_| {});
    }

    /// The newest first, and `progress` gets what is read so far now and then, so the hits
    /// in them come while the old ones are read.
    pub fn refresh_with(&mut self, claude_code: &ClaudeCode, mut progress: impl FnMut(&History)) {
        read_utc_offset();
        let (mut shown, mut wait) = (Instant::now(), FIRST_PROGRESS);
        let files = newest_first(claude_code);
        for (id, path, length, _) in &files {
            let length = *length;
            let c = self.conversations.entry(id.clone()).or_default();
            if length < c.read {
                *c = Conversation::default();
            }
            if length > c.read {
                read_from(path, c);
            }
            c.folder_exists = c.folder.as_ref().is_some_and(|f| f.is_dir());
            if shown.elapsed() >= wait {
                progress(self);
                shown = Instant::now();
                wait = PROGRESS;
            }
        }
        self.conversations.retain(|_, c| c.title().is_some());
        self.keep_only(&files);
    }

    /// Claude Code deletes old transcripts, and one without a file cannot be continued.
    fn keep_only(&mut self, files: &[(ConversationId, PathBuf, u64, SystemTime)]) {
        let exists: HashSet<&ConversationId> = files.iter().map(|f| &f.0).collect();
        self.conversations.retain(|id, _| exists.contains(id));
    }
}

fn newest_first(claude_code: &ClaudeCode) -> Vec<(ConversationId, PathBuf, u64, SystemTime)> {
    let mut files: Vec<_> = claude_code
        .transcripts()
        .into_iter()
        .filter_map(|(id, path)| {
            let m = fs::metadata(&path).ok()?;
            Some((id, path, m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.3));
    // The same id under two project folders would share where it was read to, so the newest wins.
    let mut seen = HashSet::new();
    files.retain(|f| seen.insert(f.0.clone()));
    files
}

/// How much of a message is shown around a hit, in chars.
const BEFORE: usize = 50;
const SNIPPET: usize = 220;
const SNIPPETS: usize = 3;

pub struct Found {
    pub id: ConversationId,
    pub score: i32,
    /// The chars in the title the query hit.
    pub title_hits: Vec<usize>,
    /// The best messages first.
    pub snippets: Vec<Snippet>,
    /// The messages with a hit.
    pub hit_count: usize,
}

pub struct Snippet {
    pub who: Who,
    pub at: Timestamp,
    /// Where the message is among the messages of the conversation.
    pub message: usize,
    /// On one line, with `…` where it is cut.
    pub text: String,
    pub hits: Vec<usize>,
}

impl History {
    /// Each word must be in the title, the folder, the branch or what you asked first and
    /// last, and with `in_messages` also in a message. A word in the title counts most, and
    /// in your messages more than in Claude's, since you look for what you asked about.
    /// Equally good ones are newest first.
    pub fn find(&self, query: &str, in_messages: bool) -> Vec<Found> {
        let words: Vec<String> = query.split_whitespace().map(lowercase).collect();
        let mut found: Vec<(Found, Timestamp)> = self
            .conversations
            .iter()
            .filter_map(|(id, c)| Some((find_in(id, c, &words, in_messages)?, c.changed)))
            .collect();
        found.sort_by_key(|(f, changed)| (std::cmp::Reverse(f.score), std::cmp::Reverse(*changed)));
        found.into_iter().map(|(f, _)| f).collect()
    }
}

fn find_in(id: &ConversationId, c: &Conversation, words: &[String], search_messages: bool) -> Option<Found> {
    let title = c.title()?;
    let title_lower = lowercase(title);
    let place = format!(
        "{} {}",
        c.folder.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy()).unwrap_or_default(),
        c.branch.as_deref().unwrap_or_default()
    );
    let place = lowercase(&place);
    let mut score = 0;
    let mut title_hits = Vec::new();
    // For each message the number of words it has.
    let mut in_messages = vec![0usize; c.messages.len()];
    for w in words {
        let mut best = 0;
        if let Some(b) = title_lower.find(w.as_str()) {
            let start = title_lower[..b].chars().count();
            title_hits.extend(start..start + w.chars().count());
            best = 40;
        } else if let Some((points, chars)) = crate::search::score(w, title).filter(|(p, _)| *p >= w.chars().count() as i32 * 6) {
            title_hits.extend(chars);
            best = points.min(30);
        }
        if place.contains(w.as_str()) {
            best = best.max(25);
        }
        let mut in_text = 0;
        for (i, m) in c.messages.iter().enumerate().filter(|_| search_messages) {
            if m.lower.contains(w.as_str()) {
                in_messages[i] += 1;
                in_text = in_text.max(if m.who == Who::You { 15 } else { 10 });
            }
        }
        if best == 0 && in_text == 0 {
            return None;
        }
        score += best.max(in_text);
    }
    title_hits.sort_unstable();
    title_hits.dedup();

    let most = in_messages.iter().copied().max().unwrap_or(0);
    let mut best: Vec<usize> = (0..c.messages.len()).filter(|&i| most > 0 && in_messages[i] == most).collect();
    let hit_count = best.len();
    best.sort_by_key(|&i| (c.messages[i].who != Who::You, std::cmp::Reverse(i)));
    let snippets = best.into_iter().take(SNIPPETS).map(|i| snippet(&c.messages[i], i, words)).collect();
    Some(Found { id: id.clone(), score, title_hits, snippets, hit_count })
}

fn snippet(m: &Message, message: usize, words: &[String]) -> Snippet {
    let chars: Vec<char> = m.text.chars().collect();
    let mut hits: Vec<(usize, usize)> = words
        .iter()
        .flat_map(|w| m.lower.match_indices(w.as_str()).map(|(b, s)| (m.lower[..b].chars().count(), s.chars().count())))
        .collect();
    hits.sort_unstable();
    let first = hits.first().map_or(0, |h| h.0);
    let mut start = first.saturating_sub(BEFORE);
    while start > 0 && start < first && !chars[start - 1].is_whitespace() {
        start += 1;
    }
    let end = (start + SNIPPET).min(chars.len());
    let mut text: String = if start > 0 { "…".into() } else { String::new() };
    let mut last_space = false;
    // Whitespace becomes one space, so the places of the hits move with it.
    let mut map = vec![0usize; end - start];
    for (n, &ch) in chars[start..end].iter().enumerate() {
        map[n] = text.chars().count();
        let space = ch.is_whitespace();
        if !(space && last_space) {
            text.push(if space { ' ' } else { ch });
        }
        last_space = space;
    }
    if end < chars.len() {
        text.push('…');
    }
    let shown: Vec<usize> = hits
        .iter()
        .flat_map(|&(at, len)| at..at + len)
        .filter(|&i| i >= start && i < end)
        .map(|i| map[i - start])
        .collect();
    Snippet { who: m.who, at: m.at, message, text, hits: shown }
}

/// The chars in the whole message the query hits, for showing it in full.
pub fn marks(m: &Message, query: &str) -> Vec<usize> {
    let mut marks: Vec<usize> = query
        .split_whitespace()
        .map(lowercase)
        .flat_map(|w| {
            let len = w.chars().count();
            m.lower.match_indices(w.as_str()).map(|(b, _)| m.lower[..b].chars().count()).flat_map(move |at| at..at + len).collect::<Vec<_>>()
        })
        .collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

pub fn lowercase(s: &str) -> String {
    s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(rename = "type", borrow)]
    kind: Option<&'a str>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_meta: bool,
    message: Option<Value>,
    #[serde(borrow)]
    timestamp: Option<&'a str>,
    cwd: Option<PathBuf>,
    git_branch: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    last_prompt: Option<String>,
    pr_number: Option<u64>,
    pr_repository: Option<String>,
    total_lines_added: Option<u64>,
    total_lines_removed: Option<u64>,
}

fn read_from(path: &Path, c: &mut Conversation) {
    let Ok(mut file) = File::open(path) else { return };
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(c.read)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return;
    }
    // A line Claude Code is writing is read the next time.
    let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else { return };
    c.read += end as u64 + 1;
    let types = memchr::memmem::Finder::new(TYPE);
    let mut messages = std::mem::take(Arc::make_mut(&mut c.messages));
    for line in bytes[..end].split(|&b| b == b'\n') {
        if let Some(m) = take(line, c, &types) {
            note(c, &m);
            messages.push(m);
        }
    }
    c.messages = Arc::new(messages);
}

fn note(c: &mut Conversation, m: &Message) {
    c.started.get_or_insert(m.at);
    c.changed = c.changed.max(m.at);
}

/// The end of a transcript, where the title and the last prompt are rewritten after each
/// turn. A few KB is almost always enough, and more is read only when the title is not found.
fn summarize(path: &Path, length: u64, c: &mut Conversation) {
    let Ok(mut file) = File::open(path) else { return };
    let types = memchr::memmem::Finder::new(TYPE);
    let mut read = |from: u64, to: u64| -> Vec<u8> {
        let mut bytes = vec![0; (to - from) as usize];
        if file.seek(SeekFrom::Start(from)).is_err() || file.read_exact(&mut bytes).is_err() {
            return Vec::new();
        }
        bytes
    };
    for size in [TAIL, BIG_TAIL] {
        let from = length.saturating_sub(size);
        let tail = read(from, length);
        // The first line can be cut where the tail starts.
        let lines = tail.split(|&b| b == b'\n').skip(usize::from(from > 0));
        for line in lines {
            if let Some(m) = take(line, c, &types) {
                c.changed = c.changed.max(m.at);
            }
        }
        // The last prompt is a title too, but only when Claude Code has not made one.
        if c.own_title.is_some() || c.ai_title.is_some() || from == 0 {
            break;
        }
    }
}

const TAIL: u64 = 16 * 1024;
const BIG_TAIL: u64 = 256 * 1024;

/// What a line says about the conversation goes into `c`, and a message you or Claude wrote
/// is given back.
fn take(line: &[u8], c: &mut Conversation, types: &memchr::memmem::Finder) -> Option<Message> {
    if from_tools(line, types) {
        return None;
    }
    let l = serde_json::from_slice::<Line>(line).ok()?;
    let at = l.timestamp.and_then(parse_time);
    match l.kind {
        Some("custom-title") => c.own_title = l.custom_title.or(c.own_title.take()),
        Some("ai-title") => c.ai_title = l.ai_title.or(c.ai_title.take()),
        Some("last-prompt") => {
            let first = l.last_prompt.as_deref().and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()));
            c.last_prompt = first.map(str::to_string).or(c.last_prompt.take());
        }
        Some("pr-link") => {
            if let (Some(repo), Some(n)) = (l.pr_repository, l.pr_number)
                && !c.prs.iter().any(|p| p.0 == repo && p.1 == n)
            {
                c.prs.push((repo, n));
            }
        }
        Some("cost-state") => {
            if let (Some(a), Some(r)) = (l.total_lines_added, l.total_lines_removed) {
                c.lines = Some((a, r));
            }
        }
        Some(kind @ ("user" | "assistant")) if !l.is_sidechain && !l.is_meta => {
            c.folder = l.cwd.or(c.folder.take());
            c.branch = l.git_branch.filter(|b| !b.is_empty() && b != "HEAD").or(c.branch.take());
            let who = if kind == "user" { Who::You } else { Who::Claude };
            let text = l.message.as_ref().map(|m| written(&m["content"], who)).unwrap_or_default();
            let text = without_tags(&text);
            let (who, text) = match text.trim().strip_prefix("[nerdr from ") {
                Some(rest) if who == Who::You => (Who::Agent, rest.split_once("] ").map_or(rest, |(_, t)| t).trim()),
                _ => (who, text.trim()),
            };
            if !text.is_empty() && !text.starts_with("[Request interrupted") {
                let at = at.unwrap_or(c.changed);
                return Some(Message { who, at, text: text.to_string(), lower: lowercase(text) });
            }
        }
        _ => {}
    }
    None
}

const TYPE: &[u8] = b"\"type\":\"";
/// Most of a transcript, so they are left out before the JSON is parsed.
const FROM_TOOLS: [&[u8]; 5] = [b"tool_result\"", b"tool_use\"", b"thinking\"", b"attachment\"", b"api-request"];

/// Claude Code writes compact JSON, and quotes in what someone wrote are escaped, so
/// `"type":"` is only found where a type is.
fn from_tools(line: &[u8], types: &memchr::memmem::Finder) -> bool {
    types.find_iter(line).any(|i| FROM_TOOLS.iter().any(|t| line[i + TYPE.len()..].starts_with(t)))
}

/// The text blocks, not tool calls or results.
fn written(content: &Value, who: Who) -> String {
    match content {
        Value::String(s) if who == Who::You => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Without `<system-reminder>…</system-reminder>` and the other blocks Claude Code puts into a
/// message. Their names have a dash or an underscore, which tags in what you write rarely have.
fn without_tags(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        let Some(name_end) = rest[i..].find('>').map(|e| i + e) else { break };
        let name = &rest[i + 1..name_end];
        let is_block = name.contains(['-', '_']) && name.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '_');
        let close = format!("</{name}>");
        match rest[name_end..].find(&close).filter(|_| is_block) {
            Some(c) => {
                out.push_str(&rest[..i]);
                rest = &rest[name_end + c + close.len()..];
            }
            None => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `2026-12-19T10:04:05.123Z`, which is how Claude Code writes the time.
pub fn parse_time(s: &str) -> Option<Timestamp> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let millis = s.get(19..).filter(|r| r.starts_with('.')).and_then(|r| r[1..].get(..3)?.parse::<i64>().ok()).unwrap_or(0);
    let days = days_from_civil(y, mo, d);
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec;
    u64::try_from(secs * 1000 + millis).ok().map(Timestamp::from_millis)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Seconds east of UTC, read once from `date`, since std has no time zones.
static UTC_OFFSET: OnceLock<i64> = OnceLock::new();

/// Starts `date`, so it is done where the transcripts are read and not where the times are
/// drawn. Until then the times are in UTC.
fn read_utc_offset() {
    UTC_OFFSET.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output().ok();
        let s = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let sign = if s.starts_with('-') { -1 } else { 1 };
        let digits = s.trim_start_matches(['+', '-']);
        let (h, m) = (digits.get(..2).and_then(|h| h.parse::<i64>().ok()), digits.get(2..4).and_then(|m| m.parse::<i64>().ok()));
        sign * (h.unwrap_or(0) * 3600 + m.unwrap_or(0) * 60)
    });
}

fn utc_offset() -> i64 {
    UTC_OFFSET.get().copied().unwrap_or(0)
}

/// The local day, as days since the epoch.
pub fn local_day(t: Timestamp) -> i64 {
    (t.millis() as i64 / 1000 + utc_offset()).div_euclid(86_400)
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "mai", "jun", "jul", "aug", "sep", "okt", "nov", "des"];

/// `14:32` today, `i går 14:32`, `18. des` this year and `18. des 2025` before.
pub fn when(t: Timestamp, now: Timestamp) -> String {
    let local = t.millis() as i64 / 1000 + utc_offset();
    let (day, clock) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let hm = format!("{:02}:{:02}", clock / 3600, clock % 3600 / 60);
    let today = local_day(now);
    let (y, m, d) = civil_from_days(day);
    let (this_year, _, _) = civil_from_days(today);
    match today - day {
        0 => hm,
        1 => format!("i går {hm}"),
        _ if y == this_year => format!("{d}. {}", MONTHS[m as usize - 1]),
        _ => format!("{d}. {} {y}", MONTHS[m as usize - 1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_claude_code_writes() {
        let t = parse_time("2026-12-19T10:04:05.123Z").unwrap();
        assert_eq!(t.millis(), 1_797_674_645_123);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(parse_time("i går"), None);
    }

    #[test]
    fn blocks_from_claude_code_are_left_out_but_not_tags_you_write() {
        let s = "før <system-reminder>regler\nStrise</system-reminder>etter <div>x</div> a<b";
        assert_eq!(without_tags(s), "før etter <div>x</div> a<b");
    }

    #[test]
    fn only_what_you_and_claude_wrote() {
        let dir = std::env::temp_dir().join(format!("nerdr-history-{}", std::process::id()));
        let project = dir.join("projects/-a");
        fs::create_dir_all(&project).unwrap();
        let lines = [
            r#"{"type":"user","cwd":"/tmp","gitBranch":"main","timestamp":"2026-12-18T10:00:00.000Z","message":{"content":"Fiks persistensen<system-reminder>Strise</system-reminder>"}}"#,
            r#"{"type":"user","isMeta":true,"timestamp":"2026-12-18T10:00:01.000Z","message":{"content":"skill"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-18T10:00:02.000Z","message":{"content":[{"type":"text","text":"Ferdig med \"type\":\"tool_use\""}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-18T10:00:02.500Z","message":{"content":[{"type":"tool_use","input":{"x":"Strise"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-18T10:00:03.000Z","message":{"content":[{"type":"tool_result","content":"Strise"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"agent"}]}}"#,
            r#"{"type":"ai-title","aiTitle":"Persistens"}"#,
            r#"{"type":"pr-link","prNumber":42,"prRepository":"a/b"}"#,
            "",
        ];
        fs::write(project.join("abc.jsonl"), lines.join("\n")).unwrap();
        let mut h = History::default();
        h.refresh(&ClaudeCode::at(&dir));
        let c = &h.conversations[&ConversationId::parse("abc").unwrap()];
        let texts: Vec<_> = c.messages.iter().map(|m| (m.who, m.text.as_str())).collect();
        assert_eq!(texts, [(Who::You, "Fiks persistensen"), (Who::Claude, "Ferdig med \"type\":\"tool_use\"")]);
        assert_eq!((c.title(), c.prs.as_slice(), c.branch.as_deref()), (Some("Persistens"), &[("a/b".to_string(), 42)][..], Some("main")));

        let more = r#"{"type":"user","timestamp":"2026-12-19T10:00:00.000Z","message":{"content":"Mer"}}"#;
        fs::write(project.join("abc.jsonl"), format!("{}{more}\n", lines.join("\n"))).unwrap();
        h.refresh(&ClaudeCode::at(&dir));
        let c = &h.conversations[&ConversationId::parse("abc").unwrap()];
        assert_eq!((c.messages.len(), c.changed), (3, parse_time("2026-12-19T10:00:00.000Z").unwrap()));
        let found = h.find("persistensen", true);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].snippets[0].text, "Fiks persistensen");
        assert_eq!(found[0].snippets[0].hits, (5..17).collect::<Vec<_>>());
        assert!(h.find("strise", true).is_empty());
        assert_eq!(h.find("", true).len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_session_is_found_by_its_title_and_place_and_what_was_written_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("nerdr-history-summary-{}", std::process::id()));
        let project = dir.join("projects/-a");
        fs::create_dir_all(&project).unwrap();
        let user = |text: &str, at: &str| format!(r#"{{"type":"user","cwd":"/tmp","gitBranch":"fiks","timestamp":"{at}","message":{{"content":"{text}"}}}}"#);
        let padding = format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#, "x".repeat(40_000));
        let lines = [
            user("Fiks persistensen", "2026-12-18T10:00:00.000Z"),
            padding,
            user("midt i: jamf skanner", "2026-12-18T10:05:00.000Z"),
            r#"{"type":"ai-title","aiTitle":"Lagring"}"#.to_string(),
            r#"{"type":"last-prompt","lastPrompt":"push når du er ferdig"}"#.to_string(),
        ];
        fs::write(project.join("abc.jsonl"), lines.join("\n") + "\n").unwrap();
        let id = ConversationId::parse("abc").unwrap();
        let mut h = History::default();
        h.refresh_summaries(&ClaudeCode::at(&dir), |_| {});
        let c = &h.conversations[&id];
        assert_eq!((c.title(), c.branch.as_deref()), (Some("Lagring"), Some("fiks")));
        assert!(c.messages.is_empty());
        for word in ["lagring", "fiks"] {
            assert_eq!(h.find(word, false).len(), 1, "{word}");
        }
        assert!(h.find("persistensen", false).is_empty());

        h.refresh(&ClaudeCode::at(&dir));
        for word in ["persistensen", "jamf"] {
            assert_eq!(h.find(word, true).len(), 1, "{word}");
            assert!(h.find(word, false).is_empty(), "{word}");
        }

        fs::remove_file(project.join("abc.jsonl")).unwrap();
        h.refresh_summaries(&ClaudeCode::at(&dir), |_| {});
        assert!(h.conversations.is_empty(), "a deleted transcript cannot be continued");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_snippet_starts_at_a_word_before_the_hit_and_is_on_one_line() {
        let text = format!("{} ord\n\nmed treff her", "a".repeat(80));
        let m = Message { who: Who::You, at: Timestamp::default(), lower: lowercase(&text), text };
        let s = snippet(&m, 0, &["treff".into()]);
        assert_eq!(s.text, "…ord med treff her");
        assert_eq!(s.hits, (9..14).collect::<Vec<_>>());
    }
}
