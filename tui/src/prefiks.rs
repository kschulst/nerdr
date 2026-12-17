//! Prefikset i TUI-et. Kopiert fra `nerdr-kjerne`, som slettes. `nerdr --help`
//! og `nerdr forklar` leser `NERDR_PREFIKS` selv til 11.

pub const PREFIKS_VARIABEL: &str = "NERDR_PREFIKS";

/// Prefikset ditt i nerdr, `C-b` uten `NERDR_PREFIKS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefiks {
    pub tegn: char,
    pub ctrl: bool,
    pub alt: bool,
}

impl Default for Prefiks {
    fn default() -> Prefiks {
        Prefiks { tegn: 'b', ctrl: true, alt: false }
    }
}

impl Prefiks {
    /// Fra `NERDR_PREFIKS`, når den er satt til et prefiks nerdr kan bruke.
    pub fn fra_miljø() -> Option<Prefiks> {
        Prefiks::fra_navn(&std::env::var(PREFIKS_VARIABEL).ok()?)
    }

    /// Fra navnet tmux bruker, som `C-b`, `M-a` eller `C-Space`.
    pub fn fra_navn(navn: &str) -> Option<Prefiks> {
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

    pub fn navn(&self) -> String {
        let tegn = if self.tegn == ' ' { "Space".to_string() } else { self.tegn.to_string() };
        format!("{}{}{tegn}", if self.ctrl { "C-" } else { "" }, if self.alt { "M-" } else { "" })
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn prefiks_fra_navn() {
        assert_eq!(Prefiks::fra_navn("C-a"), Some(Prefiks { tegn: 'a', ctrl: true, alt: false }));
        assert_eq!(Prefiks::fra_navn("C-a").map(|p| p.navn()).as_deref(), Some("C-a"));
        assert_eq!(Prefiks::fra_navn("C-Space").map(|p| p.navn()).as_deref(), Some("C-Space"));
        assert_eq!(Prefiks::fra_navn("`").map(|p| p.navn()).as_deref(), Some("`"));
        assert_eq!(Prefiks::fra_navn("F12"), None);
        assert_eq!(Prefiks::default().navn(), "C-b");
    }
}
