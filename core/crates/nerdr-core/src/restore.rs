use crate::dirs;
use crate::log;
use crate::terminal::vt::now_ms;
use nerdr_core_protocol::restore::Previous;
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::Terminal;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// At shutdown the system signals the programs and the core at about the same moment. A
/// program that ended just before the core heard of it was ended by the shutdown.
pub const GRACE: Duration = Duration::from_secs(5);

const LIST: &str = "terminals.json";
const PREVIOUS_LIST: &str = "previous.json";
const SCREENS: &str = "screens";
const PREVIOUS_SCREENS: &str = "previous-screens";

/// From the end, so the newest part of a long history is the one kept.
const MAX_SCREEN_BYTES: usize = 4 * 1024 * 1024;

/// A terminal as it goes into the list, with when its program ended.
pub struct Item {
    pub terminal: Terminal,
    pub session: Session,
    pub ended: Option<Instant>,
}

/// The default saves nothing, for tests without a state directory.
#[derive(Default)]
pub struct Saver {
    dir: Option<PathBuf>,
    previous: Option<Previous>,
    /// Removed within `GRACE` of their program ending, so still in the list.
    departed: Vec<Item>,
    unsaved: bool,
    resave_at: Option<Instant>,
}

impl Saver {
    /// The list of the core before becomes the previous one. A core that never wrote a list
    /// leaves the previous one as it was, so it is still there for a client to take.
    pub fn open(dir: &Path) -> Saver {
        let list = dir.join(LIST);
        if list.exists() {
            let _ = fs::remove_dir_all(dir.join(PREVIOUS_SCREENS));
            let _ = fs::rename(dir.join(SCREENS), dir.join(PREVIOUS_SCREENS));
            if let Err(e) = fs::rename(&list, dir.join(PREVIOUS_LIST)) {
                log::line(format!("cannot keep the previous list: {e}"));
            }
        }
        let previous = read(&dir.join(PREVIOUS_LIST));
        if let Some(p) = &previous {
            log::line(format!(
                "the previous core ran {} terminals",
                p.terminals.len()
            ));
        }
        Saver {
            dir: Some(dir.to_path_buf()),
            previous,
            departed: Vec::new(),
            unsaved: false,
            resave_at: None,
        }
    }

    /// For a core that took over the terminals of the one before: they still run, so there is
    /// no previous list to give.
    pub fn resume(dir: &Path) -> Saver {
        Saver {
            dir: Some(dir.to_path_buf()),
            previous: None,
            departed: Vec::new(),
            unsaved: true,
            resave_at: None,
        }
    }

    pub fn take(&mut self) -> Option<Previous> {
        let previous = self.previous.take();
        if let (Some(_), Some(dir)) = (&previous, &self.dir) {
            let _ = fs::remove_file(dir.join(PREVIOUS_LIST));
        }
        previous
    }

    /// The id comes from a client, so only one of ours reaches the file system.
    pub fn previous_screen(&self, id: &str) -> Option<Vec<u8>> {
        let number = id.strip_prefix('t')?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let dir = self.dir.as_ref()?.join(PREVIOUS_SCREENS);
        fs::read(dir.join(format!("{id}.vt"))).ok()
    }

    /// Where a terminal's screen goes at shutdown. None when the directory cannot be made.
    pub fn screen_path(&self, id: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?.join(SCREENS);
        match dirs::create_private_dir(&dir) {
            Ok(()) => Some(dir.join(format!("{id}.vt"))),
            Err(e) => {
                log::line(e);
                None
            }
        }
    }

    pub fn changed(&mut self) {
        self.unsaved = true;
    }

    pub fn departed(&mut self, item: Item, now: Instant) {
        if kept(item.ended, now) {
            self.departed.push(item);
        }
        self.unsaved = true;
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.resave_at
    }

    /// Something changed, or a program that ended has been gone for longer than `GRACE`.
    pub fn due(&self, now: Instant) -> bool {
        self.dir.is_some() && (self.unsaved || self.resave_at.is_some_and(|at| at <= now))
    }

    pub fn save(&mut self, terminals: Vec<Item>, now: Instant) {
        let Some(dir) = self.dir.as_ref() else {
            return;
        };
        self.departed.retain(|d| kept(d.ended, now));
        let mut items: Vec<&Item> = terminals
            .iter()
            .chain(&self.departed)
            .filter(|i| kept(i.ended, now))
            .collect();
        items.sort_by_key(|i| number(&i.terminal.id));
        self.resave_at = items
            .iter()
            .filter_map(|i| i.ended)
            .min()
            .map(|e| e + GRACE);
        write(&dir.join(LIST), &list(&items));
        self.unsaved = false;
    }
}

fn kept(ended: Option<Instant>, now: Instant) -> bool {
    ended.is_none_or(|e| now < e + GRACE)
}

fn number(id: &str) -> u64 {
    id.trim_start_matches('t').parse().unwrap_or(u64::MAX)
}

fn list(items: &[&Item]) -> Previous {
    let mut sessions: Vec<Session> = Vec::new();
    for item in items {
        if !sessions.iter().any(|s| s.id == item.session.id) {
            sessions.push(item.session.clone());
        }
    }
    Previous {
        saved: now_ms(),
        terminals: items.iter().map(|i| i.terminal.clone()).collect(),
        sessions,
    }
}

