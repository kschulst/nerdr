//! The card at the foot of the list about a new release and a core to swap.
//! `NERDR_MOCK_OPPDATERING=1` pretends there is a release that changes the core,
//! `=app` one that does not, `=omstart` one the user has to restart for, `=ingen` that
//! the installed one is the newest, and installs and swaps nothing.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use gpui::{Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, div, prelude::*};
use nerdr_client::agent::Badge;
use crate::release::{self, Release};

use crate::scale::px;
use crate::terminal::TerminalView;
use crate::theme::hsla;

/// GitHub allows 60 calls an hour without a token, so this stays far under it.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// An update takes some seconds. One that has gone on this long, has likely stopped.
const HANGS: u64 = 60;

pub enum Update {
    Ask,
    Checking,
    Available { release: Release },
    /// Since when, for an installer that hangs shows no other sign.
    Installing(std::time::Instant),
    CoreNeeded { core: String, app: String },
    SwappingCore,
    Failed(String),
    /// What was done, when the app could not start itself again.
    Restart(String),
    Done(String),
    /// Shrunk to a line by «Senere», which opens it again.
    Later(Box<Update>),
}

#[derive(Clone, Copy, PartialEq)]
enum Mock {
    No,
    App,
    Core,
    Restart,
    Newest,
}

fn mock() -> Mock {
    match std::env::var("NERDR_MOCK_OPPDATERING").as_deref() {
        Ok("app") => Mock::App,
        Ok("omstart") => Mock::Restart,
        Ok("ingen") => Mock::Newest,
        Ok(_) => Mock::Core,
        Err(_) => Mock::No,
    }
}

/// Only the app that `installer.sh` put in place can be updated by it.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

/// Fork: the bundle made by `nerdr-fork app` runs the build under `target/` with exec, so
/// `bundle()` does not find it. It is kept out of `bundle()`, which also decides `installed()`.
fn relaunch_target() -> Option<PathBuf> {
    std::env::var_os("NERDR_APP_BUNDLE").map(PathBuf::from).filter(|p| p.is_dir()).or_else(bundle)
}

/// On Linux there is no bundle to recognise, so a build under `target/` is the one
/// that `installer.sh` did not put in place.
pub(crate) fn installed() -> bool {
    if cfg!(target_os = "macos") {
        return bundle().is_some();
    }
    std::env::current_exe().is_ok_and(|exe| !exe.ancestors().any(|p| p.file_name().is_some_and(|n| n == "target")))
}

pub fn start(view: &mut TerminalView, cx: &mut Context<TerminalView>) {
    let mock = mock();
    // Two apps on one core can each have their own core with them, and one that is older
    // than the core would swap back to its own.
    if mock == Mock::No
        && let Some(mismatch) = view.core.version_mismatch()
        && crate::release::newer(&mismatch.bundled, &mismatch.core)
    {
        view.update = Some(Update::CoreNeeded { core: mismatch.core.clone(), app: mismatch.bundled.clone() });
    }
    if mock == Mock::No && !installed() {
        return;
    }
    match view.updates {
        Some(true) => check(cx),
        None if view.update.is_none() => view.update = Some(Update::Ask),
        _ => {}
    }
}

fn check(cx: &mut Context<TerminalView>) {
    cx.spawn(async move |this, cx| loop {
        // Turned off in the settings while it waited.
        let on = this.update(cx, |view, _| {
            view.checking = view.updates == Some(true);
            view.checking
        });
        if !matches!(on, Ok(true)) {
            break;
        }
        let found = fetch(cx).await.ok();
        let alive = this.update(cx, |view, cx| {
            let Some(release) = found else { return };
            let new = release::newer(&release.version, env!("CARGO_PKG_VERSION"));
            let seen = [&view.skipped, &view.announced].iter().any(|v| v.as_deref() == Some(release.version.as_str()));
            if new && !seen && view.update.is_none() {
                view.announced = Some(release.version.clone());
                view.update = Some(Update::Available { release });
                cx.notify();
            }
        });
        if alive.is_err() {
            break;
        }
        cx.background_executor().timer(EVERY).await;
    })
    .detach();
}

