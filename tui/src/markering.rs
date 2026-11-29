//! Tekst du markerer i panen, med musen når panen ikke har slått på mus
//! selv, eller i kopimodus.

use std::io::Write;
use std::ops::Range;
use std::process::{Command, Stdio};
use std::thread;

use nerdr_core_protocol::screen::Row;

/// Linja regnet fra toppen av historikken, og kolonnen. Da står markeringen på
/// teksten når du ruller, og når ny tekst skyver den opp.
pub type Punkt = (i64, u16);

pub struct Markering {
    pub pane: String,
    fra: Punkt,
    til: Punkt,
    /// Knappen er fortsatt nede.
    pub drar: bool,
    /// Hele linjer, som `V` i kopimodus.
    pub hele_linjer: bool,
}

impl Markering {
    pub fn ny(pane: String, punkt: Punkt) -> Markering {
        Markering { pane, fra: punkt, til: punkt, drar: true, hele_linjer: false }
    }

    /// Fra kopimodus, der det ikke er noen knapp å slippe.
    pub fn fra_tastene(pane: String, punkt: Punkt, hele_linjer: bool) -> Markering {
        Markering { pane, fra: punkt, til: punkt, drar: false, hele_linjer }
    }

    pub fn dra(&mut self, punkt: Punkt) {
        self.til = punkt;
    }

    /// Bytter ende, som `o` i vi, og gir den som nå flyttes.
    pub fn snu(&mut self) -> Punkt {
        std::mem::swap(&mut self.fra, &mut self.til);
        self.til
    }

    /// Et klikk uten at musen flyttet seg.
    pub fn tom(&self) -> bool {
        self.fra == self.til
    }

    fn ordnet(&self) -> (Punkt, Punkt) {
        if self.fra <= self.til { (self.fra, self.til) } else { (self.til, self.fra) }
    }

    /// Linjene fra den første til den siste som er markert.
    pub fn linjer(&self) -> std::ops::RangeInclusive<i64> {
        let ((første, _), (siste, _)) = self.ordnet();
        første..=siste
    }

    /// Kolonnene som er markert på `linje`, i en pane som er `bredde` bred.
    pub fn kolonner(&self, linje: i64, bredde: u16) -> Option<Range<u16>> {
        let ((første, fra), (siste, til)) = self.ordnet();
        if linje < første || linje > siste {
            return None;
        }
        let fra = if linje == første && !self.hele_linjer { fra } else { 0 };
        let til = if linje == siste && !self.hele_linjer { til + 1 } else { bredde };
        let til = til.min(bredde);
        (fra < til).then_some(fra..til)
    }

    /// Det som er markert, med radene fra `rad`. Linjer `rad` ikke har, er
    /// utelatt, og tomme linjer først og sist også, så det å dra inn i tomrommet
    /// under teksten ikke gir linjeskift. En rad som er brutt av bredden, hører
    /// sammen med neste, så den får verken linjeskift eller kuttet mellomrom.
    pub fn tekst<'a>(&self, rad: impl Fn(i64) -> Option<&'a Row>, bredde: u16) -> String {
        let mut ut = String::new();
        for linje in self.linjer() {
            let (Some(rad), Some(kolonner)) = (rad(linje), self.kolonner(linje, bredde)) else { continue };
            let ruter = ruter(rad, bredde);
            let tekst: String = kolonner.map(|x| ruter[x as usize].as_str()).collect();
            if rad.wrapped {
                ut.push_str(&tekst);
            } else {
                ut.push_str(tekst.trim_end());
                ut.push('\n');
            }
        }
        ut.trim_matches('\n').to_string()
    }
}

/// Kolonnene fram til siste tegn som ikke er mellomrom. Bare de vises som
/// markert, fordi det er bare de som kopieres.
pub fn innhold(rad: &Row) -> u16 {
    let (mut kolonne, mut slutt) = (0usize, 0usize);
    for run in &rad.runs {
        for celle in celler(&run.text, run.cluster) {
            kolonne += run.width as usize;
            if !celle.trim().is_empty() {
                slutt = kolonne;
            }
        }
    }
    slutt as u16
}

/// Cellene i en run: ett tegn hver, eller hele teksten når den er ett cluster.
pub fn celler(tekst: &str, cluster: bool) -> Vec<&str> {
    match cluster {
        true => vec![tekst],
        false => tekst.char_indices().map(|(i, c)| &tekst[i..i + c.len_utf8()]).collect(),
    }
}

/// Tegnet i hver kolonne. Kolonnen etter en bred celle er tom, og kolonnene
/// etter siste celle er mellomrom.
pub fn ruter(rad: &Row, bredde: u16) -> Vec<String> {
    let mut ut: Vec<String> = Vec::with_capacity(bredde as usize);
    'rad: for run in &rad.runs {
        for celle in celler(&run.text, run.cluster) {
            if ut.len() + run.width as usize > bredde as usize {
                break 'rad;
            }
            ut.push(celle.to_string());
            ut.extend((1..run.width).map(|_| String::new()));
        }
    }
    ut.resize(bredde as usize, " ".to_string());
    ut
}

