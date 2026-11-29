//! Radene over skjermen, hentet fra kjernen med `terminal.scrollback`. Hver rad
//! beholder nummeret sitt mens ny tekst kommer, så rullingen og markeringen
//! står på samme tekst.

use std::collections::BTreeMap;
use std::ops::Range;

use nerdr_core_protocol::screen::{MAX_SCROLLBACK_ROWS, Row, ScrollbackResult};

/// Over dette beholdes bare det siste svaret, så en lang økt ikke vokser uten grense.
const MAKS_RADER: usize = 5000;

#[derive(Default)]
pub struct Historikk {
    /// Eldste rad kjernen har, fra siste svar. 0 før det første.
    pub start: u64,
    rader: BTreeMap<u64, Row>,
    /// Det nerdr har spurt om og ikke fått svar på, så hjulet ikke gir ett kall per hakk.
    bestilt: Option<Range<u64>>,
}

impl Historikk {
    pub fn rad(&self, linje: i64) -> Option<&Row> {
        self.rader.get(&u64::try_from(linje).ok()?)
    }

    pub fn ta_imot(&mut self, svar: ScrollbackResult) {
        self.start = svar.start;
        self.bestilt = None;
        if self.rader.len() + svar.rows.len() > MAKS_RADER {
            self.rader.clear();
        }
        self.rader.extend((svar.from..).zip(svar.rows));
        // Kjernen har droppet de eldste, så de kan ikke vises lenger.
        self.rader = self.rader.split_off(&self.start);
    }

    /// Kallet som trengs for å ha linjene `synlig` når skjermen begynner på
    /// linje `top`, som `(from, count)`. `ekstra` rader på hver side hentes med.
    pub fn bestill(&mut self, synlig: Range<i64>, top: u64, ekstra: u16) -> Option<(u64, u32)> {
        let start = i64::try_from(self.start).unwrap_or(i64::MAX);
        let slutt = i64::try_from(top).unwrap_or(i64::MAX);
        let trengs = synlig.start.max(start)..synlig.end.min(slutt);
        if trengs.clone().all(|l| self.rader.contains_key(&(l as u64))) {
            return None;
        }
        let side = i64::from(ekstra);
        let fra = (synlig.start - side).max(start);
        let til = (synlig.end + side).min(slutt);
        let (fra, til) = (u64::try_from(fra).ok()?, u64::try_from(til).ok()?);
        let antall = til.checked_sub(fra)?.min(u64::from(MAX_SCROLLBACK_ROWS));
        let bestilling = fra..fra + antall;
        let dekket = |r: &Range<u64>| r.start <= trengs.start.max(0) as u64 && trengs.end.max(0) as u64 <= r.end;
        if self.bestilt.as_ref().is_some_and(dekket) {
            return None;
        }
        self.bestilt = Some(bestilling);
        Some((fra, antall as u32))
    }
}

/// Nummeret på øverste rad i boksen når visningen er rullet `rull` rader opp.
/// `første_rad` er radene av skjermen som ikke får plass over boksen.
pub fn topplinje(top: u64, første_rad: usize, rull: u32) -> i64 {
    top as i64 + første_rad as i64 - i64::from(rull)
}

