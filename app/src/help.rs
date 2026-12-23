//! The keys (Cmd+? or Alt+?), in the same frame as the settings: the sections on the left and
//! the keys of the chosen one on the right. The table in `app/README.md` says the same and
//! changes with it.

use gpui::{Context, Div, Hsla, Stateful, Keystroke, MouseButton, MouseDownEvent, div, prelude::*, svg};

use crate::marks::MARKS;
use crate::popup::{self, Look};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::{Dir, TerminalView};
use crate::theme::hsla;

/// The keys of a row. The ones nerdr has are read from `shortcuts`, so they follow the platform.
enum Keys {
    Of(Command),
    /// The modifiers of the command, with these keys after them.
    With(Command, &'static [&'static str]),
    Link,
    /// Jump to source in jetdiff, which is on Ctrl outside macOS.
    Source,
    Plain(&'static [&'static str]),
    /// What the mouse does, or a command, so it does not look like a key.
    Word(&'static str),
    /// One of `marks::MARKS`, drawn as the card draws it.
    Mark(usize),
}

/// The name, the line under it, and the keys.
type Row = (&'static str, &'static str, Keys);

const SECTIONS: [(&str, &str, &[Row]); 7] = [
    (
        "marks.svg",
        "Tilstander",
        &[
            (MARKS[0].title, MARKS[0].line, Keys::Mark(0)),
            (MARKS[1].title, MARKS[1].line, Keys::Mark(1)),
            (MARKS[2].title, MARKS[2].line, Keys::Mark(2)),
            (MARKS[3].title, MARKS[3].line, Keys::Mark(3)),
            (MARKS[4].title, MARKS[4].line, Keys::Mark(4)),
            (MARKS[5].title, MARKS[5].line, Keys::Mark(5)),
            (MARKS[6].title, MARKS[6].line, Keys::Mark(6)),
        ],
    ),
    (
        "search.svg",
        "Sesjoner",
        &[
            ("Finn en sesjon", "Søk på tittel, prosjekt eller branch, og gå til den eller fortsett den.", Keys::Of(Command::Sessions)),
            ("Ny Claude", "Velg mappa den skal jobbe i.", Keys::Of(Command::New)),
            ("Ny chat", "Skriv oppgaven, så finner Claude mappene selv.", Keys::Of(Command::Task)),
            ("Søk i samtaler", "Søker i det du og Claude har skrevet i alle samtalene.", Keys::Of(Command::Resume)),
            ("Nytt skall", "Ved siden av, i sesjonen du står i.", Keys::Of(Command::Shell)),
            ("Stopp", "Stopper terminalen du står i. Er det Claude-en, stopper skallene i sesjonen også.", Keys::Of(Command::Close)),
        ],
    ),
    (
        "list.svg",
        "Agentliste",
        &[
            ("Flytt mellom kortene", "Også med ⌘ og piltastene.", Keys::With(Command::Go(Dir::Left), &["H", "J", "K", "L"])),
            ("Gå til kort 1–9", "", Keys::With(Command::Card(0), &["1–9"])),
            ("Bare dette kortet", "Trykk igjen for å se alle.", Keys::Of(Command::Zoom)),
            ("Bla i lista", "Så lenge ⌘ holdes.", Keys::With(Command::Go(Dir::Up), &["↑", "↓"])),
            ("Skjul lista", "Trykk igjen for å vise den.", Keys::Of(Command::ToggleList)),
        ],
    ),
    (
        "terminal.svg",
        "Terminal",
        &[
            ("Marker tekst", "Dobbeltklikk tar ordet, trippelklikk linja. Hold ⇧ når programmet bruker musa.", Keys::Word("dra")),
            ("Kopier", "", Keys::Of(Command::Copy)),
            ("Lim inn det som er markert", "På Linux også fra andre programmer.", Keys::Word("midtklikk")),
            ("Åpne lenke", "Lenken er understreket når tasten holdes. Et bilde vises når musa står over.", Keys::Link),
            ("Rull i historikken", "Skriver du noe, går den ned igjen.", Keys::Word("hjul")),
            ("Meny", "Kopier, lim inn, lenke, nytt skall og diff. I lista ny Claude og samtaler.", Keys::Word("høyreklikk")),
            ("Stopp programmet i et skall", "En Claude får ikke tasten, så den stopper ikke.", Keys::Plain(&["Ctrl", "Z"])),
        ],
    ),
    (
        "window.svg",
        "Vindu",
        &[
            ("Større og mindre", "Hele vinduet. ⌘0 går tilbake til størrelsen i innstillingene.", Keys::With(Command::Bigger, &["+", "−", "0"])),
            ("Bakgrunnslys", "Lilla og turkis lys bak agentlista, av eller på.", Keys::Of(Command::Color)),
            ("Siste svar", "Det Claude svarte sist, under tittelen.", Keys::Of(Command::Replies)),
            ("Innstillinger", "", Keys::Of(Command::Settings)),
            ("Tastatursnarveier", "Denne.", Keys::Of(Command::Help)),
        ],
    ),
    (
        "diff.svg",
        "Diff",
        &[
            ("Vis diffen", "Endringene i mappa i stedet for Claude-en. Trykk igjen for å gå tilbake.", Keys::Of(Command::Diff)),
            ("Kommenter linja", "Claude-en får kommentarene når du trykker ↵. Dobbeltklikk gjør det samme.", Keys::Plain(&["C"])),
            ("Åpne i Neovim", "På linja, i et kort ved siden av. F4 gjør det samme.", Keys::Source),
            ("Alle tastene i diffen", "", Keys::Plain(&["?"])),
        ],
    ),
    (
        "claude.svg",
        "For Claude",
        &[
            (
                "Pluginen nerdr",
                "Lar en Claude lese, starte og snakke med de andre. Installer den i Claude Code med /plugin install nerdr --marketplace nicolayro/nerdr.",
                Keys::Word("/nerdr:nerdr"),
            ),
            ("Start en Claude fra en Claude", "Den nye legges under den som startet den, når «Samle startede agenter» er på.", Keys::Word("nerdr ny")),
            ("Vis en diff eller PR", "I kortet til Claude-en som ba om den.", Keys::Word("nerdr diff")),
        ],
    ),
];

