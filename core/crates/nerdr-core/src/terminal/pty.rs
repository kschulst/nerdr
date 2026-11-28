use nerdr_core_protocol::terminal::Exit;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub struct Spec<'a> {
    pub argv: &'a [String],
    pub cwd: &'a Path,
    pub cols: u16,
    pub rows: u16,
    pub env: &'a [(String, String)],
}

pub struct Spawned {
    pub master: OwnedFd,
    pub pid: i32,
}

fn cloexec(fd: &OwnedFd) {
    unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
}

pub fn spawn(spec: &Spec) -> io::Result<Spawned> {
    let (mut master, mut slave) = (0, 0);
    let mut size = libc::winsize {
        ws_row: spec.rows,
        ws_col: spec.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let r = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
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
    command
        .args(&spec.argv[1..])
        .current_dir(spec.cwd)
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    unsafe {
        command.pre_exec(|| {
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

pub struct Reaper {
    pid: i32,
    reaped: Arc<Mutex<bool>>,
}

impl Reaper {
    /// Waits for `pid` on its own thread without reaping, so the exit status
    /// stays unclaimed until the flag is set under the same lock `signal_group` takes.
    pub fn start(pid: i32, on_exit: impl FnOnce(Exit) + Send + 'static) -> Reaper {
        let reaped = Arc::new(Mutex::new(false));
        let flag = reaped.clone();
        std::thread::Builder::new()
            .name(format!("reap-{pid}"))
            .spawn(move || {
                wait_without_reaping(pid);
                let mut guard = flag.lock().unwrap();
                let status = reap(pid);
                *guard = true;
                drop(guard);
                on_exit(exit_from_status(status));
            })
            .expect("spawn reaper thread");
        Reaper { pid, reaped }
    }

    /// Does nothing once the child is reaped, because the pid may be reused then.
    pub fn signal_group(&self, signal: i32) {
        let reaped = self.reaped.lock().unwrap();
        if !*reaped {
            unsafe { libc::kill(-self.pid, signal) };
        }
    }
}

fn wait_without_reaping(pid: i32) {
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
            return;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

fn reap(pid: i32) -> i32 {
    let mut status = 0;
    loop {
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return status;
        }
    }
}

pub fn exit_from_status(status: i32) -> Exit {
    if libc::WIFSIGNALED(status) {
        Exit {
            code: None,
            signal: Some(libc::WTERMSIG(status)),
        }
    } else {
        Exit {
            code: Some(libc::WEXITSTATUS(status)),
            signal: None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::zombie_processes)] // the Reaper and raw waitpid reap these children
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    fn exit_of(mut command: Command) -> (Exit, bool) {
        let child = command.spawn().unwrap();
        let pid = child.id() as i32;
        let (tx, rx) = mpsc::channel();
        let reaper = Reaper::start(pid, move |exit| tx.send(exit).unwrap());
        let exit = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let reaped = *reaper.reaped.lock().unwrap();
        (exit, reaped)
    }

    #[test]
    fn the_master_is_not_inherited_by_later_children() {
        let argv = ["true".to_string()];
        let spawned = spawn(&Spec {
            argv: &argv,
            cwd: Path::new("/"),
            cols: 80,
            rows: 24,
            env: &[],
        })
        .unwrap();
        let flags = unsafe { libc::fcntl(spawned.master.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(flags & libc::FD_CLOEXEC, 0);
        let (tx, rx) = mpsc::channel();
        Reaper::start(spawned.pid, move |e| tx.send(e).unwrap());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_normal_exit_gives_the_code() {
        let mut c = Command::new("sh");
        c.args(["-c", "exit 3"]);
        let (exit, reaped) = exit_of(c);
        assert_eq!((exit.code, exit.signal), (Some(3), None));
        assert!(reaped);
    }

    #[test]
    fn a_signal_gives_the_signal() {
        let mut c = Command::new("sh");
        c.args(["-c", "kill -TERM $$"]);
        let (exit, _) = exit_of(c);
        assert_eq!((exit.code, exit.signal), (None, Some(libc::SIGTERM)));
    }

    #[test]
    fn waiting_does_not_reap() {
        let child = Command::new("sh").args(["-c", "exit 5"]).spawn().unwrap();
        let pid = child.id() as i32;
        wait_without_reaping(pid);
        let mut status = 0;
        let r = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        assert_eq!(r, pid, "waitid with WNOWAIT must leave the child waitable");
        assert_eq!(libc::WEXITSTATUS(status), 5);
    }

    #[test]
    fn waiting_blocks_until_the_child_exits() {
        let child = Command::new("sh")
            .args(["-c", "sleep 0.3"])
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        wait_without_reaping(child.id() as i32);
        assert!(started.elapsed() >= Duration::from_millis(250));
    }
}
