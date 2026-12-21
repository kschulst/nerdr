//! Claude Code's registry and the git repos, which the cards are built from. On a busy
//! machine with a security scanner, opening a file can take seconds, so the main thread
//! answers from what has been read and notes what it asked for, and the files are read in
//! the background.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Context, Window};
use nerdr_client::agent::Registered;
use nerdr_client::repo::Repo;

use super::TerminalView;

/// Events come in bursts while a Claude works, and are read together.
const GATHER: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Disk {
    registry: HashMap<u32, Option<Registered>>,
    repos: HashMap<PathBuf, Option<Repo>>,
    wanted: RefCell<(HashSet<u32>, HashSet<PathBuf>)>,
    reading: bool,
}

impl Disk {
    /// What was read last, and the file is read again, since a Claude can start, end or
    /// change conversation at any time.
    pub fn registered(&self, pid: u32) -> Option<Registered> {
        self.wanted.borrow_mut().0.insert(pid);
        self.registry.get(&pid).cloned().flatten()
    }

    pub fn repo(&self, folder: &Path) -> Option<Repo> {
        self.wanted.borrow_mut().1.insert(folder.to_path_buf());
        self.repos.get(folder).cloned().flatten()
    }

    /// Whether the registry has been read for `pid`. Until then no Claude there is not
    /// the same as a Claude with no conversation.
    pub fn knows(&self, pid: u32) -> bool {
        self.registry.contains_key(&pid)
    }
}

impl TerminalView {
    /// One read at a time. What is asked for meanwhile is read in the next.
    pub(super) fn read_disk(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.disk.reading {
            return;
        }
        let (pids, folders) = std::mem::take(&mut *self.disk.wanted.borrow_mut());
        if pids.is_empty() && folders.is_empty() {
            return;
        }
        self.disk.reading = true;
        let claude_code = self.claude_code.clone();
        let executor = cx.background_executor().clone();
        let read = cx.background_executor().spawn(async move {
            executor.timer(GATHER).await;
            let registry: Vec<_> = pids.into_iter().map(|pid| (pid, claude_code.registered(pid))).collect();
            let repos: Vec<_> = folders.into_iter().map(|f| {
                let repo = Repo::read(&f);
                (f, repo)
            }).collect();
            (registry, repos)
        });
        self._disk_reader = Some(cx.spawn_in(window, async move |this, cx| {
            let (registry, repos) = read.await;
            let _ = this.update_in(cx, |view, window, cx| view.disk_read(registry, repos, window, cx));
        }));
    }

    fn disk_read(
        &mut self,
        registry: Vec<(u32, Option<Registered>)>,
        repos: Vec<(PathBuf, Option<Repo>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.disk.reading = false;
        let mut changed = false;
        for (pid, found) in registry {
            changed |= self.disk.registry.insert(pid, found.clone()) != Some(found);
        }
        for (folder, repo) in repos {
            changed |= self.disk.repos.insert(folder, repo.clone()) != Some(repo);
        }
        if changed {
            let disk = &self.disk;
            self.roster.look_up_all(&|pid| disk.registered(pid));
            self.rebuild_cards(window, cx);
            cx.notify();
        }
        // Asked for while this read was going, and nothing new comes otherwise.
        let wanted = self.disk.wanted.borrow();
        let more = changed || !wanted.0.is_empty() || !wanted.1.is_empty();
        drop(wanted);
        if more {
            self.read_disk(window, cx);
        }
    }
}
