//! Searching for the folder or conversation a new Claude starts in. What the
//! search field does with the keys is not here.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, mem, thread};

use crate::claude_code::ClaudeCode;
use crate::id::ConversationId;
use crate::text::{folder_name, with_tilde};
use crate::time::{Timestamp, short_age};

/// The folders searched under, separated by colon like `PATH`.
pub const ROOTS_VARIABLE: &str = "NERDR_MAPPER";
const DEFAULT_ROOTS: &str = "~";
pub const CONVERSATIONS: usize = 50;
/// A folder with one of these is a project, like an app in a monorepo.
const PROJECT_FILES: [&str; 8] =
    ["package.json", "pom.xml", "build.gradle", "build.gradle.kts", "Cargo.toml", "go.mod", "pyproject.toml", "deno.json"];
/// Built, downloaded or test data, and never a place you start a Claude.
const SKIP: [&str; 12] =
    ["node_modules", "target", "build", "dist", "out", "vendor", "__pycache__", "test", "tests", "__tests__", "fixtures", "mocks"];
/// The folders of macOS in `$HOME`, with more folders than everything else there together.
const SYSTEM_FOLDERS: [&str; 2] = ["Library", "Applications"];
/// Reading these makes macOS ask for access in nerdr's name. As a root in
/// `NERDR_MAPPER` they are still read, for then the user asked for them.
#[cfg(target_os = "macos")]
const PROTECTED_FOLDERS: [&str; 6] = ["Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures"];
#[cfg(not(target_os = "macos"))]
const PROTECTED_FOLDERS: [&str; 0] = [];
/// So many levels under the root of a git repo are searched for projects.
/// Outside a repo all the folders count, but in a repo only the projects do,
/// for there are many more folders than places you start a Claude.
const PROJECT_DEPTH: usize = 4;
/// How often the picker gets the folders that have been read.
const SEND_EVERY: Duration = Duration::from_millis(50);

/// What `NERDR_MAPPER` is set to, or the default when it is not set. For help texts.
pub fn roots_value() -> String {
    env::var(ROOTS_VARIABLE).ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| DEFAULT_ROOTS.into())
}

/// The folders the search reads under.
#[derive(Clone, Debug, PartialEq)]
pub struct Roots(Vec<PathBuf>);

impl Roots {
    /// From `NERDR_MAPPER`, or the home folder when it is not set.
    pub fn from_env() -> Roots {
        let home = PathBuf::from(env::var("HOME").unwrap_or_default());
        Roots::parse(&roots_value(), &home)
    }

    /// Paths that are not absolute are taken from `home`, with or without `~/` first.
    pub fn parse(value: &str, home: &Path) -> Roots {
        Roots(
            value
                .split(':')
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(|m| home.join(m.strip_prefix('~').map_or(m, |r| r.trim_start_matches('/'))))
                .collect(),
        )
    }

    pub fn as_slice(&self) -> &[PathBuf] {
        &self.0
    }
}

/// A folder or a conversation the search can hit.
pub struct Candidate {
    pub folder: PathBuf,
    /// What is shown and searched in: the path with `~` for `$HOME`, or the
    /// folder name and the title of a conversation.
    pub label: String,
    /// The conversation `claude --resume` continues.
    pub conversation: Option<ConversationId>,
    /// How long since the conversation last changed.
    pub age: Option<String>,
}

pub struct Hit<'a> {
    pub candidate: &'a Candidate,
    /// The character positions in `label` the query hit.
    pub indices: &'a [usize],
}

/// What `Search::read_in_background` has read.
pub enum Found {
    /// The folders, and whether they are the last.
    Folders(Vec<PathBuf>, bool),
    Conversations(Vec<Candidate>),
}

type Scored = (i32, usize, Vec<usize>);

