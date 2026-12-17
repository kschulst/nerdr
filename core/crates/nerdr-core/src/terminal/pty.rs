use nerdr_core_protocol::terminal::Exit;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Spec<'a> {
    pub argv: &'a [String],
    pub cwd: &'a Path,
    pub cols: u16,
    pub rows: u16,
    /// Replaces the core's environment when set. `env` goes on top either way.
    pub base_env: Option<&'a [(String, String)]>,
    pub env: &'a [(String, String)],
    pub cell_px: (u32, u32),
}

pub struct Spawned {
    pub master: OwnedFd,
    pub pid: i32,
}

fn winsize(cols: u16, rows: u16, (cell_w, cell_h): (u32, u32)) -> libc::winsize {
    let pixels = |cells: u16, cell: u32| (cells as u32 * cell).min(u16::MAX as u32) as u16;
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: pixels(cols, cell_w),
        ws_ypixel: pixels(rows, cell_h),
    }
}

/// The OS sends SIGWINCH to the foreground group when the size changes.
pub fn set_size(master: &OwnedFd, cols: u16, rows: u16, cell_px: (u32, u32)) {
    let size = winsize(cols, rows, cell_px);
    unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) };
}

fn cloexec(fd: &OwnedFd) {
    unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
}

pub fn spawn(spec: &Spec) -> io::Result<Spawned> {
    let (mut master, mut slave) = (0, 0);
    let mut size = winsize(spec.cols, spec.rows, spec.cell_px);
    let r = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // Without this every later child inherits the master, and no terminal sees EOF
    // while another one lives.
    cloexec(&master);
    cloexec(&slave);

    let mut command = Command::new(&spec.argv[0]);
    command.args(&spec.argv[1..]).current_dir(spec.cwd);
    if let Some(base) = spec.base_env {
        command.env_clear().envs(base.iter().map(|(k, v)| (k, v)));
    }
    command
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    unsafe {
        command.pre_exec(|| {
            // std leaves the mask as it is, and the core blocks the signals it waits for.
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    drop(command);
    let pid = child.id() as i32;

    unsafe {
        let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Ok(Spawned { master, pid })
}

/// The leader's process group. Created from the pid of a child we spawned, and
/// the leader stays unreaped until `reap`, so the pid and with it the group id
/// cannot be given to anything else while signals are still sent.
pub struct Group(i32);

impl Group {
    pub fn new(leader: i32) -> Group {
        Group(leader)
    }

    pub fn signal(&self, signal: i32) {
        unsafe { libc::kill(-self.0, signal) };
    }

    /// A zombie leader alone gives EPERM on macOS, so 0 means a member runs.
    #[cfg(not(target_os = "linux"))]
    pub fn has_live_members(&self) -> bool {
        unsafe { libc::kill(-self.0, 0) == 0 }
    }

    /// Linux counts a zombie leader as a member for `kill`, so `/proc` says which run.
    #[cfg(target_os = "linux")]
    pub fn has_live_members(&self) -> bool {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return unsafe { libc::kill(-self.0, 0) == 0 };
        };
        dir.flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
            })
            .any(|e| {
                std::fs::read_to_string(e.path().join("stat"))
                    .is_ok_and(|stat| runs_in(&stat, self.0))
            })
    }

    pub fn reap(self) {
        let mut status = 0;
        loop {
            let r = unsafe { libc::waitpid(self.0, &mut status, 0) };
            if r >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
        }
    }
}

/// The comm field in `/proc/<pid>/stat` can hold spaces and parentheses, so the fields
/// after it are found from the last `)`.
#[cfg(any(target_os = "linux", test))]
fn runs_in(stat: &str, group: i32) -> bool {
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return false;
    };
    let mut fields = rest.split_whitespace();
    let state = fields.next();
    let pgrp = fields.nth(1).and_then(|p| p.parse::<i32>().ok());
    !matches!(state, Some("Z" | "X") | None) && pgrp == Some(group)
}

/// Waits for `pid` on its own thread without reaping it.
pub fn watch_exit(pid: i32, on_exit: impl FnOnce(Exit) + Send + 'static) {
    std::thread::Builder::new()
        .name(format!("watch-{pid}"))
        .spawn(move || on_exit(wait_without_reaping(pid)))
        .expect("spawn watcher thread");
}

fn wait_without_reaping(pid: i32) -> Exit {
    loop {
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if r == 0 {
            if is_exit(info.si_code) {
                return exit_from_siginfo(info.si_code, status_of(&info));
            }
            consume_stop_event(pid);
            continue;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Exit {
                code: None,
                signal: None,
            };
        }
    }
}