fn chips(keys: &Keys) -> Vec<&'static str> {
    match keys {
        Keys::Of(c) => shortcuts::keys(*c).to_vec(),
        Keys::With(c, after) => shortcuts::modifiers(*c).iter().chain(after.iter()).copied().collect(),
        Keys::Link => shortcuts::link_chips()[..1].to_vec(),
        Keys::Source if cfg!(target_os = "macos") => vec!["⌘", "↓"],
        Keys::Source => vec!["Ctrl", "↓"],
        Keys::Plain(keys) => keys.to_vec(),
        Keys::Word(_) | Keys::Mark(_) => Vec::new(),
    }
}

/// The texts say ⌘, which is Alt outside macOS: «⌘0» becomes «Alt+0».
fn for_platform(text: &str) -> String {
    with_modifier(text, shortcuts::modifiers(Command::Sessions)[0])
}

fn with_modifier(text: &str, modifier: &str) -> String {
    if modifier == "⌘" {
        return text.to_string();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('⌘') {
        out.push_str(&rest[..i]);
        out.push_str(modifier);
        rest = &rest[i + '⌘'.len_utf8()..];
        if rest.starts_with(|c: char| c.is_alphanumeric()) {
            out.push('+');
        }
    }
    out + rest
}

fn word(l: &Look, text: &'static str) -> Div {
    div().px(px(6.0)).rounded(px(5.0)).border_1().border_color(l.faint).text_size(px(11.5)).line_height(px(16.0)).text_color(l.dim).child(text)
}

fn rows(view: &TerminalView, l: &Look, scale: f32, section: usize, hover: Hsla) -> Vec<Stateful<Div>> {
    let (_, _, rows) = SECTIONS[section];
    rows.iter()
        .enumerate()
        .map(|(i, (name, desc, keys))| {
            let texts = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(*name)
                .when(!desc.is_empty(), |d| d.child(div().text_size(px(11.5)).line_height(px(16.0)).text_color(l.dim).child(for_platform(desc))));
            let keys_shown = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .children(chips(keys).into_iter().map(|k| l.key(k)))
                .children(match keys {
                    Keys::Word(w) => Some(word(l, w).into_any_element()),
                    Keys::Link => Some(word(l, "klikk").into_any_element()),
                    Keys::Mark(i) => Some(div().w(px(24.0)).flex().justify_center().child(crate::marks::dot(view, scale, MARKS[*i].badge, MARKS[*i].background)).into_any_element()),
                    _ => None,
                });
            div()
                .id(("help-row", i))
                .flex()
                .items_center()
                .gap(px(12.0))
                .mx(px(6.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .hover(|d| d.bg(hover))
                .child(texts)
                .child(keys_shown)
        })
        .collect()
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
        self.news = None;
        self.help = Some(Help::default());
    }

    pub fn help_key(&mut self, k: &Keystroke) {
        let Some(h) = &mut self.help else { return };
        let up = matches!((k.key.as_str(), k.modifiers.control), ("up" | "k", _) | ("p", true));
        let down = matches!((k.key.as_str(), k.modifiers.control), ("down" | "j", _) | ("n", true));
        if up {
            h.section = h.section.saturating_sub(1);
        } else if down {
            h.section = (h.section + 1).min(SECTIONS.len() - 1);
        } else if k.key == "escape" || (k.key == "c" && k.modifiers.control) {
            self.help = None;
        }
    }
}

pub fn render(view: &TerminalView, help: &Help, scale: f32, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let hover = hsla(theme.ink(theme.raised, 0.07));
    let sections = SECTIONS.iter().enumerate().map(|(s, &(icon, name, _))| {
        let on = s == help.section;
        div()
            .id(("help-section", s))
            .flex()
            .items_center()
            .gap(px(10.0))
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(on, |d| d.bg(l.selected))
            .when(!on, |d| d.hover(|d| d.bg(hover)))
            .child(svg().path(icon).flex_none().size(px(16.0)).text_color(if on { l.fg } else { l.dim }))
            .child(name)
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
    let side = div().flex().flex_col().flex_none().w(px(170.0)).py(px(8.0)).border_r_1().border_color(l.line).children(sections.collect::<Vec<_>>());
    let main = div()
        .id("help-section")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .h(px(400.0))
        .overflow_y_scroll()
        .py(px(8.0))
        .child(div().px(px(16.0)).pt(px(4.0)).pb(px(6.0)).text_size(px(16.0)).child(SECTIONS[help.section].1))
        .children(rows(view, &l, scale, help.section, hover));
    let hints = vec![l.hint(&["↑", "↓"], "Del", false), l.hint(&["esc"], "Lukk", false)];
    let version = div().child(concat!("nerdr ", env!("CARGO_PKG_VERSION")));
    let panel = l.panel(theme).w(px(WIDTH)).child(div().flex().child(side).child(main)).child(l.meta(version, hints));
    popup::overlay(theme, panel, |v| v.help = None, cx)
}

/// As wide as the settings, so the two look like one kind of window.
const WIDTH: f32 = 700.0;

#[cfg(test)]
mod tests {
    use super::with_modifier;

    #[test]
    fn says_alt_outside_macos() {
        assert_eq!(with_modifier("⌘0 går tilbake. Så lenge ⌘ holdes.", "Alt"), "Alt+0 går tilbake. Så lenge Alt holdes.");
        assert_eq!(with_modifier("⌘0", "⌘"), "⌘0");
    }
}