async fn fetch(cx: &mut gpui::AsyncApp) -> std::io::Result<Release> {
    if mock() == Mock::No {
        return cx.background_executor().spawn(async { release::latest(env!("CARGO_PKG_VERSION")) }).await;
    }
    cx.background_executor().timer(Duration::from_secs(3)).await;
    if mock() == Mock::Newest {
        return Ok(Release { version: env!("CARGO_PKG_VERSION").into(), notes: Vec::new() });
    }
    let mut parts = env!("CARGO_PKG_VERSION").split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    Ok(Release {
        version: format!("{major}.{}.0", minor + 1),
        // As many as skipping three releases gives, to show how much there is to read.
        notes: mock_notes(major, minor),
    })
}

/// For «Hva er nytt» in the settings.
pub async fn history(cx: &mut gpui::AsyncApp) -> std::io::Result<Vec<release::Notes>> {
    if mock() == Mock::No {
        return cx.background_executor().spawn(async { release::history() }).await;
    }
    cx.background_executor().timer(Duration::from_millis(300)).await;
    let mut parts = env!("CARGO_PKG_VERSION").split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let mut notes = if mock() == Mock::Newest { Vec::new() } else { mock_notes(major, minor) };
    let point = |version: String, text: &str| release::Notes { version, sections: vec![("Nytt".into(), vec![text.into()])] };
    notes.push(point(env!("CARGO_PKG_VERSION").into(), "Hva er nytt kan også åpnes fra innstillingene."));
    notes.push(point(format!("{major}.{}.0", minor.saturating_sub(1)), "En eldre versjon, så lista har noe å bla i."));
    Ok(notes)
}

pub fn can_install() -> bool {
    mock() != Mock::No || installed()
}

fn mock_notes(major: u64, minor: u64) -> Vec<release::Notes> {
    let notes = |version: String, sections: &[(&str, &[&str])]| release::Notes {
        version,
        sections: sections.iter().map(|(t, p)| (t.to_string(), p.iter().map(|p| p.to_string()).collect())).collect(),
    };
    vec![
        notes(
            format!("{major}.{}.0", minor + 1),
            &[
                (
                    "Nytt",
                    &[
                        "Innstillingene (Cmd+,) har fått nytt design, delt i Generelt, Utseende, Agentliste og Claude Code, med brytere, valg og en forklaring under hver innstilling.",
                        "Tastatursnarveiene (Cmd+?) har samme ramme som innstillingene.",
                        "Når ingen terminal er åpen, viser appen hvordan du starter en ny Claude (Cmd+N) eller fortsetter en samtale (Cmd+E).",
                    ],
                ),
                ("Endret", &["Skriftstørrelsen i innstillingene skalerer hele vinduet, som Cmd+ og Cmd− gjør.", "Dobbelt- og trippelklikk markerer også når Claude Code har musa, og Kopier står i høyreklikkmenyen."]),
                ("Rettet", &["Raden under musa lyser opp med en gang i innstillingene og tastatursnarveiene."]),
            ],
        ),
        notes(
            format!("{major}.{minor}.4"),
            &[
                (
                    "Nytt",
                    &[
                        "Cmd+E finner en sesjon på tittel, prosjekt og branch, både de som kjører og de som er lukket. Uten søk står de som kjører først.",
                        "Cmd+R søker i alt du og Claude har skrevet i samtalene, med treffene ved siden av.",
                        "Farger i innstillingene går fra Av til 100 i steg på 10. 50 er som før.",
                    ],
                ),
                ("Endret", &["Velgeren har fanene Sesjoner og Ny, til høyre i feltet.", "Cmd+E og Cmd+N har mindre luft mellom radene."]),
                ("Rettet", &["Cmd+Tab inn i appen var tregt mens en Claude jobbet. Appen tegner nå sjeldnere og bruker mindre GPU per bilde."]),
            ],
        ),
        notes(
            format!("{major}.{minor}.3"),
            &[
                (
                    "Nytt",
                    &[
                        "Høyreklikk i en terminal gir en meny med kopier, lim inn, lenken under musa, nytt skall og diff.",
                        "Midtklikk limer inn. På Linux limer det inn fra PRIMARY.",
                        "«System» under Tema velger mørkt eller lyst etter systemet.",
                    ],
                ),
                ("Endret", &["Kortet til Claude-en har også ×.", "Knappen ? heter Tastatursnarveier."]),
            ],
        ),
    ]
}

