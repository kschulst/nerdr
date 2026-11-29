//! Bredden på lista og utseendet i en fil som overlever omstart.

use std::path::PathBuf;
use std::{env, fs, io};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Innstillinger {
    /// Bredden og om lista er en stripe.
    pub liste: Option<(u16, bool)>,
    /// Teksten fra `Utseende::tekst`.
    pub utseende: Option<String>,
}

impl Innstillinger {
    /// Linjer nerdr ikke kjenner, og verdier som ikke kan leses, hoppes over.
    pub fn les(tekst: &str) -> Innstillinger {
        let mut ut = Innstillinger::default();
        for linje in tekst.lines() {
            match linje.split_once('=') {
                Some(("liste", verdi)) => {
                    let mut ord = verdi.split_whitespace();
                    if let Some(bredde) = ord.next().and_then(|b| b.parse().ok()) {
                        ut.liste = Some((bredde, ord.next() == Some("stripe")));
                    }
                }
                Some(("utseende", verdi)) => ut.utseende = Some(verdi.trim().to_string()),
                _ => {}
            }
        }
        ut
    }

    pub fn tekst(&self) -> String {
        let mut ut = String::new();
        if let Some((bredde, stripe)) = self.liste {
            ut += &format!("liste={bredde}{}\n", if stripe { " stripe" } else { "" });
        }
        if let Some(utseende) = &self.utseende {
            ut += &format!("utseende={utseende}\n");
        }
        ut
    }
}

/// En relativ `XDG_DATA_HOME` er ugyldig etter spesifikasjonen.
pub fn sti() -> Option<PathBuf> {
    sti_i(env::var_os("XDG_DATA_HOME"), env::var_os("HOME"))
}

fn sti_i(xdg: Option<std::ffi::OsString>, hjem: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let data = xdg.map(PathBuf::from).filter(|p| p.is_absolute());
    let data = data.or_else(|| hjem.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("nerdr/innstillinger"))
}

/// Fila som mangler eller ikke kan leses, gir standardverdiene.
pub fn hent(sti: &std::path::Path) -> Innstillinger {
    fs::read_to_string(sti).map(|t| Innstillinger::les(&t)).unwrap_or_default()
}

/// Skrives til en midlertidig fil først, så en nerdr som starter midt i
/// skrivingen ikke leser en halv fil.
pub fn lagre(sti: &std::path::Path, innstillinger: &Innstillinger) -> io::Result<()> {
    if let Some(mappe) = sti.parent() {
        fs::create_dir_all(mappe)?;
    }
    let midlertidig = sti.with_extension("ny");
    fs::write(&midlertidig, innstillinger.tekst())?;
    fs::rename(&midlertidig, sti)
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn å_skrive_og_lese_går_fram_og_tilbake() {
        let i = Innstillinger { liste: Some((46, true)), utseende: Some("paner=bokser plass=minimal".into()) };
        assert_eq!(Innstillinger::les(&i.tekst()), i);
        let uten_stripe = Innstillinger { liste: Some((32, false)), utseende: None };
        assert_eq!(Innstillinger::les(&uten_stripe.tekst()), uten_stripe);
    }

    #[test]
    fn ukjente_og_ulesbare_linjer_hoppes_over() {
        let i = Innstillinger::les("fremtid=1\nliste=bred\nsøppel\nutseende=paner=bokser\nliste=40\n");
        assert_eq!(i, Innstillinger { liste: Some((40, false)), utseende: Some("paner=bokser".into()) });
    }

    #[test]
    fn en_fil_som_mangler_gir_standardverdiene() {
        let mappe = std::env::temp_dir().join(format!("nerdr-innst-{}", std::process::id()));
        assert_eq!(hent(&mappe.join("finnes-ikke")), Innstillinger::default());
    }

    #[test]
    fn lagring_lager_mappa_og_kan_leses_igjen() {
        let mappe = std::env::temp_dir().join(format!("nerdr-innst-lagre-{}", std::process::id()));
        let sti = mappe.join("nerdr/innstillinger");
        let i = Innstillinger { liste: Some((50, false)), utseende: Some("orden=nerdr".into()) };
        lagre(&sti, &i).unwrap();
        assert_eq!(hent(&sti), i);
        fs::remove_dir_all(&mappe).unwrap();
    }

    #[test]
    fn stien_følger_xdg_data_home_og_ellers_hjem() {
        assert_eq!(sti_i(Some("/data".into()), Some("/h".into())), Some("/data/nerdr/innstillinger".into()));
        assert_eq!(sti_i(Some("relativ".into()), Some("/h".into())), Some("/h/.local/share/nerdr/innstillinger".into()));
        assert_eq!(sti_i(None, None), None);
    }
}
