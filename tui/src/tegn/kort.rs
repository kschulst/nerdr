//! Kortene i lista og overskriftene over gruppene, etter utseendet. Et kort er
//! linjer med tekstbiter, så høyden er kjent før det tegnes, og et klikk kan
//! treffe riktig kort.

use nerdr_kjerne::merke::{Gruppe, Merke};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Style};

use super::{GRØNN, GRØNN_RGB, ORANSJE, ORANSJE_RGB, STERK, SVAK, VANLIG, bryt, kutt, kutt_foran, tonet};
use crate::palett::Rgb;
use crate::grupper::{self, Overskrift, Rad, glyf};
use crate::utseende::{Kortdesign, Utseende};
use std::ops::Range;

/// Uten glyf foran starter teksten etter pekeren og et mellomrom.
const INNRYKK: u16 = 2;
/// Teksten etter glyfen i minimal. Glyfene har tvetydig bredde i Unicode, og
/// mange fonter tegner dem over to kolonner.
const ETTER_GLYF: u16 = INNRYKK + 3;
/// Tonen av køens farge i rammer og streker.
const TONE: f32 = 0.5;
/// Navnet etter trekanten, med to kolonner mellom, fordi mange fonter tegner
/// trekanten over to.
const ETTER_PIL: u16 = 4;

pub struct Info {
    pub merke: Merke,
    pub oppgave: Option<String>,
    /// Navnet på sesjonen, som er tittelen når det ikke er noen oppgave.
    pub navn: String,
    /// Repoet eller mappa, i toppkanten over oppgaven.
    pub sted: String,
    pub branch: Option<String>,
    /// Hvor lenge den har ventet eller jobbet.
    pub tid: Option<String>,
    /// Lista er gruppert etter mappe, så repoet står i overskriften.
    pub sted_over: bool,
    /// Under branchen, når Claude-en ikke jobber i mappa til prosjektet.
    pub undermappe: Option<String>,
}

pub struct Bit {
    pub x: u16,
    pub tekst: String,
    pub stil: Style,
}

pub type Kortlinje = Vec<Bit>;

/// Tekstbitene på en side av en kant.
type Kanttekst = Vec<(String, Style)>;

fn bit(x: u16, tekst: impl Into<String>, stil: Style) -> Bit {
    Bit { x, tekst: tekst.into(), stil }
}

fn bredde(tekst: &str) -> u16 {
    tekst.chars().count() as u16
}

fn peker(valgt: bool) -> Bit {
    bit(0, if valgt { "▎" } else { " " }, VANLIG)
}

