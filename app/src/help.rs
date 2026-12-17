//! The keys (Cmd+?), in the same layout as the settings: the sections on the left and the keys
//! of the chosen one on the right. The table in `app/README.md` says the same and changes with it.

use gpui::{Context, Div, Keystroke, MouseButton, MouseDownEvent, div, prelude::*};

use crate::popup::{self, Look};
use crate::scale::px;
use crate::terminal::TerminalView;

type Keys = (&'static [&'static str], &'static str);

const SECTIONS: [(&str, &[Keys]); 5] = [
    (
        "Sesjoner",
        &[
            (&["⌘", "E"], "Søk i sesjonene, med teksten videre til ⌘R og ⌘N"),
            (&["⌘", "N"], "Ny Claude i en mappe"),
            (&["⌘", "⇧", "N"], "Ny chat med oppgaven du skriver, der Claude finner mappene selv"),
            (&["⌘", "R"], "Fortsett en tidligere samtale"),
            (&["⌘", "T"], "Nytt skall ved siden av, i sesjonen du står i"),
            (&["⌘", "W"], "Stopp terminalen med tastene, men ikke agenten"),
        ],
    ),
    (
        "Agentlista",
        &[
            (&["⌘", "H", "J", "K", "L"], "Kortet til venstre, under, over eller til høyre, også med piltastene"),
            (&["⌘", "⏎"], "Bare kortet med tastene, eller alle igjen"),
            (&["⌘", "1–9"], "Kort nummer 1–9"),
            (&["⌘", "↑", "↓"], "I lista: raden over eller under, så lenge ⌘ holdes"),
            (&["⌘", "S"], "Skjul eller vis lista"),
        ],
    ),
    (
        "Visning",
        &[
            (&["⌘", "+", "−", "0"], "Større, mindre eller vanlig skrift"),
            (&["⌘", "G"], "Flatt eller lilla og turkis bak vinduet"),
            (&["⌘", "I"], "Det Claude sa sist, under tittelen på kortet"),
            (&["⌘", ","], "Innstillinger"),
            (&["⌘", "klikk"], "Åpner lenken under musa, som er understreket når ⌘ holdes"),
            (&["dra"], "Markerer tekst. Dobbeltklikk tar ordet og trippelklikk linja. Med ⇧ også når programmet bruker musa"),
            (&["⌘", "C"], "Kopierer det som er markert"),
            (&["hjul"], "Ruller i historikken. Det du skriver, tar deg ned igjen"),
        ],
    ),
    (
        "Diff",
        &[
            (&["⌘", "D"], "Diffen til mappa i stedet for terminalen, eller tilbake"),
            (&["c"], "Kommentar på linja, som Claude-en får når du trykker Enter. Dobbeltklikk gjør det samme"),
            (&["⌘", "↓"], "Neovim på linja, i et kort ved siden av. F4 gjør det samme"),
            (&["?"], "Taster i diffen"),
        ],
    ),
    (
        "For agenter",
        &[
            (&["/nerdr"], "Skillen som lar en Claude lese, starte og snakke med de andre. Kopier skill/nerdr fra github.com/nicolayro/nerdr til ~/.claude/skills/"),
            (&["nerdr ny"], "Starter en Claude fra en annen Claude, som står under den når kull er på"),
            (&["nerdr diff"], "Diffen eller en PR i kortet til Claude-en som ba om den"),
        ],
    ),
];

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
            .child(div().flex().flex_none().gap(px(4.0)).w(px(130.0)).children(keys.iter().map(|k| l.key(k))))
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
