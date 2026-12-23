//! A picture of the window, drawn with Metal without showing it on the screen, so a change
//! to the look can be seen without opening the app. Run it with
//! `cargo build -p nerdr-core && cargo test -p nerdr-app --test screenshot -- --ignored`.
//!
//! It has its own `main`, since gpui makes the Mac platform only on the main thread, and
//! libtest runs each test on a thread of its own.

fn main() {
    // As `#[ignore]` would, since CI has no GPU.
    if std::env::args().any(|a| a == "--ignored") {
        #[cfg(target_os = "macos")]
        mac::screenshot();
    } else {
        println!("screenshot: ignored, run it with --ignored");
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use gpui::{Focusable, VisualTestAppContext, px, size};
    use nerdr_app::for_tests::{Assets, Saved, Target, connect};
    use nerdr_client::link;

    /// Its own core, which goes with the test, so it never sees the user's terminals.
    struct Core {
        binary: PathBuf,
        folder: PathBuf,
        socket: PathBuf,
        server: Child,
    }

    impl Core {
        fn start(name: &str) -> Core {
            let binary = std::env::var_os("NERDR_CORE")
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/nerdr-core"));
            assert!(binary.exists(), "no core at {}, build it with `cargo build -p nerdr-core`", binary.display());
            // A socket path longer than 104 bytes does not work on macOS, and TMPDIR is long.
            let folder = PathBuf::from(format!("/tmp/nerdr-shot-{}{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("state")).unwrap();
            // The core will not listen in a folder others can read.
            std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
            let socket = folder.join("k.sock");
            let server = Command::new(&binary)
                .arg("server")
                .env_remove("NERDR_CORE_TERMINAL")
                .env("NERDR_CORE_SESSION", format!("nerdr-app-shot-{}{name}", std::process::id()))
                .env("NERDR_CORE_SOCKET", &socket)
                .env("XDG_STATE_HOME", folder.join("state"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(std::fs::File::create(folder.join("errors")).unwrap())
                .spawn()
                .unwrap();
            let core = Core { binary, folder, socket, server };
            let since = Instant::now();
            while !core.socket.exists() {
                let errors = std::fs::read_to_string(core.folder.join("errors")).unwrap_or_default();
                assert!(since.elapsed() < Duration::from_secs(5), "the core did not start: {errors}");
                std::thread::sleep(Duration::from_millis(20));
            }
            core
        }

        /// A repo with a change that is not committed, for the diff.
        fn make_repo(&self) -> PathBuf {
            let repo = self.folder.join("repo");
            std::fs::create_dir_all(&repo).unwrap();
            let git = |args: &[&str]| {
                let ok = Command::new("git")
                    .args(["-c", "user.name=nerdr", "-c", "user.email=nerdr@example.invalid", "-c", "commit.gpgsign=false"])
                    .args(args)
                    .current_dir(&repo)
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .stdout(Stdio::null())
                    .status()
                    .unwrap()
                    .success();
                assert!(ok, "git {args:?}");
            };
            git(&["init", "-q", "-b", "main"]);
            std::fs::write(repo.join("hilsen.rs"), "fn main() {\n    println!(\"hei\");\n}\n").unwrap();
            git(&["add", "."]);
            git(&["commit", "-q", "-m", "Hilsen"]);
            std::fs::write(repo.join("hilsen.rs"), "fn main() {\n    println!(\"hei fra gpui 0.3\");\n}\n").unwrap();
            repo
        }

        /// As `nerdr diff` does. Cmd+D shows a diff only for a Claude.
        fn ask_diff(&self, id: &str, repo: &Path) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
            let ok = Command::new(&self.binary)
                .args(["label", id])
                .arg(format!("nerdr.diff={}", repo.display()))
                .arg(format!("nerdr.diff.bedt={now}"))
                .env("NERDR_CORE_SOCKET", &self.socket)
                .stdout(Stdio::null())
                .status()
                .unwrap()
                .success();
            assert!(ok, "label {id}");
        }

        /// A Claude that only says what Claude Code would with OSC 7501, so the list has a card
        /// in each state without Claude.
        fn start_claude(&self, folder: &Path, session: &str, title: &str, state: &str, message: &str) -> String {
            let report = r#"printf '\033]7501;state=%s:app=claude-code:title=%s:msg=%s\007' "$1" "$(printf %s "$2" | base64)" "$(printf %s "$3" | base64)"; exec sleep 600"#;
            let out = Command::new(&self.binary)
                .args(["start", "--json", "--session-name", session, "--", "/bin/sh", "-c", report, "sh", state, title, message])
                .current_dir(folder)
                .env("NERDR_CORE_SOCKET", &self.socket)
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            reply["id"].as_str().expect("an id from start").to_string()
        }

        /// As the app does when you have been in it.
        fn mark_seen(&self, id: &str) {
            let later = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() + 60_000;
            let ok = Command::new(&self.binary)
                .args(["label", id])
                .arg(format!("nerdr.sett={later}"))
                .env("NERDR_CORE_SOCKET", &self.socket)
                .stdout(Stdio::null())
                .status()
                .unwrap()
                .success();
            assert!(ok, "label {id}");
        }

        /// A terminal whose screen stays the same, so the picture does too.
        fn start_terminal(&self, folder: &Path) -> String {
            let out = Command::new(&self.binary)
                .args(["start", "--json", "--session-name", "skjermbilde", "--", "/bin/sh", "-c"])
                .arg("printf 'Skjermbilde av nerdr-app\\n\\nTegnet av gpui 0.3 uten vindu.\\n'; exec sleep 600")
                .current_dir(folder)
                .env("NERDR_CORE_SOCKET", &self.socket)
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            reply["id"].as_str().expect("an id from start").to_string()
        }
    }

    impl Drop for Core {
        fn drop(&mut self) {
            let _ = self.server.kill();
            let _ = self.server.wait();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    pub fn screenshot() {
        let core = Core::start("");
        let repo = core.make_repo();
        let id = core.start_terminal(&repo);
        let link = connect(&link::Core::at(&core.socket).with_binary(&core.binary)).unwrap();

        let platform = std::rc::Rc::new(gpui_platform_macos::MacPlatform::new(false));
        let mut cx = VisualTestAppContext::with_asset_source(platform, Arc::new(Assets));
        let saved = Saved::defaults();
        cx.update(|cx| nerdr_app::prepare(&saved, cx));
        let mut link = Some(link);
        let window = cx
            .open_offscreen_window(size(px(1310.0), px(720.0)), |window, cx| {
                nerdr_app::build_view(link.take().unwrap(), Target::Existing(id.clone().into()), &saved, window, cx)
            })
            .unwrap();

        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/skjermbilder");
        std::fs::create_dir_all(&folder).unwrap();
        let save = |cx: &mut VisualTestAppContext, name: &str| {
            // The core and git answer on their own threads, which the test dispatcher does not wait for.
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(25));
                cx.run_until_parked();
            }
            let file = folder.join(name);
            cx.capture_screenshot(window.into()).unwrap().save(&file).unwrap();
            println!("{}", file.display());
        };
        // The window opens without focus, and `open_window` gives it to the view.
        window.update(&mut cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx)).unwrap();
        save(&mut cx, "vindu.png");
        // As `Workspaces` tells the view, without a core for each space.
        window
            .update(&mut cx, |view, _, cx| {
                view.workspaces.labels = vec!["jobb".into(), "fagdag".into()];
                cx.notify();
            })
            .unwrap();
        save(&mut cx, "spaces.png");
        window
            .update(&mut cx, |view, _, cx| {
                view.workspaces.menu = true;
                cx.notify();
            })
            .unwrap();
        save(&mut cx, "spaces-meny.png");
        window
            .update(&mut cx, |view, _, cx| {
                view.workspaces.labels = vec!["main".into()];
                view.workspaces.naming = Some(nerdr_app::for_tests::Naming { text: String::new(), space: None });
                cx.notify();
            })
            .unwrap();
        save(&mut cx, "spaces-ny.png");
        window
            .update(&mut cx, |view, _, cx| {
                view.workspaces.menu = false;
                view.workspaces.naming = None;
                view.workspaces.labels.clear();
                cx.notify();
            })
            .unwrap();
        core.ask_diff(&id, &repo);
        save(&mut cx, "diff.png");

        window.update(&mut cx, |view, _, cx| view.toggle_settings(cx)).unwrap();
        // Nothing is chosen at first, and the first key down chooses the first row. Claude Code
        // has the home folder and «Legg til», since the test sets no folders.
        for (name, down) in [("generelt", 0), ("utseende", 5), ("agentliste", 4), ("claude-code", 3)] {
            for _ in 0..down {
                let key = gpui::Keystroke::parse("down").unwrap();
                window
                    .update(&mut cx, |view, window, cx| {
                        view.settings_key(&key, window, cx);
                        cx.notify();
                    })
                    .unwrap();
            }
            save(&mut cx, &format!("innstillinger-{name}.png"));
        }

        // After the window has started, so its own check does not see the mock, and set here
        // since the notes would otherwise come from GitHub.
        unsafe { std::env::set_var("NERDR_MOCK_OPPDATERING", "app") };
        window.update(&mut cx, |view, _, cx| view.toggle_settings(cx)).unwrap();
        window.update(&mut cx, |view, _, cx| view.toggle_settings(cx)).unwrap();
        let press = |cx: &mut VisualTestAppContext, keys: &[&'static str]| {
            for key in keys {
                let key = gpui::Keystroke::parse(key).unwrap();
                window
                    .update(cx, |view, window, cx| {
                        view.settings_key(&key, window, cx);
                        cx.notify();
                    })
                    .unwrap();
            }
        };
        press(&mut cx, &["down", "down", "down", "down"]);
        save(&mut cx, "innstillinger-versjon.png");
        press(&mut cx, &["enter"]);
        save(&mut cx, "hva-er-nytt-henter.png");
        cx.executor().advance_clock(Duration::from_secs(1));
        save(&mut cx, "hva-er-nytt.png");

        window
            .update(&mut cx, |view, _, cx| {
                view.toggle_help();
                cx.notify();
            })
            .unwrap();
        for (name, down) in [("tilstander", 0), ("sesjoner", 1), ("agentliste", 1), ("terminal", 1), ("vindu", 1), ("diff", 1), ("for-claude", 1)] {
            for _ in 0..down {
                let key = gpui::Keystroke::parse("down").unwrap();
                window
                    .update(&mut cx, |view, _, cx| {
                        view.help_key(&key);
                        cx.notify();
                    })
                    .unwrap();
            }
            save(&mut cx, &format!("hjelp-{name}.png"));
        }

        // A core with no terminals, so the window shows what it has when nothing is open.
        let empty = Core::start("-tom");
        let mut link = Some(connect(&link::Core::at(&empty.socket).with_binary(&empty.binary)).unwrap());
        let front = cx
            .open_offscreen_window(size(px(1310.0), px(720.0)), |window, cx| {
                nerdr_app::build_view(link.take().unwrap(), Target::New, &saved, window, cx)
            })
            .unwrap();
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(25));
            cx.run_until_parked();
        }
        let file = folder.join("forside.png");
        cx.capture_screenshot(front.into()).unwrap().save(&file).unwrap();
        println!("{}", file.display());

        // The agent list with a card in each state, and one that waits while its shells run.
        let cards = Core::start("-liste");
        let repo = cards.make_repo();
        let current = cards.start_claude(&repo, "skisse", "Skisse av agentlista", "working", "Leser agents.rs");
        cards.start_claude(&repo, "spør", "Trekk ut useDocumentUpload", "blocked", "Vil du fortsette?");
        cards.start_claude(&repo, "ferdig", "Fiks feilende test i RRH-løypa", "done", "");
        cards.start_claude(&repo, "server", "Dev-server for kundefronten", "working", "1 shell still running");
        let read = cards.start_claude(&repo, "lest", "Oppdater tekstene på forsiden", "done", "");
        cards.mark_seen(&read);
        cards.start_claude(&repo, "jobber", "Kommentar-API i FileDiffView", "working", "Kjører cargo test");
        std::thread::sleep(Duration::from_millis(500));
        let mut link = Some(connect(&link::Core::at(&cards.socket).with_binary(&cards.binary)).unwrap());
        let work = Saved::with("groups=inbox\n");
        let list = cx
            .open_offscreen_window(size(px(1310.0), px(720.0)), |window, cx| {
                nerdr_app::build_view(link.take().unwrap(), Target::Existing(current.clone().into()), &work, window, cx)
            })
            .unwrap();
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(25));
            cx.run_until_parked();
        }
        let file = folder.join("agentliste.png");
        cx.capture_screenshot(list.into()).unwrap().save(&file).unwrap();
        println!("{}", file.display());

        list.update(&mut cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx)).unwrap();
        list.update(&mut cx, |view, _, cx| view.toggle_settings(cx)).unwrap();
        // To Inndeling, as for innstillinger-agentliste.png.
        for _ in 0..9 {
            let key = gpui::Keystroke::parse("down").unwrap();
            list.update(&mut cx, |view, window, cx| view.settings_key(&key, window, cx)).unwrap();
        }
        cx.run_until_parked();
        let file = folder.join("innstillinger-innboks.png");
        cx.capture_screenshot(list.into()).unwrap().save(&file).unwrap();
        println!("{}", file.display());

        let mut link = Some(connect(&link::Core::at(&cards.socket).with_binary(&cards.binary)).unwrap());
        let below = Saved::with("groups=inbox\ninbox=bottom\n");
        let list = cx
            .open_offscreen_window(size(px(1310.0), px(720.0)), |window, cx| {
                nerdr_app::build_view(link.take().unwrap(), Target::Existing(current.clone().into()), &below, window, cx)
            })
            .unwrap();
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(25));
            cx.run_until_parked();
        }
        let file = folder.join("agentliste-innboks-nederst.png");
        cx.capture_screenshot(list.into()).unwrap().save(&file).unwrap();
        println!("{}", file.display());
    }
}
