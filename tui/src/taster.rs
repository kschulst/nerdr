//! Prefikset og navnene på tastene.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub const PREFIKS_VARIABEL: &str = "NERDR_PREFIKS";

/// Prefikset ditt i nerdr, `C-b` uten `NERDR_PREFIKS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefiks {
    tegn: char,
    ctrl: bool,
    alt: bool,
}

impl Default for Prefiks {
    fn default() -> Prefiks {
        Prefiks { tegn: 'b', ctrl: true, alt: false }
    }
}

impl Prefiks {
    /// Fra `NERDR_PREFIKS`, når den er satt til et prefiks nerdr kan bruke.
    pub fn fra_miljø() -> Option<Prefiks> {
        Prefiks::fra_tmux(&std::env::var(PREFIKS_VARIABEL).ok()?)
    }

    /// Fra navnet tmux bruker, som `C-b`, `M-a` eller `C-Space`.
    pub fn fra_tmux(navn: &str) -> Option<Prefiks> {
        let (mut ctrl, mut alt, mut rest) = (false, false, navn.trim());
        loop {
            if let Some(r) = rest.strip_prefix("C-") {
                (ctrl, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("M-") {
                (alt, rest) = (true, r);
            } else {
                break;
            }
        }
        let tegn = match rest {
            "Space" => ' ',
            _ => {
                let mut tegn = rest.chars();
                let (Some(c), None) = (tegn.next(), tegn.next()) else { return None };
                c
            }
        };
        Some(Prefiks { tegn, ctrl, alt })
    }

    pub fn er(&self, k: &KeyEvent) -> bool {
        let KeyCode::Char(c) = k.code else { return false };
        let samme = if self.ctrl { c.eq_ignore_ascii_case(&self.tegn) } else { c == self.tegn };
        samme
            && k.modifiers.contains(KeyModifiers::CONTROL) == self.ctrl
            && k.modifiers.contains(KeyModifiers::ALT) == self.alt
    }

    pub fn navn(&self) -> String {
        let tegn = if self.tegn == ' ' { "Space".to_string() } else { self.tegn.to_string() };
        format!("{}{}{tegn}", if self.ctrl { "C-" } else { "" }, if self.alt { "M-" } else { "" })
    }
}

/// Navnet på tasten etter prefikset, slik hjelpen og handlingene viser det.
pub fn vis(k: &KeyEvent) -> String {
    let tegn = match k.code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Left => "←".to_string(),
        KeyCode::Up => "↑".to_string(),
        KeyCode::Down => "↓".to_string(),
        KeyCode::Right => "→".to_string(),
        _ => String::new(),
    };
    if k.modifiers.contains(KeyModifiers::CONTROL) { format!("C-{tegn}") } else { tegn }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn prefiks_fra_tmux() {
        let p = Prefiks::fra_tmux("C-a").unwrap();
        assert!(p.er(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert!(!p.er(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)));
        assert_eq!(p.navn(), "C-a");
        assert_eq!(Prefiks::fra_tmux("C-Space").map(|p| p.navn()).as_deref(), Some("C-Space"));
        assert_eq!(Prefiks::fra_tmux("`").map(|p| p.navn()).as_deref(), Some("`"));
        assert_eq!(Prefiks::fra_tmux("F12"), None);
        assert_eq!(Prefiks::default().navn(), "C-b");
    }

    #[test]
    fn tastene_vises_som_i_hjelpen() {
        let tast = |code, m| vis(&KeyEvent::new(code, m));
        assert_eq!(tast(KeyCode::Char('f'), KeyModifiers::NONE), "f");
        assert_eq!(tast(KeyCode::Char(' '), KeyModifiers::NONE), "Space");
        assert_eq!(tast(KeyCode::Char('o'), KeyModifiers::CONTROL), "C-o");
        assert_eq!(tast(KeyCode::Left, KeyModifiers::NONE), "←");
    }
}