pub struct Search {
    folders: Vec<Candidate>,
    read: HashSet<PathBuf>,
    roots: Roots,
    claude_code: ClaudeCode,
    running: HashSet<ConversationId>,
    conversations: Vec<Candidate>,
    query: String,
    /// The score, the place among the candidates and the characters the query
    /// hit, best first. There are many thousand folders, so the hits are only
    /// computed when the query changes.
    hits: Vec<Scored>,
    reading_folders: bool,
    reading_conversations: bool,
    /// Earlier conversations are shown instead of the folders.
    pub conversations_mode: bool,
    stop: Arc<AtomicBool>,
}

impl Search {
    /// The conversations in `running` are going and are not shown. Nothing is
    /// read before `read_in_background`, for without a disk cache the
    /// conversations alone take almost a second.
    pub fn new(conversations_mode: bool, claude_code: ClaudeCode, running: HashSet<ConversationId>, roots: Roots) -> Search {
        Search {
            folders: Vec::new(),
            read: HashSet::new(),
            roots,
            claude_code,
            running,
            conversations: Vec::new(),
            query: String::new(),
            hits: Vec::new(),
            reading_folders: true,
            reading_conversations: true,
            conversations_mode,
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn roots(&self) -> &Roots {
        &self.roots
    }

    /// Reads in a thread of its own, and stops when the search is dropped. The
    /// folders you have used Claude in come first, so they win when the hit is
    /// otherwise equally good. Everything is read again each time a search is
    /// started, so a folder you have just made is in.
    pub fn read_in_background(&self, send: impl Fn(Found) + Send + 'static) {
        let (roots, stop) = (self.roots.clone(), self.stop());
        let (claude_code, running) = (self.claude_code.clone(), self.running.clone());
        let home = PathBuf::from(env::var("HOME").unwrap_or_default());
        thread::spawn(move || {
            let used = claude_code.used_folders().into_iter().filter(|m| !is_hidden(m)).collect();
            send(Found::Folders(used, false));
            if stop.load(Ordering::Relaxed) {
                return;
            }
            send(Found::Conversations(read_conversations(&claude_code, &running)));
            walk(roots.as_slice(), &home, &stop, |folders, done| send(Found::Folders(folders, done)));
        });
    }

    /// `selected` is the place among the hits of the one that is selected. The
    /// folders come after the search is opened, so the one you have selected
    /// stays selected: the place it has now is returned.
    pub fn receive(&mut self, found: Found, selected: usize) -> usize {
        match found {
            Found::Folders(folders, done) => self.add_folders(folders, done, selected),
            Found::Conversations(conversations) => {
                self.conversations = conversations;
                self.reading_conversations = false;
                if self.conversations_mode {
                    self.score_all();
                }
                selected
            }
        }
    }

    /// What is shown has not been read in full.
    pub fn is_reading(&self) -> bool {
        if self.conversations_mode { self.reading_conversations } else { self.reading_folders }
    }

    /// Set when the search is closed, so reading the folders stops.
    pub fn stop(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Folders from a search that is closed can come after a new one is opened.
    pub fn is_reader(&self, stop: &Arc<AtomicBool>) -> bool {
        Arc::ptr_eq(&self.stop, stop)
    }

    fn add_folders(&mut self, folders: Vec<PathBuf>, done: bool, selected: usize) -> usize {
        let selected_folder = self.hit(selected).map(|c| c.folder.clone());
        let from = self.folders.len();
        for folder in folders {
            if self.read.insert(folder.clone()) {
                self.folders.push(Candidate { label: with_tilde(&folder), folder, conversation: None, age: None });
            }
        }
        self.reading_folders &= !done;
        if self.conversations_mode || self.query.is_empty() {
            return selected;
        }
        let new = self.score_from(from);
        self.hits.extend(new);
        self.hits.sort_by_key(|(score, i, _)| (-score, *i));
        selected_folder.and_then(|v| self.hits().iter().position(|t| t.candidate.folder == v)).unwrap_or(selected)
    }

    fn candidates(&self) -> &[Candidate] {
        if self.conversations_mode { &self.conversations } else { &self.folders }
    }

    /// The number of candidates, hit or not.
    pub fn len(&self) -> usize {
        self.candidates().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Computes the hits again.
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.score_all();
    }

    pub fn toggle_mode(&mut self) {
        self.conversations_mode = !self.conversations_mode;
        self.score_all();
    }

    /// The folders are not shown before you type something, for without a query
    /// it is only a long list in alphabetical order.
    fn score_all(&mut self) {
        self.hits = if self.query.is_empty() && !self.conversations_mode { Vec::new() } else { self.score_from(0) };
        self.hits.sort_by_key(|(score, i, _)| (-score, *i));
    }

    fn score_from(&self, from: usize) -> Vec<Scored> {
        self.candidates()[from..]
            .iter()
            .enumerate()
            .filter_map(|(i, c)| candidate_score(c, &self.query).map(|(score, indices)| (score, from + i, indices)))
            .collect()
    }

    /// The candidates the query hits, best first. Equally good ones keep their order.
    pub fn hits(&self) -> Vec<Hit<'_>> {
        let candidates = self.candidates();
        self.hits.iter().map(|(_, i, indices)| Hit { candidate: &candidates[*i], indices }).collect()
    }

    pub fn hit_count(&self) -> usize {
        self.hits.len()
    }

    pub fn hit(&self, place: usize) -> Option<&Candidate> {
        self.hits.get(place).map(|(_, i, _)| &self.candidates()[*i])
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_conversations(claude_code: &ClaudeCode, running: &HashSet<ConversationId>) -> Vec<Candidate> {
    let now = Timestamp::now();
    claude_code
        .recent(CONVERSATIONS, running)
        .into_iter()
        .map(|c| Candidate {
            label: format!("{}  {}", folder_name(&c.folder), c.title),
            age: Some(short_age(now.since(c.changed))),
            conversation: Some(c.id),
            folder: c.folder,
        })
        .collect()
}

/// A worktree in `.claude/worktrees` or a folder like `~/.config` is not a
/// place you start a new Claude.
fn is_hidden(folder: &Path) -> bool {
    folder.components().any(|d| d.as_os_str().to_string_lossy().starts_with('.'))
}

/// The folders under `roots`, level by level, without hidden folders and what
/// is in `SKIP`. They are sent a little at a time, so the picker can be used
/// while the rest is read, and `done` is true for the last. The roots
/// themselves are not included.
pub fn walk(roots: &[PathBuf], home: &Path, stop: &AtomicBool, send: impl Fn(Vec<PathBuf>, bool)) {
    let left_out: Vec<PathBuf> = SYSTEM_FOLDERS.iter().chain(&PROTECTED_FOLDERS).map(|m| home.join(m)).collect();
    // The folder, how deep it is, and how deep the repo it is in starts.
    let mut queue: VecDeque<(PathBuf, usize, Option<usize>)> = roots.iter().map(|r| (r.clone(), 0, None)).collect();
    let (mut read, mut sent) = (Vec::new(), Instant::now());
    while let Some((folder, depth, repo)) = queue.pop_front() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(files) = fs::read_dir(&folder) else { continue };
        let (mut below, mut project, mut git) = (Vec::new(), false, false);
        for file in files.flatten() {
            let (name, Ok(kind)) = (file.file_name(), file.file_type()) else { continue };
            let name = name.to_string_lossy();
            if name == ".git" {
                git = true;
            } else if kind.is_file() && PROJECT_FILES.contains(&&*name) {
                project = true;
            } else if kind.is_dir() && !name.starts_with('.') && !SKIP.contains(&&*name) {
                below.push(file.path());
            }
        }
        let repo = repo.or(git.then_some(depth));
        let in_repo = repo.map(|r| depth - r);
        if depth > 0 && in_repo.is_none_or(|d| d == 0 || project) {
            read.push(folder);
        }
        if in_repo.is_none_or(|d| d < PROJECT_DEPTH) {
            below.sort();
            queue.extend(below.into_iter().filter(|m| !left_out.contains(m)).map(|m| (m, depth + 1, repo)));
        }
        if !read.is_empty() && sent.elapsed() >= SEND_EVERY {
            send(mem::take(&mut read), false);
            sent = Instant::now();
        }
    }
    if !stop.load(Ordering::Relaxed) {
        send(read, true);
    }
}

/// A folder where the query hits in the last part of the path is the one you
/// look for, and stands before the folders under it, like `app` and `web`
/// inside an app.
fn candidate_score(c: &Candidate, query: &str) -> Option<(i32, Vec<usize>)> {
    let (points, indices) = score(query, &c.label)?;
    let last_part = c.label.rfind('/').map_or(0, |i| c.label[..i].chars().count() + 1);
    let in_last = c.conversation.is_none() && indices.first().is_some_and(|&i| i >= last_part);
    Some((points + if in_last { 20 } else { 0 }, indices))
}

/// Hits when the letters in `query` stand in the same order in `text`, without
/// telling upper and lower case apart. Letters next to each other and letters
/// first in a word give more, so `ner` picks `nerdr` over `annet-er`. Every
/// start position is tried, since the first hit is not always the best.
pub fn score(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let query: Vec<char> = query.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let Some(&first) = query.first() else { return Some((0, Vec::new())) };
    let word_start = |i: usize| i == 0 || matches!(text[i - 1], '/' | '-' | '_' | '.' | ' ');

    let mut best: Option<(i32, Vec<usize>)> = None;
    for start in (0..text.len()).filter(|&i| text[i] == first) {
        let mut indices = vec![start];
        for &c in &query[1..] {
            let from = indices.last().unwrap() + 1;
            match (from..text.len()).find(|&i| text[i] == c) {
                Some(i) => indices.push(i),
                None => break,
            }
        }
        if indices.len() < query.len() {
            break;
        }
        let points = indices
            .iter()
            .enumerate()
            .map(|(n, &i)| 1 + if word_start(i) { 8 } else { 0 } + if n > 0 && indices[n - 1] + 1 == i { 5 } else { 0 })
            .sum::<i32>()
            - text.len() as i32 / 8;
        if best.as_ref().is_none_or(|(b, _)| points > *b) {
            best = Some((points, indices));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn all_the_folders_outside_a_repo_and_the_projects_in_it() {
        let home = env::temp_dir().join(format!("nerdr-walk-{}", std::process::id()));
        for (m, file) in [
            ("notater/2026", "a.md"),
            ("Library/Caches", "a"),
            ("git/mono", ".git"),
            ("git/mono/apps/web", "package.json"),
            ("git/mono/docs", "README.md"),
            ("git/mono/apps/web/node_modules/pakke", "package.json"),
            ("git/mono/apps/web/tests/mock", "package.json"),
            ("git/mono/.skjult/app", "Cargo.toml"),
            ("git/mono/a/b/c/d/e", "go.mod"),
        ] {
            fs::create_dir_all(home.join(m)).unwrap();
            fs::write(home.join(m).join(file), "").unwrap();
        }
        let (found, done) = (Mutex::new(Vec::new()), AtomicBool::new(false));
        walk(std::slice::from_ref(&home), &home, &AtomicBool::new(false), |folders, last| {
            found.lock().unwrap().extend(folders);
            done.store(last, Ordering::Relaxed);
        });
        let found: Vec<_> = found.into_inner().unwrap().iter().map(|p| p.strip_prefix(&home).unwrap().to_path_buf()).collect();
        let nearest_first = ["git", "notater", "git/mono", "notater/2026", "git/mono/apps/web"];
        assert_eq!(found, nearest_first.map(PathBuf::from));
        assert!(done.into_inner());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_folders_macos_protects_only_as_a_root() {
        let home = env::temp_dir().join(format!("nerdr-walk-protected-{}", std::process::id()));
        fs::create_dir_all(home.join("Documents/prosjekt")).unwrap();
        let found = |roots: &[PathBuf]| {
            let found = Mutex::new(Vec::new());
            walk(roots, &home, &AtomicBool::new(false), |folders, _| found.lock().unwrap().extend(folders));
            found.into_inner().unwrap()
        };
        let under_home = found(std::slice::from_ref(&home));
        assert_eq!(under_home.contains(&home.join("Documents/prosjekt")), cfg!(not(target_os = "macos")));
        assert_eq!(found(&[home.join("Documents")]), [home.join("Documents/prosjekt")]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn roots_from_home_with_or_without_tilde() {
        let roots = Roots::parse("~/git: kode ::/abs/sti:~", Path::new("/h"));
        assert_eq!(roots.as_slice(), [Path::new("/h/git"), Path::new("/h/kode"), Path::new("/abs/sti"), Path::new("/h")]);
    }

    #[test]
    fn a_hit_in_the_last_part_of_the_path_stands_first() {
        let folder = |label: &str| Candidate { folder: PathBuf::from(label), label: label.into(), conversation: None, age: None };
        let p = |label: &str| candidate_score(&folder(label), "nettside").unwrap().0;
        assert!(p("~/git/mono/apps/nettside-blogg") > p("~/git/mono/apps/nettside-butikk/app"));
    }

    #[test]
    fn the_letters_in_order_without_telling_case_apart() {
        assert_eq!(score("NRD", "~/git/nerdr").map(|(_, t)| t), Some(vec![6, 8, 9]));
        assert_eq!(score("rn", "~/git/nerdr"), None);
        assert!(score("", "hva som helst").is_some());
    }

    #[test]
    fn word_start_and_adjacent_letters_win() {
        let p = |query, text| score(query, text).unwrap().0;
        assert!(p("ner", "~/kode/nerdr") > p("ner", "~/git/annet-er"));
        // The first n is in «annet», but the best hit is in «nerdr».
        assert_eq!(score("nerdr", "~/git/annet-nerdr").map(|(_, t)| t[0]), Some(12));
    }

    fn search_with(folders: &[&str]) -> Search {
        let mut search = Search::new(false, ClaudeCode::at("/finnes/ikke"), HashSet::new(), Roots::parse("~", Path::new("/h")));
        search.receive(Found::Folders(folders.iter().map(PathBuf::from).collect(), true), 0);
        search
    }

    #[test]
    fn no_folders_are_shown_before_the_query_has_text() {
        let mut search = search_with(&["/h/a", "/h/b"]);
        assert_eq!((search.len(), search.hit_count()), (2, 0));
        search.set_query("a");
        assert_eq!(search.hit(0).map(|c| c.folder.clone()), Some(PathBuf::from("/h/a")));
    }

    #[test]
    fn the_selected_folder_stays_selected_when_more_folders_come() {
        let mut search = search_with(&["/h/x/app"]);
        search.set_query("app");
        assert_eq!(search.hit_count(), 1);
        let place = search.receive(Found::Folders(vec!["/h/app".into(), "/h/y/app".into()], false), 0);
        assert_eq!(search.hit(place).map(|c| c.folder.clone()), Some(PathBuf::from("/h/x/app")));
        assert_eq!(search.hit_count(), 3);
    }

    #[test]
    fn the_conversations_come_with_the_folder_and_title_to_search_in() {
        let dir = env::temp_dir().join(format!("nerdr-search-{}", std::process::id()));
        let project = dir.join("projects/-a");
        fs::create_dir_all(&project).unwrap();
        let folder = dir.join("nerdr");
        fs::create_dir_all(&folder).unwrap();
        let line = format!("{{\"cwd\":\"{}\"}}\n{{\"type\":\"ai-title\",\"aiTitle\":\"Fiks testene\"}}\n", folder.display());
        fs::write(project.join("abc.jsonl"), line).unwrap();
        let mut search = Search::new(true, ClaudeCode::at(&dir), HashSet::new(), Roots::parse("~", Path::new("/h")));
        search.receive(Found::Conversations(read_conversations(&ClaudeCode::at(&dir), &HashSet::new())), 0);
        search.set_query("fiks");
        let hit = search.hit(0).unwrap();
        assert_eq!((hit.label.as_str(), hit.conversation.as_ref().map(ConversationId::as_str)), ("nerdr  Fiks testene", Some("abc")));
        assert_eq!(hit.age.as_deref(), Some("<1m"));
        fs::remove_dir_all(dir).unwrap();
    }
}