/// Med aktivitet er streken under toppen av lista skillet.
pub fn ordne(rader: Vec<Rad<'_>>) -> Vec<Rad<'_>> {
    rader.into_iter().filter(|r| *r != Rad::Overskrift(Overskrift::Alle)).collect()
}

/// Den første overskriften har streken under toppen av agentlista over seg,
/// og trenger ingen egen. De andre har navnet under streken.
pub fn overskrift_høyde(først: bool, stripe: bool) -> u16 {
    1 + (!først && !stripe) as u16
}

/// Overskriften over en gruppe, med første rad på `topp`, der `bredde` er
/// agentlista uten skillelinja. Gir raden der streken går til skillelinja.
pub fn overskrift(buf: &mut Buffer, topp: i32, vis: &Range<u16>, bredde: u16, o: &Overskrift, først: bool, stripe: bool) -> Option<u16> {
    let b = bredde as usize;
    let rad = |i: i32| u16::try_from(topp + i).ok().filter(|y| vis.contains(y));
    let strek = rad(0).filter(|_| !først);
    if let Some(y) = strek {
        buf.set_stringn(0, y, "─".repeat(b), b, SVAK);
    }
    if let Some(y) = rad(!først as i32).filter(|_| !stripe) {
        buf.set_stringn(1, y, o.tittel().to_lowercase(), b, SVAK);
    }
    strek
}

/// Prosjektet på en rad for seg. Tegnet til hver Claude i `merker` står til
/// høyre, som når prosjektet er brettet sammen.
pub fn prosjektrad(navn: &str, merker: &[Merke], bredde: u16, brettet: bool, valgt: bool) -> Kortlinje {
    let slutt = bredde.saturating_sub(2);
    let start = slutt.saturating_sub(merker.len() as u16 * 3);
    let pil = if brettet { "▸" } else { "▾" };
    let pil_x = 2;
    let navn_x = ETTER_PIL + 1;
    let plass = start.saturating_sub(navn_x + 1) as usize;
    let navn = kutt(grupper::navn(navn), plass);
    let etter_navn = navn_x + self::bredde(&navn) + 1;
    let til = if merker.is_empty() { bredde } else { start };
    let foran = if valgt { peker(true) } else { bit(0, "─", SVAK) };
    let mut l = vec![foran, bit(pil_x, pil, SVAK), bit(navn_x, navn, STERK)];
    l.push(bit(etter_navn, "─".repeat(til.saturating_sub(etter_navn) as usize), SVAK));
    for (n, merke) in merker.iter().enumerate() {
        l.push(bit(start + 1 + n as u16 * 3, glyf(*merke), glyfstil(*merke)));
    }
    l
}

/// Et brettet prosjekt på stripa: tegnet til den som haster mest.
pub fn brettet_stripe(merker: &[Merke], valgt: bool) -> Kortlinje {
    let haster = merker.iter().copied().min_by_key(|m| (m.gruppe(), *m != Merke::Spør)).unwrap_or(Merke::Sett);
    vec![peker(valgt), bit(1, glyf(haster), stripestil(haster))]
}

/// Linjene i kortet, der `bredde` er lista uten skillelinja. Minimal er én
/// linje uten boks.
pub fn kort(u: Utseende, i: &Info, bredde: u16, valgt: bool, stripe: bool) -> Vec<Kortlinje> {
    if stripe {
        return vec![vec![peker(valgt), bit(1, glyf(i.merke), stripestil(i.merke))]];
    }
    // Teksten går fram til en kolonne før skillelinja.
    let slutt = bredde.saturating_sub(1);
    match u.kortdesign {
        Kortdesign::Minimal => linje(i, slutt, valgt),
        Kortdesign::Vanlig => boks(u, i, slutt, valgt),
    }
}

/// Fargen til tilstanden, og den samme i RGB til tonene. De ledige har ingen.
fn rgb(merke: Merke) -> Option<(Color, Rgb)> {
    match merke.gruppe() {
        Gruppe::Venter => Some((ORANSJE, ORANSJE_RGB)),
        Gruppe::Jobber => Some((GRØNN, GRØNN_RGB)),
        Gruppe::Ferdig => None,
    }
}

fn farge(merke: Merke) -> Color {
    rgb(merke).map_or(Color::Reset, |(c, _)| c)
}

fn tone(merke: Merke) -> Option<Color> {
    rgb(merke).and_then(|(_, r)| tonet(Some(r), TONE))
}

pub fn glyfstil(merke: Merke) -> Style {
    match merke.gruppe() {
        Gruppe::Ferdig => SVAK,
        _ => Style::new().fg(farge(merke)),
    }
}

/// På stripa er tegnene alt som står, så de ledige er ikke dempet.
fn stripestil(merke: Merke) -> Style {
    Style::new().fg(farge(merke))
}

/// Prosjektet i toppkanten. Uten oppgave er sesjonen tittelen, og gruppert
/// etter mappe står prosjektet i overskriften.
fn prosjekt(i: &Info) -> Option<String> {
    (!i.sted_over && i.oppgave.is_some()).then_some(i.sted.clone())
}

fn tittel_på(i: &Info) -> &str {
    i.oppgave.as_deref().unwrap_or(&i.navn)
}

/// Glyfen, tittelen og tiden på én linje.
fn linje(i: &Info, slutt: u16, valgt: bool) -> Vec<Kortlinje> {
    let tid = i.tid.as_deref();
    let plass = (slutt.saturating_sub(ETTER_GLYF) as usize).saturating_sub(tid.map_or(0, |t| t.chars().count() + 2));
    // På én linje vises mest av tittelen når den kuttes midt i et ord.
    let mut ut = vec![peker(valgt), bit(INNRYKK, glyf(i.merke), glyfstil(i.merke)), bit(ETTER_GLYF, kutt(tittel_på(i), plass), VANLIG)];
    if let Some(tid) = tid {
        ut.push(bit(slutt.saturating_sub(bredde(tid)), tid, glyfstil(i.merke)));
    }
    vec![ut]
}

/// Rammen har en tone av køens farge, og den valgte får hele
/// fargen.
fn rammestil(merke: Merke, valgt: bool) -> Style {
    match (valgt, tone(merke)) {
        (true, Some(_)) => Style::new().fg(farge(merke)),
        (false, Some(tone)) => Style::new().fg(tone),
        (true, _) => VANLIG,
        _ => SVAK,
    }
}

/// Prosjektet og glyfen i toppkanten med tiden til høyre, tittelen inni og
/// branchen under.
fn boks(u: Utseende, i: &Info, b: u16, valgt: bool) -> Vec<Kortlinje> {
    let ramme = rammestil(i.merke, valgt);
    let indre = b.saturating_sub(2 * INNRYKK) as usize;
    let glyf = (glyf(i.merke).to_string(), glyfstil(i.merke));
    let tid = i.tid.clone().map(|t| (t, glyfstil(i.merke)));
    // To mellomrom, så glyfen ikke treffer prosjektet når fonten tegner den
    // over to kolonner.
    let venstre: Kanttekst = [glyf].into_iter().chain(prosjekt(i).map(|p| (format!("  {p}"), STERK))).collect();
    let høyre: Kanttekst = tid.into_iter().collect();
    let mut inni: Vec<(String, Style)> = match u.tittel {
        // På én linje vises mest av tittelen når den kuttes midt i et ord.
        1 => vec![kutt(tittel_på(i), indre)],
        n => bryt(tittel_på(i), indre, indre, n),
    }
    .into_iter()
    .map(|l| (l, if valgt { STERK } else { VANLIG }))
    .collect();
    match (i.merke == Merke::Starter, &i.branch) {
        (true, _) => inni.push(("starter …".to_string(), SVAK)),
        (false, Some(b)) => inni.push((kutt(b, indre), SVAK)),
        (false, None) => {}
    }
    if let Some(mappe) = &i.undermappe {
        inni.push((kutt_foran(mappe, indre), SVAK));
    }
    let mut ut = vec![kantlinje(b, ("╭", "╮"), venstre, høyre, ramme)];
    for (tekst, stil) in inni {
        ut.push(vec![bit(0, "│", ramme), bit(INNRYKK, tekst, stil), bit(b.saturating_sub(1), "│", ramme)]);
    }
    ut.push(kantlinje(b, ("╰", "╯"), Vec::new(), Vec::new(), ramme));
    ut
}

/// Øverste eller nederste kant i en boks `b` bred, med tekst til venstre og
/// høyre i streken.
fn kantlinje(b: u16, (v, h): (&str, &str), venstre: Vec<(String, Style)>, høyre: Vec<(String, Style)>, ramme: Style) -> Kortlinje {
    let mut l = vec![bit(0, format!("{v}─"), ramme)];
    let mut x = 2;
    let høyre_bredde = if høyre.is_empty() { 0 } else { høyre.iter().map(|(t, _)| bredde(t)).sum::<u16>() + 2 };
    let slutt = b.saturating_sub(2 + høyre_bredde);
    let med_luft = |l: &mut Kortlinje, x: &mut u16, biter: Vec<(String, Style)>, plass: Option<u16>| {
        l.push(bit(*x, " ", ramme));
        *x += 1;
        for (t, s) in biter {
            let t = match plass {
                Some(slutt) => kutt(&t, slutt.saturating_sub(*x + 1) as usize),
                None => t,
            };
            let w = bredde(&t);
            l.push(bit(*x, t, s));
            *x += w;
        }
        l.push(bit(*x, " ", ramme));
        *x += 1;
    };
    if !venstre.is_empty() {
        med_luft(&mut l, &mut x, venstre, Some(slutt));
    }
    if slutt > x {
        l.push(bit(x, "─".repeat((slutt - x) as usize), ramme));
        x = slutt;
    }
    if !høyre.is_empty() {
        med_luft(&mut l, &mut x, høyre, None);
    }
    l.push(bit(x, format!("─{h}"), ramme));
    l
}

#[cfg(test)]
mod tester {
    use super::*;
    use crate::bokser::Rammer;

    fn info(oppgave: Option<&str>, branch: Option<&str>) -> Info {
        Info {
            merke: Merke::Jobber,
            oppgave: oppgave.map(str::to_string),
            navn: "nerdr".into(),
            sted: "nerdr".into(),
            branch: branch.map(str::to_string),
            tid: Some("3m".into()),
            sted_over: false,
            undermappe: None,
        }
    }

    /// Bitene lagt over hverandre, slik de tegnes.
    fn tekst(linje: &Kortlinje) -> String {
        let mut ut: Vec<char> = Vec::new();
        for bit in linje {
            for (i, c) in bit.tekst.chars().enumerate() {
                let x = bit.x as usize + i;
                if ut.len() <= x {
                    ut.resize(x + 1, ' ');
                }
                ut[x] = c;
            }
        }
        ut.into_iter().collect::<String>().trim_end().to_string()
    }

    fn linjer(u: Utseende, i: &Info, bredde: u16) -> Vec<String> {
        kort(u, i, bredde, false, false).iter().map(tekst).collect()
    }

    #[test]
    fn minimal_er_glyfen_tittelen_og_tiden_på_én_linje() {
        let u = Utseende { kortdesign: Kortdesign::Minimal, ..Utseende::ny(Rammer::Linjer) };
        assert_eq!(linjer(u, &info(Some("Fiks testene"), Some("main")), 30), ["  ◐  Fiks testene          3m"]);
    }

    #[test]
    fn glyfen_og_prosjektet_i_toppkanten_og_branchen_under() {
        let u = Utseende::ny(Rammer::Linjer);
        assert_eq!(
            linjer(u, &info(Some("Fiks testene"), Some("main")), 24),
            ["╭─ ◐  nerdr ───── 3m ─╮", "│ Fiks testene        │", "│ main                │", "╰─────────────────────╯"]
        );
    }

    #[test]
    fn uten_branch() {
        let u = Utseende::ny(Rammer::Linjer);
        assert_eq!(linjer(u, &info(Some("Fiks testene"), None), 24), ["╭─ ◐  nerdr ───── 3m ─╮", "│ Fiks testene        │", "╰─────────────────────╯"]);
    }

    #[test]
    fn uten_oppgave_er_sesjonen_tittelen_og_toppkanten_uten_prosjekt() {
        let i = Info { navn: "min-sesjon".into(), ..info(None, Some("main")) };
        let u = Utseende::ny(Rammer::Linjer);
        assert_eq!(linjer(u, &i, 24), ["╭─ ◐ ──────────── 3m ─╮", "│ min-sesjon          │", "│ main                │", "╰─────────────────────╯"]);
    }

    #[test]
    fn en_som_starter_viser_tittelen_programmet_har_satt() {
        let i = Info { merke: Merke::Starter, tid: None, ..info(Some("Fiks testene"), None) };
        let u = Utseende::ny(Rammer::Linjer);
        assert_eq!(linjer(u, &i, 24), ["╭─ ◌  nerdr ──────────╮", "│ Fiks testene        │", "│ starter …           │", "╰─────────────────────╯"]);
    }

    #[test]
    fn tittelen_på_så_mange_linjer_som_valgt() {
        let i = info(Some("Fiks testene som feiler i CI"), None);
        let u = Utseende::ny(Rammer::Linjer);
        assert_eq!(linjer(u, &i, 20)[1], "│ Fiks testene s… │");
        assert_eq!(linjer(Utseende { tittel: 2, ..u }, &i, 20)[1..3], ["│ Fiks testene    │", "│ som feiler i CI │"]);
    }
}