/// Radene du kan rulle opp: de i historikken, og de av skjermen boksen ikke har
/// plass til.
pub fn historie(top: u64, start: u64, første_rad: usize) -> u32 {
    u32::try_from(top.saturating_sub(start) + første_rad as u64).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tester {
    use super::*;
    use crate::tester::rader;

    fn svar(from: u64, start: u64, end: u64, antall: usize) -> ScrollbackResult {
        let tekster: Vec<String> = (0..antall).map(|i| format!("rad {}", from + i as u64)).collect();
        let tekster: Vec<&str> = tekster.iter().map(String::as_str).collect();
        ScrollbackResult { from, rows: rader(&tekster), start, end }
    }

    #[test]
    fn topplinjen_følger_skjermen_og_rullingen() {
        assert_eq!(topplinje(100, 0, 0), 100);
        assert_eq!(topplinje(100, 0, 30), 70);
        assert_eq!(topplinje(100, 8, 0), 108);
        assert_eq!(topplinje(5, 0, 10), -5, "rullet forbi starten, som historie() hindrer");
    }

    #[test]
    fn historien_er_radene_over_skjermen_og_de_boksen_ikke_har_plass_til() {
        assert_eq!(historie(100, 40, 0), 60);
        assert_eq!(historie(100, 40, 8), 68);
        assert_eq!(historie(0, 0, 0), 0);
        assert_eq!(historie(10, 50, 0), 0, "start over top gir ingen historikk");
    }

    #[test]
    fn et_svar_gir_radene_med_nummeret_kjernen_sa() {
        let mut h = Historikk::default();
        h.ta_imot(svar(10, 4, 100, 3));
        assert_eq!(h.start, 4);
        assert_eq!(h.rad(10).map(|r| r.runs[0].text.as_str()), Some("rad 10"));
        assert!(h.rad(9).is_none() && h.rad(13).is_none());
        assert!(h.rad(-1).is_none());
    }

    #[test]
    fn rader_kjernen_har_droppet_forsvinner() {
        let mut h = Historikk::default();
        h.ta_imot(svar(0, 0, 100, 5));
        h.ta_imot(svar(5, 3, 100, 2));
        assert!(h.rad(2).is_none() && h.rad(3).is_some());
    }

    #[test]
    fn det_som_vises_og_er_hentet_gir_ingen_bestilling() {
        let mut h = Historikk::default();
        h.ta_imot(svar(40, 0, 100, 40));
        assert_eq!(h.bestill(50..60, 100, 10), None);
    }

    #[test]
    fn det_som_mangler_bestilles_med_en_side_på_hver_side() {
        let mut h = Historikk::default();
        assert_eq!(h.bestill(50..60, 100, 10), Some((40, 30)));
    }

    #[test]
    fn samme_bestilling_sendes_ikke_to_ganger_før_svaret_er_kommet() {
        let mut h = Historikk::default();
        assert!(h.bestill(50..60, 100, 10).is_some());
        assert_eq!(h.bestill(50..60, 100, 10), None);
        assert_eq!(h.bestill(51..61, 100, 10), None, "dekket av den som er sendt");
        assert!(h.bestill(20..30, 100, 10).is_some());
    }

    #[test]
    fn bestillingen_går_ikke_under_start_eller_over_top_og_ikke_over_grensen() {
        let mut h = Historikk::default();
        h.ta_imot(svar(500, 500, 600, 0));
        assert_eq!(h.bestill(500..510, 600, 10), Some((500, 20)));
        let mut h = Historikk::default();
        assert_eq!(h.bestill(90..100, 100, 10), Some((80, 20)), "skjermen begynner ved 100");
        let mut h = Historikk::default();
        let (_, antall) = h.bestill(2000..2400, 9000, 400).unwrap();
        assert_eq!(antall, MAX_SCROLLBACK_ROWS);
    }

    #[test]
    fn en_visning_som_bare_er_skjerm_trenger_ingenting() {
        let mut h = Historikk::default();
        assert_eq!(h.bestill(100..138, 100, 38), None);
    }

    #[test]
    fn over_grensen_beholdes_bare_det_siste_svaret() {
        let mut h = Historikk::default();
        h.ta_imot(svar(0, 0, 9000, 1000));
        h.ta_imot(svar(1000, 0, 9000, 1000));
        h.ta_imot(svar(2000, 0, 9000, 1000));
        h.ta_imot(svar(3000, 0, 9000, 1000));
        h.ta_imot(svar(4000, 0, 9000, 1000));
        assert!(h.rad(0).is_some());
        h.ta_imot(svar(5000, 0, 9000, 1000));
        assert!(h.rad(0).is_none() && h.rad(5000).is_some());
    }
}
