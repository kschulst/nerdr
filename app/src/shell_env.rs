//! The environment of the user's login shell. From the Dock, the app gets launchd's,
//! without what the shell config sets. It is read while the window opens, so the window
//! does not wait for the config.

use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::Duration;

use nerdr_client::launch;

type Vars = BTreeMap<String, String>;

/// A shell config that waits for something should not keep the app from starting
/// terminals.
const TIMEOUT: Duration = Duration::from_secs(3);
const MARK: &str = "\0nerdr-env\0";

static ENV: LazyLock<(Mutex<Option<Vars>>, Condvar)> = LazyLock::new(|| (Mutex::new(None), Condvar::new()));

/// Started from a terminal, the app already has the shell's environment.
pub fn read_in_background() {
    if std::env::var_os("TERM").is_some() {
        set(launch::own_env());
        return;
    }
    let spawned = std::thread::Builder::new().name("shell-env".into()).spawn(|| set(read().unwrap_or_else(launch::own_env)));
    if spawned.is_err() {
        set(launch::own_env());
    }
}

/// Waits for the shell if it is not done yet.
pub fn vars() -> Vars {
    let (lock, done) = &*ENV;
    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (guard, _) = done.wait_timeout_while(guard, TIMEOUT, |v| v.is_none()).unwrap_or_else(|e| e.into_inner());
    guard.clone().unwrap_or_else(launch::own_env)
}

pub fn var(name: &str) -> Option<String> {
    vars().remove(name).filter(|v| !v.is_empty())
}

/// For what is drawn: the app's own value until the shell is read, so a frame never waits.
pub fn var_now(name: &str) -> Option<String> {
    let read = ENV.0.lock().unwrap_or_else(|e| e.into_inner());
    let value = match read.as_ref() {
        Some(vars) => vars.get(name).cloned(),
        None => std::env::var(name).ok(),
    };
    value.filter(|v| !v.is_empty())
}

fn set(vars: Vars) {
    let (lock, done) = &*ENV;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(vars);
    done.notify_all();
}

/// Interactive as well as login, since that is where most configs export what they set.
fn read() -> Option<Vars> {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty())?;
    run(Command::new(shell).args(["-l", "-i", "-c", &script()]))
}

fn script() -> String {
    format!("printf '{}'; env -0", MARK.replace('\0', "\\0"))
}

fn run(command: &mut Command) -> Option<Vars> {
    let out = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// What the config prints comes before the mark.
fn parse(out: &str) -> Option<Vars> {
    let (_, vars) = out.split_once(MARK)?;
    let vars: Vars = vars
        .split('\0')
        .filter_map(|kv| kv.split_once('='))
        .filter(|(k, _)| !k.is_empty())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    vars.contains_key("PATH").then_some(vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_config_prints_is_left_out() {
        let out = format!("Velkommen!\n{MARK}PATH=/usr/bin:/opt/bin\0NERDR_DIFF=jetdiff\0LINES=a\nb\0");
        let vars = parse(&out).unwrap();
        assert_eq!(vars.get("PATH").map(String::as_str), Some("/usr/bin:/opt/bin"));
        assert_eq!(vars.get("LINES").map(String::as_str), Some("a\nb"));
        assert!(!vars.keys().any(|k| k.contains("Velkommen")));
    }

    #[test]
    fn without_the_mark_or_a_path_nothing_is_read() {
        assert!(parse("PATH=/usr/bin\0").is_none());
        assert!(parse(&format!("{MARK}HOME=/h\0")).is_none());
    }

    #[test]
    fn a_shell_gives_its_environment() {
        let vars = run(Command::new("/bin/sh").args(["-c", &script()]).env("NERDR_TEST", "a b\nc")).unwrap();
        assert_eq!(vars.get("NERDR_TEST").map(String::as_str), Some("a b\nc"));
    }
}