/// From the menu or the settings, so a skipped version is shown again, and the answer is
/// shown when there is no new one too.
pub fn check_now(view: &mut TerminalView, cx: &mut Context<TerminalView>) {
    if matches!(view.update, Some(Update::Checking | Update::Installing(_) | Update::SwappingCore | Update::CoreNeeded { .. })) {
        return;
    }
    if mock() == Mock::No && !installed() {
        done(view, cx, "Bare appen fra installer.sh kan oppdatere seg selv".into());
        return;
    }
    view.update = Some(Update::Checking);
    cx.spawn(async move |this, cx| {
        let found = fetch(cx).await;
        let _ = this.update(cx, |view, cx| {
            if !matches!(view.update, Some(Update::Checking)) {
                return;
            }
            match found {
                Ok(release) if release::newer(&release.version, env!("CARGO_PKG_VERSION")) => {
                    view.announced = Some(release.version.clone());
                    view.update = Some(Update::Available { release });
                }
                Ok(_) => done(view, cx, format!("{} er den nyeste versjonen", env!("CARGO_PKG_VERSION"))),
                Err(_) => view.update = Some(Update::Failed("Fikk ikke svar fra GitHub".into())),
            }
            cx.notify();
        });
    })
    .detach();
}

/// From the settings. A check that is waiting goes on, so turning it off and on again does not
/// start another.
pub fn set_updates(view: &mut TerminalView, on: bool, cx: &mut Context<TerminalView>) {
    view.updates = Some(on);
    view.save_settings();
    if matches!(view.update, Some(Update::Ask)) {
        view.update = None;
    }
    if on && !view.checking && (mock() != Mock::No || installed()) {
        check(cx);
    }
}

fn answer(view: &mut TerminalView, yes: bool, cx: &mut Context<TerminalView>) {
    view.updates = Some(yes);
    view.save_settings();
    view.update = None;
    if yes {
        check(cx);
    }
}

fn later(cx: &mut Context<TerminalView>, secs: u64, f: impl FnOnce(&mut TerminalView, &mut Context<TerminalView>) + 'static) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_secs(secs)).await;
        let _ = this.update(cx, |view, cx| {
            f(view, cx);
            cx.notify();
        });
    })
    .detach();
}

fn done(view: &mut TerminalView, cx: &mut Context<TerminalView>, text: String) {
    view.update = Some(Update::Done(text));
    later(cx, 5, |view, _| {
        if matches!(view.update, Some(Update::Done(_))) {
            view.update = None;
        }
    });
}