fn read(path: &Path) -> Option<Previous> {
    let text = fs::read(path).ok()?;
    match serde_json::from_slice::<Previous>(&text) {
        Ok(p) if p.terminals.is_empty() => None,
        Ok(p) => Some(p),
        Err(e) => {
            log::line(format!("cannot read {}: {e}", path.display()));
            None
        }
    }
}

/// Through a temporary file, so a core killed in the middle leaves the list it had.
fn write(path: &Path, previous: &Previous) {
    let tmp = path.with_extension("tmp");
    let written = serde_json::to_vec(previous)
        .map_err(std::io::Error::other)
        .and_then(|json| write_private(&tmp, &json))
        .and_then(|()| fs::rename(&tmp, path));
    if let Err(e) = written {
        log::line(format!("cannot write {}: {e}", path.display()));
    }
}

/// The command line can hold a prompt, and the history anything the user saw.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)
}

pub fn write_screen(path: &Path, screen: Vec<u8>) {
    if let Err(e) = write_private(path, &crop(screen)) {
        log::line(format!("cannot write {}: {e}", path.display()));
    }
}

/// Cut at a line start, so the first line is not half of one.
fn crop(screen: Vec<u8>) -> Vec<u8> {
    if screen.len() <= MAX_SCREEN_BYTES {
        return screen;
    }
    let from = screen.len() - MAX_SCREEN_BYTES;
    let start = screen[from..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(from, |i| from + i + 1);
    screen[start..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(format!("/tmp/nct-restore-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn item(id: &str, session: &str, ended: Option<Instant>) -> Item {
        Item {
            terminal: Terminal {
                id: id.into(),
                session: session.into(),
                command: vec!["sh".into()],
                cwd: "/".into(),
                start_cwd: "/".into(),
                pid: 1,
                cols: 80,
                rows: 24,
                labels: Default::default(),
                started: 0,
                exit: None,
                title: String::new(),
                foreground: None,
                status: None,
            },
            session: Session {
                id: session.into(),
                name: format!("name-{session}"),
            },
            ended,
        }
    }

    fn ids(p: &Previous) -> Vec<&str> {
        p.terminals.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn the_next_core_gets_the_list_once() {
        let dir = scratch("once");
        let mut first = Saver::open(&dir);
        assert!(first.take().is_none());
        first.changed();
        first.save(
            vec![item("t2", "s1", None), item("t1", "s1", None)],
            Instant::now(),
        );
        drop(first);

        let mut second = Saver::open(&dir);
        let previous = second.take().unwrap();
        assert_eq!(ids(&previous), ["t1", "t2"]);
        assert_eq!(previous.sessions.len(), 1);
        assert!(second.take().is_none());
        assert!(Saver::open(&dir).take().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_core_that_wrote_nothing_leaves_the_previous_list() {
        let dir = scratch("nothing");
        let mut first = Saver::open(&dir);
        first.changed();
        first.save(vec![item("t1", "s1", None)], Instant::now());
        drop(first);
        drop(Saver::open(&dir));
        assert!(Saver::open(&dir).take().is_some());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_program_that_ended_stays_for_the_grace_and_then_goes() {
        let dir = scratch("grace");
        let now = Instant::now();
        let mut saver = Saver::open(&dir);
        saver.departed(item("t3", "s2", Some(now)), now);
        let terminals = || vec![item("t1", "s1", None), item("t2", "s1", Some(now))];
        saver.save(terminals(), now);
        assert_eq!(saver.next_deadline(), Some(now + GRACE));
        assert_eq!(ids(&read(&dir.join(LIST)).unwrap()), ["t1", "t2", "t3"]);

        saver.save(terminals(), now + GRACE);
        assert_eq!(saver.next_deadline(), None);
        assert_eq!(ids(&read(&dir.join(LIST)).unwrap()), ["t1"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_is_due_after_a_change_and_when_the_grace_runs_out() {
        let dir = scratch("due");
        let now = Instant::now();
        let mut saver = Saver::open(&dir);
        assert!(!saver.due(now));
        saver.changed();
        assert!(saver.due(now));
        saver.save(vec![item("t1", "s1", Some(now))], now);
        assert!(!saver.due(now));
        assert!(saver.due(now + GRACE));
        assert!(!Saver::default().due(now + GRACE));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn screens_follow_their_list_and_only_ids_reach_the_disk() {
        let dir = scratch("screens");
        let mut first = Saver::open(&dir);
        first.changed();
        first.save(vec![item("t1", "s1", None)], Instant::now());
        write_screen(&first.screen_path("t1").unwrap(), b"hello".to_vec());
        drop(first);

        let second = Saver::open(&dir);
        assert_eq!(second.previous_screen("t1").as_deref(), Some(&b"hello"[..]));
        assert_eq!(second.previous_screen("t2"), None);
        assert_eq!(second.previous_screen("t1/../../x"), None);
        assert_eq!(second.previous_screen("t"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_long_screen_keeps_its_end_from_a_line_start() {
        let mut screen = vec![b'a'; MAX_SCREEN_BYTES];
        screen.extend_from_slice(b"\nlast line\nend");
        assert_eq!(crop(screen), b"last line\nend");
        assert_eq!(crop(b"short".to_vec()), b"short");
    }
}
