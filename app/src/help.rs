//! The keys (Cmd+? or Alt+?), in the same layout as the settings: the sections on the left and the keys
//! of the chosen one on the right. The table in `app/README.md` says the same and changes with it.

use gpui::{Context, Div, Keystroke, MouseButton, MouseDownEvent, div, prelude::*};

use crate::popup::{self, Look};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::{Dir, TerminalView};

/// The keys of a row. The ones nerdr has are read from `shortcuts`, so they follow the platform.
enum Keys {
    Of(Command),
    /// The modifiers of the command, with these keys after them.
    With(Command, &'static [&'static str]),
    Link,
    /// Jump to source in jetdiff, which is on Ctrl outside macOS.
    Source,
    Plain(&'static [&'static str]),
}

const SECTIONS: [(&str, &[(Keys, &str)]); 5] = [
    (
        "Sesjoner",
        &[
            (Keys::Of(Command::Sessions), "Finn en sesjon på tittel, prosjekt eller branch, og gå til den eller fortsett den"),
            (Keys::Of(Command::New), "Ny Claude i en mappe"),
            (Keys::Of(Command::Task), "Ny chat med oppgaven du skriver, der Claude finner mappene selv"),
            (Keys::Of(Command::Resume), "Søk i det du og Claude skrev i alle samtalene"),
            (Keys::Of(Command::Shell), "Nytt skall ved siden av, i sesjonen du står i"),
            (Keys::Of(Command::Close), "Stopp terminalen med tastene, og skallene med den når det er agenten"),
        ],
    ),
    (
        "Agentlista",
        &[
            (Keys::With(Command::Go(Dir::Left), &["H", "J", "K", "L"]), "Kortet til venstre, under, over eller til høyre, også med piltastene"),
            (Keys::Of(Command::Zoom), "Bare kortet med tastene, eller alle igjen"),
            (Keys::With(Command::Card(0), &["1–9"]), "Kort nummer 1–9"),
            (Keys::With(Command::Go(Dir::Up), &["↑", "↓"]), "I lista: raden over eller under, så lenge tasten holdes"),
            (Keys::Of(Command::ToggleList), "Skjul eller vis lista"),
        ],
    ),
    (
        "Visning",
        &[
            (Keys::With(Command::Bigger, &["+", "−", "0"]), "Større, mindre eller vanlig skrift"),
            (Keys::Of(Command::Color), "Flatt eller lilla og turkis bak vinduet"),
            (Keys::Of(Command::Replies), "Det Claude sa sist, under tittelen på kortet"),
            (Keys::Of(Command::Settings), "Innstillinger"),
            (Keys::Link, "Åpner lenken under musa, som er understreket når tasten holdes"),
            (Keys::Plain(&["dra"]), "Markerer tekst. Dobbeltklikk tar ordet og trippelklikk linja. Med ⇧ også når programmet bruker musa"),
            (Keys::Of(Command::Copy), "Kopierer det som er markert"),
            (Keys::Plain(&["Ctrl", "Z"]), "Stopper programmet i et skall. En Claude får den ikke"),
            (Keys::Plain(&["høyreklikk"]), "Kopier, lim inn, lenken under musa, nytt skall og diff. I lista ny Claude, ny chat og samtaler"),
            (Keys::Plain(&["midtklikk"]), "Limer inn det som er markert, på Linux også fra andre programmer"),
            (Keys::Plain(&["hjul"]), "Ruller i historikken. Det du skriver, tar deg ned igjen"),
        ],
    ),
    (
        "Diff",
        &[
            (Keys::Of(Command::Diff), "Diffen til mappa i stedet for Claude-en, eller tilbake"),
            (Keys::Plain(&["c"]), "Kommentar på linja, som Claude-en får når du trykker Enter. Dobbeltklikk gjør det samme"),
            (Keys::Source, "Neovim på linja, i et kort ved siden av. F4 gjør det samme"),
            (Keys::Plain(&["?"]), "Taster i diffen"),
        ],
    ),
    (
        "For agenter",
        &[
            (Keys::Plain(&["/nerdr"]), "Skillen som lar en Claude lese, starte og snakke med de andre. Kopier skill/nerdr fra github.com/nicolayro/nerdr til ~/.claude/skills/"),
            (Keys::Plain(&["nerdr ny"]), "Starter en Claude fra en annen Claude, som står under den når kull er på"),
            (Keys::Plain(&["nerdr diff"]), "Diffen eller en PR i kortet til Claude-en som ba om den"),
        ],
    ),
];

fn chips(keys: &Keys) -> Vec<&'static str> {
    match keys {
        Keys::Of(c) => shortcuts::keys(*c).to_vec(),
        Keys::With(c, after) => shortcuts::modifiers(*c).iter().chain(after.iter()).copied().collect(),
        Keys::Link => shortcuts::link_chips().to_vec(),
        Keys::Source if cfg!(target_os = "macos") => vec!["⌘", "↓"],
        Keys::Source => vec!["Ctrl", "↓"],
        Keys::Plain(keys) => keys.to_vec(),
    }
}

#[derive(Default)]
pub struct Help {
    section: usize,
}

impl TerminalView {
    pub fn toggle_help(&mut self) {
        if self.help.take().is_some() {
            return;
        }
        self.picker = None;
        self.task = None;
        self.search = None;
        self.settings = None;
        self.help = Some(Help::default());
    }

    pub fn help_key(&mut self, k: &Keystroke) {
        let Some(h) = &mut self.help else { return };
        match k.key.as_str() {
            "escape" => self.help = None,
            "c" if k.modifiers.control => self.help = None,
            "up" | "k" => h.section = h.section.saturating_sub(1),
            "down" | "j" => h.section = (h.section + 1).min(SECTIONS.len() - 1),
            _ => {}
        }
    }
}

pub fn render(view: &TerminalView, help: &Help, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let sections = SECTIONS.iter().enumerate().map(|(s, (name, _))| {
        div()
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(s == help.section, |d| d.bg(l.selected))
            .when(s != help.section, |d| d.text_color(l.dim))
            .child(*name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                    if let Some(h) = &mut v.help {
                        h.section = s;
                    }
                    cx.notify();
                }),
            )
    });
    let side = div().flex().flex_col().w(px(170.0)).py(px(8.0)).border_r_1().border_color(l.line).children(sections);
    let (name, keys) = SECTIONS[help.section];
    let rows = keys.iter().map(|(keys, text)| {
        div()
            .flex()
            .items_start()
            .gap(px(12.0))
            .px(px(16.0))
            .py(px(6.0))
            .child(div().flex().flex_none().gap(px(4.0)).w(px(130.0)).children(chips(keys).into_iter().map(|k| l.key(k))))
            .child(div().flex_1().min_w_0().child(*text))
    });
    let main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .py(px(8.0))
        .child(div().px(px(16.0)).pt(px(4.0)).pb(px(8.0)).text_size(px(16.0)).child(name))
        .children(rows);
    let hints = vec![l.hint(&["↑", "↓"], "Velg", false), l.hint(&["esc"], "Lukk", false)];
    let version = format!("nerdr {}", env!("CARGO_PKG_VERSION"));
    let panel = l
        .panel(theme)
        .child(div().flex().min_h(px(260.0)).child(side).child(main))
        .child(l.meta(div().child(version), hints));
    popup::overlay(theme, panel, |v| v.help = None, cx)
}