/// In the background, so the window does not wait, with what it prints in a log.
fn run(
    cx: &mut Context<TerminalView>,
    mut command: Command,
    log: &'static str,
    then: impl FnOnce(&mut TerminalView, &mut Context<TerminalView>) + 'static,
) {
    let path = nerdr_client::dirs::data_dir().map(|d| d.join(log));
    cx.spawn(async move |this, cx| {
        let file = path.clone();
        let result = cx
            .background_executor()
            .spawn(async move {
                let out = file.as_ref().and_then(|p| {
                    let _ = std::fs::create_dir_all(p.parent()?);
                    std::fs::File::create(p).ok()
                });
                let (stdout, stderr) = match out.as_ref().and_then(|f| Some((f.try_clone().ok()?, f.try_clone().ok()?))) {
                    Some((o, e)) => (Stdio::from(o), Stdio::from(e)),
                    None => (Stdio::null(), Stdio::null()),
                };
                // An app started from a terminal in the core has its id without being in it,
                // and `nerdr oppgrader` would then go on in the background while the app restarts.
                command.envs(crate::shell_env::vars()).env_remove("NERDR_CORE_TERMINAL");
                // Its own group, so quitting the app on the way does not stop it.
                command.stdin(Stdio::null()).stdout(stdout).stderr(stderr).process_group(0).status()
            })
            .await;
        let _ = this.update(cx, |view, cx| {
            match result {
                Ok(s) if s.success() => then(view, cx),
                _ => {
                    let shown = path.map(|p| nerdr_client::text::with_tilde(&p)).unwrap_or_default();
                    view.update = Some(Update::Failed(format!("Se {shown}")));
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// The terminals live in the core, so the window can go and come back without them.
fn relaunch(view: &mut TerminalView, cx: &mut Context<TerminalView>, done: &str) {
    let command = match relaunch_target() {
        Some(app) => {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", "sleep 1; open \"$0\""]).arg(app);
            Some(c)
        }
        // The installer moves a new file in place, and Linux then gives the old one's path
        // with « (deleted)» after it, which cannot be started.
        None if cfg!(target_os = "linux") => None,
        None => std::env::current_exe().ok().map(Command::new),
    };
    let started = command.is_some_and(|mut c| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().is_ok());
    if started {
        cx.quit();
    } else {
        view.update = Some(Update::Restart(done.into()));
    }
}

pub(crate) fn install(view: &mut TerminalView, cx: &mut Context<TerminalView>) {
    let Some(Update::Available { release, .. }) = &view.update else { return };
    let version = release.version.clone();
    view.update = Some(Update::Installing(std::time::Instant::now()));
    match mock() {
        Mock::No => {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", &release::install_command()]);
            run(cx, c, "oppdater.log", |view, cx| relaunch(view, cx, "nerdr er oppdatert!"));
        }
        m => later(cx, 3, move |view, cx| match m {
            Mock::Core => view.update = Some(Update::CoreNeeded { core: nerdr_core_protocol::CORE_VERSION.into(), app: version }),
            Mock::Restart => view.update = Some(Update::Restart("nerdr er oppdatert!".into())),
            _ => done(view, cx, format!("Oppdatert til {version}")),
        }),
    }
}

fn swap_core(view: &mut TerminalView, cx: &mut Context<TerminalView>) {
    let Some(Update::CoreNeeded { core, .. }) = &view.update else { return };
    // Another app on the same core may have swapped it since this one asked.
    let from = core.clone();
    let n = claudes(view).len();
    view.update = Some(Update::SwappingCore);
    match mock() {
        Mock::No => {
            let mut c = Command::new(nerdr_beside(std::env::current_exe().ok().as_deref()));
            c.args(["oppgrader", "--ja", "--fra", &from]);
            // The view finds the core again by itself. A core from before `core.upgrade` is
            // stopped and started over, which can take longer than the view waits.
            run(cx, c, "oppgrader.log", |view, cx| match view.error {
                Some(_) => relaunch(view, cx, "Kjernen er byttet!"),
                None => done(view, cx, "Kjernen er byttet".into()),
            });
        }
        _ => later(cx, 3, move |view, cx| done(view, cx, format!("Kjernen er byttet, og {n} Claude-er er startet igjen"))),
    }
}

/// The `nerdr` built with this app, as the core is found: a build under `target/` would
/// otherwise swap to the core of the installed `nerdr` first in `PATH`.
fn nerdr_beside(this: Option<&std::path::Path>) -> PathBuf {
    this.and_then(std::path::Path::parent)
        .map(|folder| folder.join("nerdr"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("nerdr"))
}

fn claudes(view: &TerminalView) -> Vec<&nerdr_client::list::Card> {
    view.terminals.iter().filter(|c| c.claude_pid.is_some()).collect()
}

fn busy(view: &TerminalView) -> Vec<&nerdr_client::list::Card> {
    // What runs in the background stops too when the Claude starts again.
    view.terminals.iter().filter(|c| c.background || matches!(c.badge, Some(Badge::Working | Badge::Asking))).collect()
}

struct Look {
    theme: &'static crate::theme::Theme,
    bright: Hsla,
    dim: Hsla,
    quiet: Hsla,
    accent: Hsla,
    warn: Hsla,
}

impl Look {
    fn glass(&self, a: f32) -> Hsla {
        self.theme.glass(a)
    }
}

fn heading(color: Hsla, text: impl Into<SharedString>, l: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(dot(color))
        .child(div().flex_1().font_weight(FontWeight::MEDIUM).text_color(l.bright).child(text.into()))
}

fn detail(text: impl Into<SharedString>, l: &Look) -> Div {
    div().pl(px(16.0)).text_size(px(12.0)).text_color(l.dim).child(text.into())
}

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> Option<Div> {
    let update = view.update.as_ref()?;
    if matches!(update, Update::Ask) && crate::front::asks_updates(view) {
        return None;
    }
    let t = view.theme;
    let l = Look {
        theme: t,
        bright: hsla(t.foreground),
        dim: hsla(t.on_list(0.55)),
        quiet: hsla(t.on_list(0.35)),
        accent: hsla(t.ansi[4]),
        warn: hsla(t.accent),
    };
    let column = || div().flex().flex_col().gap(px(6.0));
    let body = match update {
        Update::Ask => column()
            .child(heading(l.accent, "Si fra om nye versjoner?", &l))
            .child(detail("nerdr spør GitHub én gang i timen.", &l))
            .child(buttons(("Ja", |v, cx| answer(v, true, cx)), ("Nei", |v, cx| answer(v, false, cx)), &l, cx)),
        Update::Available { release } => column()
            .child(heading(l.accent, format!("nerdr {} er ute", release.version), &l).when(!release.notes.is_empty(), |d| {
                d.child(link("notes", "Hva er nytt", &l, cx, |view, _| view.open_news()))
            }))
            .child(buttons(("Oppdater", install), ("Senere", shrink), &l, cx)),
        Update::Checking => working("Leter etter oppdateringer …", &l),
        Update::Installing(since) => {
            let seconds = since.elapsed().as_secs();
            let log = nerdr_client::dirs::data_dir().map(|d| nerdr_client::text::with_tilde(&d.join("oppdater.log"))).unwrap_or_default();
            column()
                .child(div().flex().items_center().gap(px(8.0)).text_color(l.dim).child(dot(l.quiet)).child("Oppdaterer …").child(
                    div().text_color(l.quiet).child(if seconds < 60 { format!("{seconds} s") } else { format!("{} min", seconds / 60) }),
                ))
                .when(seconds >= HANGS, |d| d.child(detail(format!("Henger det? Se {log}"), &l)))
        }
        Update::CoreNeeded { core, app } => {
            let busy = busy(view);
            let all = claudes(view).len();
            let versions = format!("Kjernen er {core}, og appen trenger {app}.");
            let say = match (busy.len(), all) {
                (_, 0) => format!("{versions} Ingen Claude-er kjører, så ingenting avbrytes."),
                (0, 1) => format!("{versions} Claude-en startes igjen med samtalen."),
                (0, all) => format!("{versions} Alle {all} Claude-er startes igjen med samtalen."),
                (n, all) => format!("{versions} {n} av {all} Claude-er holder på og blir avbrutt. Alle startes igjen med samtalen."),
            };
            column()
                .child(heading(l.warn, "Kjernen må byttes", &l))
                .child(detail(say, &l))
                .children((!busy.is_empty()).then(|| {
                    div().flex().flex_col().pl(px(16.0)).text_size(px(11.5)).text_color(l.quiet).children(
                        busy.iter()
                            .take(4)
                            .map(|c| div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(format!("· {}", c.title))),
                    )
                }))
                .child(buttons(("Bytt kjerne", swap_core), ("Senere", shrink), &l, cx))
        }
        Update::SwappingCore => working("Bytter kjerne …", &l),
        Update::Failed(text) => column()
            .child(heading(hsla(t.ansi[1]), "Det gikk ikke", &l))
            .child(detail(text.clone(), &l))
            .child(div().pl(px(16.0)).child(link("close", "Lukk", &l, cx, |view, _| view.update = None))),
        Update::Restart(text) => column()
            .child(heading(l.accent, text.clone(), &l))
            .child(detail("Start nerdr på nytt for at endringene skal tre i kraft.", &l))
            .child(buttons(("Avslutt nerdr", |_, cx| cx.quit()), ("Lukk", |v, _| v.update = None), &l, cx)),
        Update::Done(text) => div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_color(l.dim)
            .child(div().w(px(8.0)).text_color(l.accent).child("✓"))
            .child(div().flex_1().child(text.clone())),
        Update::Later(inner) => return Some(later_line(inner, &l, cx)),
    };
    Some(
        div()
            .flex_none()
            .mx(px(8.0))
            .mb(px(10.0))
            .px(px(10.0))
            .py(px(9.0))
            .rounded(px(9.0))
            .bg(l.glass(0.05))
            .border_1()
            .border_color(l.glass(0.08))
            .child(body),
    )
}

fn dot(color: Hsla) -> Div {
    div().flex_none().size(px(8.0)).rounded_full().bg(color)
}

fn working(text: &'static str, l: &Look) -> Div {
    div().flex().items_center().gap(px(8.0)).text_color(l.dim).child(dot(l.quiet)).child(text)
}

type Action = fn(&mut TerminalView, &mut Context<TerminalView>);

fn shrink(view: &mut TerminalView, _: &mut Context<TerminalView>) {
    if let Some(u) = view.update.take() {
        view.update = Some(Update::Later(Box::new(u)));
    }
}

fn link(id: &'static str, text: &'static str, l: &Look, cx: &mut Context<TerminalView>, f: Action) -> Stateful<Div> {
    let bright = l.bright;
    div()
        .id(id)
        .flex_none()
        .text_size(px(11.5))
        .text_color(l.quiet)
        .cursor_pointer()
        .hover(move |s| s.text_color(bright))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                f(view, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(text)
}

fn buttons(primary: (&'static str, Action), other: (&'static str, Action), l: &Look, cx: &mut Context<TerminalView>) -> Div {
    let (label, f) = primary;
    let (bright, glass) = (l.bright, l.glass(0.18));
    let button = div()
        .id(SharedString::from(label))
        .px(px(10.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .bg(l.glass(0.12))
        .text_size(px(12.0))
        .text_color(l.bright)
        .cursor_pointer()
        .hover(move |s| s.bg(glass).text_color(bright))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                f(view, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(label);
    div().flex().items_center().gap(px(12.0)).pl(px(16.0)).pt(px(2.0)).child(button).child(link("other", other.0, l, cx, other.1))
}

/// Dim and out of the way, but still there. The × skips the release until the next
/// one; a core from another version cannot be skipped, since what is new can fail on it.
fn later_line(inner: &Update, l: &Look, cx: &mut Context<TerminalView>) -> Div {
    let (text, color, skip) = match inner {
        Update::Available { release, .. } => (format!("nerdr {} er klar", release.version), l.accent, Some(release.version.clone())),
        _ => ("Kjernen må byttes".to_string(), l.warn, None),
    };
    let (bright, glass) = (l.bright, l.glass(0.05));
    let open = div()
        .id("later-open")
        .flex_1()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .text_color(l.quiet)
        .cursor_pointer()
        .hover(move |s| s.bg(glass).text_color(bright))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                if let Some(Update::Later(inner)) = view.update.take() {
                    view.update = Some(*inner);
                }
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(div().flex_none().size(px(6.0)).rounded_full().bg(Hsla { a: 0.7, ..color }))
        .child(text);
    div().flex_none().flex().items_center().mx(px(8.0)).mb(px(8.0)).child(open).children(skip.map(|version| {
        let bright = l.bright;
        div()
            .id("skip")
            .px(px(8.0))
            .text_size(px(14.0))
            .text_color(l.quiet)
            .cursor_pointer()
            .hover(move |s| s.text_color(bright))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                    view.skipped = Some(version.clone());
                    view.save_settings();
                    view.update = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child("×")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_is_swapped_with_the_nerdr_beside_the_app_and_else_the_one_in_path() {
        let folder = std::env::temp_dir().join(format!("nerdr-beside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let app = folder.join("nerdr-app");
        assert_eq!(nerdr_beside(Some(&app)), PathBuf::from("nerdr"));
        std::fs::write(folder.join("nerdr"), "").unwrap();
        assert_eq!(nerdr_beside(Some(&app)), folder.join("nerdr"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