fn is_exit(code: i32) -> bool {
    matches!(code, libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED)
}

/// With WNOWAIT the stop stays pending, so without consuming it the next
/// waitid returns at once and the watcher spins.
fn consume_stop_event(pid: i32) {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WSTOPPED | libc::WCONTINUED | libc::WNOHANG,
        );
    }
}

#[cfg(target_os = "macos")]
fn status_of(info: &libc::siginfo_t) -> i32 {
    info.si_status
}

#[cfg(not(target_os = "macos"))]
fn status_of(info: &libc::siginfo_t) -> i32 {
    unsafe { info.si_status() }
}

pub fn exit_from_siginfo(code: i32, status: i32) -> Exit {
    if code == libc::CLD_EXITED {
        Exit {
            code: Some(status),
            signal: None,
        }
    } else {
        Exit {
            code: None,
            signal: Some(status),
        }
    }
}

#[cfg(test)]
#[allow(clippy::zombie_processes)] // the tests reap their children with waitpid
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_zombie_or_another_group_in_proc_stat_does_not_run_in_the_group() {
        assert!(runs_in("41 (sleep) S 40 40 40 34816 40 4194560", 40));
        assert!(!runs_in("40 (sh) Z 1 40 40 0 -1 4227148", 40));
        assert!(!runs_in("42 (sleep) S 40 42 40 34816 40 4194560", 40));
        assert!(runs_in("43 (a b) (c)) R 40 40 40 34816 40 4194560", 40));
    }

    #[test]
    fn exit_codes_and_signals_come_from_the_siginfo() {
        let e = exit_from_siginfo(libc::CLD_EXITED, 3);
        assert_eq!((e.code, e.signal), (Some(3), None));
        for code in [libc::CLD_KILLED, libc::CLD_DUMPED] {
            let e = exit_from_siginfo(code, 1);
            assert_eq!((e.code, e.signal), (None, Some(1)));
        }
    }

    #[test]
    fn the_master_is_not_inherited_by_later_children() {
        let argv = ["true".to_string()];
        let spawned = spawn(&Spec {
            argv: &argv,
            cwd: Path::new("/"),
            cols: 80,
            rows: 24,
            base_env: None,
            env: &[],
            cell_px: (0, 0),
        })
        .unwrap();
        let flags = unsafe { libc::fcntl(spawned.master.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(flags & libc::FD_CLOEXEC, 0);
        let (tx, rx) = mpsc::channel();
        watch_exit(spawned.pid, move |e| tx.send(e).unwrap());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Group::new(spawned.pid).reap();
    }

    #[test]
    fn watching_does_not_reap() {
        let child = Command::new("sh").args(["-c", "exit 5"]).spawn().unwrap();
        let pid = child.id() as i32;
        let exit = wait_without_reaping(pid);
        assert_eq!(exit.code, Some(5));
        let mut status = 0;
        let r = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        assert_eq!(r, pid, "waitid with WNOWAIT must leave the child waitable");
    }

    #[test]
    fn a_signal_gives_the_signal() {
        let child = Command::new("sh")
            .args(["-c", "kill -TERM $$"])
            .spawn()
            .unwrap();
        let exit = wait_without_reaping(child.id() as i32);
        assert_eq!((exit.code, exit.signal), (None, Some(libc::SIGTERM)));
        Group::new(child.id() as i32).reap();
    }

    #[test]
    fn a_stopped_child_is_not_reported_as_exited() {
        let child = Command::new("sh")
            .args(["-c", "kill -STOP $$"])
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        // A stopped child keeps cargo's stdout pipe open, so a failing assert
        // would hang the whole test run.
        struct KillOnDrop(i32);
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                if self.0 != 0 {
                    unsafe { libc::kill(self.0, libc::SIGKILL) };
                }
            }
        }
        let mut guard = KillOnDrop(pid);
        let (tx, rx) = mpsc::channel();
        watch_exit(pid, move |e| tx.send(e).unwrap());
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        unsafe { libc::kill(pid, libc::SIGCONT) };
        let exit = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(exit.code, Some(0));
        Group::new(pid).reap();
        guard.0 = 0;
    }

    #[test]
    fn watching_blocks_until_the_child_exits() {
        let child = Command::new("sh")
            .args(["-c", "sleep 0.3"])
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        wait_without_reaping(child.id() as i32);
        assert!(started.elapsed() >= Duration::from_millis(250));
        Group::new(child.id() as i32).reap();
    }
}