/// Til utklippstavla med det første programmet som finnes. Gir `false` når
/// ingen av dem finnes.
pub fn kopier(tekst: &str) -> bool {
    let programmer: [(&str, &[&str]); 4] = [
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (program, args) in programmer {
        let Ok(mut barn) =
            Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        else {
            continue;
        };
        if let Some(mut inn) = barn.stdin.take() {
            let _ = inn.write_all(tekst.as_bytes());
        }
        // xclip og wl-copy blir værende til noen andre kopierer.
        thread::spawn(move || barn.wait());
        return true;
    }
    false
}

#[cfg(test)]
mod tester {
    use super::*;
    use crate::tester::rader as bilde;

    /// Radene i `b` med linjenummer fra `topp`.
    fn fra<'a>(b: &'a [Row], topp: i64) -> impl Fn(i64) -> Option<&'a Row> {
        move |linje| b.get(usize::try_from(linje - topp).ok()?)
    }

    #[test]
    fn kolonnene_på_første_midterste_og_siste_linje() {
        let mut m = Markering::ny("%1".into(), (5, 3));
        m.dra((7, 2));
        assert_eq!(m.kolonner(4, 10), None);
        assert_eq!(m.kolonner(5, 10), Some(3..10));
        assert_eq!(m.kolonner(6, 10), Some(0..10));
        assert_eq!(m.kolonner(7, 10), Some(0..3));
        assert_eq!(m.kolonner(8, 10), None);
    }

    #[test]
    fn baklengs_er_det_samme_som_forlengs() {
        let mut m = Markering::ny("%1".into(), (7, 2));
        m.dra((5, 3));
        assert_eq!(m.kolonner(5, 10), Some(3..10));
        assert_eq!(m.kolonner(7, 10), Some(0..3));
        let mut m = Markering::ny("%1".into(), (5, 6));
        m.dra((5, 2));
        assert_eq!(m.kolonner(5, 10), Some(2..7));
    }

    #[test]
    fn teksten_uten_mellomrom_på_slutten() {
        let mut m = Markering::ny("%1".into(), (11, 2));
        m.dra((12, 4));
        let b = bilde(&["først", "en fet linje   ", "andre linje"]);
        assert_eq!(m.tekst(fra(&b, 10), 20), " fet linje\nandre");
    }

    #[test]
    fn brede_tegn_kopieres_én_gang() {
        let mut m = Markering::ny("%1".into(), (0, 0));
        m.dra((0, 7));
        let b = bilde(&["中文 rød"]);
        assert_eq!(m.tekst(fra(&b, 0), 20), "中文 rød");
    }

    #[test]
    fn tomme_linjer_først_og_sist_utelates_men_ikke_innrykket() {
        let mut m = Markering::ny("%1".into(), (0, 0));
        m.dra((4, 9));
        let b = bilde(&["", "  innrykk", "", "neste", "     "]);
        assert_eq!(m.tekst(fra(&b, 0), 10), "  innrykk\n\nneste");
    }

    #[test]
    fn hele_linjer_fra_første_til_siste_kolonne() {
        let mut m = Markering::fra_tastene("%1".into(), (1, 4), true);
        m.dra((2, 1));
        assert_eq!(m.kolonner(1, 10), Some(0..10));
        assert_eq!(m.kolonner(2, 10), Some(0..10));
        let b = bilde(&["", "en linje", "to"]);
        assert_eq!(m.tekst(fra(&b, 0), 10), "en linje\nto");
    }

    #[test]
    fn snu_bytter_ende_uten_å_endre_markeringen() {
        let mut m = Markering::fra_tastene("%1".into(), (1, 4), false);
        m.dra((3, 2));
        assert_eq!(m.snu(), (1, 4));
        assert_eq!(m.kolonner(1, 10), Some(4..10));
    }

    #[test]
    fn innholdet_slutter_ved_siste_tegn() {
        assert_eq!(innhold(&bilde(&["~$ %      [main]   "])[0]), 16);
        assert_eq!(innhold(&bilde(&["中文  "])[0]), 4);
        assert_eq!(innhold(&bilde(&["    "])[0]), 0);
    }

    #[test]
    fn linjer_utenfor_bildet_utelates() {
        let mut m = Markering::ny("%1".into(), (-1, 0));
        m.dra((0, 2));
        let b = bilde(&["abc"]);
        assert_eq!(m.tekst(fra(&b, 0), 10), "abc");
    }

    #[test]
    fn markeringen_går_over_grensen_mellom_historikk_og_skjerm() {
        // Linje 3 og 4 er historikk, 5 og 6 står på skjermen.
        let historikk = bilde(&["tre", "fire"]);
        let skjerm = bilde(&["fem", "seks"]);
        let rad = |l: i64| match l {
            3..=4 => historikk.get((l - 3) as usize),
            5..=6 => skjerm.get((l - 5) as usize),
            _ => None,
        };
        let mut m = Markering::ny("%1".into(), (4, 1));
        m.dra((5, 1));
        assert_eq!(m.tekst(rad, 10), "ire\nfe");
    }

    #[test]
    fn rader_brutt_av_bredden_er_én_linje_i_kopien() {
        let mut b = bilde(&["en lang set", "ning", "ny linje"]);
        b[0].wrapped = true;
        let mut m = Markering::ny("%1".into(), (0, 0));
        m.dra((2, 7));
        assert_eq!(m.tekst(fra(&b, 0), 11), "en lang setning\nny linje");
    }

    #[test]
    fn mellomrom_på_slutten_av_en_brutt_rad_er_en_del_av_teksten() {
        let mut b = bilde(&["ord  ", "mer"]);
        b[0].wrapped = true;
        let mut m = Markering::ny("%1".into(), (0, 0));
        m.dra((1, 2));
        assert_eq!(m.tekst(fra(&b, 0), 5), "ord  mer");
    }
}
