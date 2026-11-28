use super::Event;
use nerdr_core_protocol::terminal::Process;
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

/// A shell that never says where it is, and a program started from it, are only seen by asking
/// the OS. The first look waits a second too, so a program that reports its own directory is
/// not contradicted by the start directory. A second is quick enough for a title bar and cheap enough to run per terminal.
pub(super) const POLL_EVERY: Duration = Duration::from_secs(1);

/// What the OS says about a terminal, apart from what the program writes to it.
pub(super) struct Watcher {
    next: Instant,
    foreground: Option<Process>,
    cwd: Option<String>,
}

impl Watcher {
    pub fn new(now: Instant) -> Watcher {
        Watcher {
            next: now + POLL_EVERY,
            foreground: None,
            cwd: None,
        }
    }

    pub fn until_due(&self, now: Instant) -> Duration {
        self.next.saturating_duration_since(now)
    }

    /// `osc7` is whether the program has reported a directory itself, which then wins.
    pub fn poll(&mut self, now: Instant, master: RawFd, osc7: bool) -> Vec<Event> {
        if now < self.next {
            return Vec::new();
        }
        self.next = now + POLL_EVERY;
        let mut events = Vec::new();
        if let Some(process) = foreground(master) {
            let cwd = (!osc7).then(|| cwd_of(process.pid)).flatten();
            self.update(Some(process), cwd, &mut events);
        }
        events
    }

    fn update(&mut self, process: Option<Process>, cwd: Option<String>, events: &mut Vec<Event>) {
        if process.is_some() && process != self.foreground {
            self.foreground = process.clone();
            events.extend(process.map(Event::Foreground));
        }
        if cwd.is_some() && cwd != self.cwd {
            self.cwd = cwd.clone();
            events.extend(cwd.map(Event::Cwd));
        }
    }
}

fn foreground(master: RawFd) -> Option<Process> {
    let group = unsafe { libc::tcgetpgrp(master) };
    if group <= 0 {
        return None;
    }
    Some(Process {
        pid: group as u32,
        name: name_of(group)?,
    })
}

#[cfg(target_os = "macos")]
fn name_of(pid: i32) -> Option<String> {
    let mut buf = [0u8; 256];
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

#[cfg(target_os = "macos")]
fn cwd_of(pid: u32) -> Option<String> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as libc::c_int;
    let n = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    let path: &[u8] = unsafe {
        std::slice::from_raw_parts(
            info.pvi_cdir.vip_path.as_ptr().cast::<u8>(),
            std::mem::size_of_val(&info.pvi_cdir.vip_path),
        )
    };
    let end = path.iter().position(|&b| b == 0)?;
    (end > 0).then(|| String::from_utf8_lossy(&path[..end]).into_owned())
}

#[cfg(target_os = "linux")]
fn name_of(pid: i32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_string())
}

#[cfg(target_os = "linux")]
fn cwd_of(pid: u32) -> Option<String> {
    let path = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// OSC 7 sends `file://host/path`, with the path percent-encoded; OSC 9 and 1337 send a bare path.
/// Anything else is not a directory we can use.
pub(super) fn path_from_pwd(raw: &str) -> Option<String> {
    let path = match raw.strip_prefix("file://") {
        Some(rest) => &rest[rest.find('/')?..],
        None => raw,
    };
    if !path.starts_with('/') {
        return None;
    }
    Some(percent_decode(path))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        let decoded = match bytes[i..] {
            [b'%', hi, lo, ..] => hex(hi).zip(hex(lo)).map(|(h, l)| (h * 16 + l) as u8),
            _ => None,
        };
        match decoded {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32) -> Process {
        Process {
            pid,
            name: "sh".into(),
        }
    }

    fn kinds(events: &[Event]) -> Vec<String> {
        events
            .iter()
            .map(|e| match e {
                Event::Foreground(p) => format!("foreground {}", p.pid),
                Event::Cwd(c) => format!("cwd {c}"),
                _ => "other".into(),
            })
            .collect()
    }

    #[test]
    fn a_change_gives_an_event_and_the_same_value_again_gives_none() {
        let mut w = Watcher::new(Instant::now());
        let mut events = Vec::new();
        w.update(Some(process(1)), Some("/a".into()), &mut events);
        assert_eq!(kinds(&events), ["foreground 1", "cwd /a"]);
        events.clear();
        w.update(Some(process(1)), Some("/a".into()), &mut events);
        assert!(events.is_empty());
        w.update(Some(process(2)), Some("/a".into()), &mut events);
        assert_eq!(kinds(&events), ["foreground 2"]);
    }

    #[test]
    fn a_failed_lookup_keeps_what_was_known() {
        let mut w = Watcher::new(Instant::now());
        let mut events = Vec::new();
        w.update(Some(process(1)), Some("/a".into()), &mut events);
        events.clear();
        w.update(None, None, &mut events);
        assert!(events.is_empty());
    }

    #[test]
    fn a_poll_before_the_interval_is_over_does_nothing() {
        let start = Instant::now();
        let mut w = Watcher::new(start);
        w.next = start + POLL_EVERY;
        assert!(w.poll(start, -1, false).is_empty());
        assert_eq!(w.until_due(start), POLL_EVERY);
    }

    #[test]
    fn osc_7_is_a_uri_and_osc_9_a_path() {
        assert_eq!(path_from_pwd("file://host/tmp/a"), Some("/tmp/a".into()));
        assert_eq!(path_from_pwd("file:///tmp/a"), Some("/tmp/a".into()));
        assert_eq!(
            path_from_pwd("file://h/tmp/a%20b%C3%A6"),
            Some("/tmp/a bæ".into())
        );
        assert_eq!(path_from_pwd("/tmp/a"), Some("/tmp/a".into()));
        assert_eq!(path_from_pwd("kitty-shell-cwd://h/x"), None);
        assert_eq!(path_from_pwd(""), None);
        assert_eq!(path_from_pwd("file://host"), None);
        assert_eq!(path_from_pwd("/100%"), Some("/100%".into()));
    }
}
