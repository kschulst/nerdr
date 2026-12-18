//! Det `?` viser. `nerdr --help` står i `cli/`.

use ratatui::crossterm::event::KeyCode;

/// Tastene etter prefikset, som de er i nerdr, og hva de gjør.
pub type Tast = (&'static [KeyCode], &'static str);

/// Det du trenger først, i `?`. Resten står i handlingene bak `:`.
pub const OVERSIKT: [(&str, &[Tast]); 2] = [
    (
        "Sesjoner",
        &[
            (&[KeyCode::Char('f')], "ny sesjon"),
            (&[KeyCode::Char('r')], "hent samtale"),
            (&[KeyCode::Char('('), KeyCode::Char(')')], "forrige og neste"),
            (&[KeyCode::Char('w')], "tilbake til agentlista"),
        ],
    ),
    (
        "Faner",
        &[
            (&[KeyCode::Char('c')], "ny fane med skall"),
            (&[KeyCode::Char('n'), KeyCode::Char('p')], "neste og forrige"),
            (&[KeyCode::Char('&')], "stopp fanen"),
        ],
    ),
];

/// Branchen bygget er fra, når det ikke er main.
fn branch() -> Option<&'static str> {
    Some(env!("NERDR_BRANCH")).filter(|b| !b.is_empty())
}

pub fn versjon() -> String {
    match branch() {
        None => env!("CARGO_PKG_VERSION").into(),
        Some(branch) => format!("{} {branch}", env!("CARGO_PKG_VERSION")),
    }
}
