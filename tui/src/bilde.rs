//! Skjermen fra kjernen som linjer med stil, slik markeringen og kopimodus
//! leser den.

use nerdr_core_protocol::screen::{Color, Screen, Style as KjerneStil};
use nerdr_kjerne::sgr::{Bit, Farge, Linje, Stil};

fn farge(c: Option<Color>) -> Farge {
    match c {
        None => Farge::Standard,
        Some(Color::Palette(n)) => Farge::Indeks(n),
        Some(Color::Rgb(rgb)) => Farge::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

fn stil(s: &KjerneStil) -> Stil {
    Stil {
        fg: farge(s.fg),
        bg: farge(s.bg),
        fet: s.bold,
        svak: s.faint,
        kursiv: s.italic,
        understrek: s.underline.is_some(),
        blink: s.blink,
        invers: s.inverse,
        skjult: s.invisible,
        overstrek: s.strikethrough,
    }
}

pub fn fra_skjerm(skjerm: &Screen) -> Vec<Linje> {
    skjerm
        .rows
        .iter()
        .map(|rad| rad.runs.iter().map(|r| Bit { tekst: r.text.clone(), stil: stil(&r.style) }).collect())
        .collect()
}

#[cfg(test)]
mod tester {
    use super::*;
    use nerdr_core_protocol::display::Rgb;
    use nerdr_core_protocol::screen::{Row, Run};

    fn run(tekst: &str, style: KjerneStil) -> Run {
        Run { text: tekst.into(), width: 1, cluster: false, style }
    }

    #[test]
    fn farger_og_attributter_følger_med() {
        let rød = KjerneStil { fg: Some(Color::Palette(1)), bold: true, ..KjerneStil::default() };
        let grønn = KjerneStil { bg: Some(Color::Rgb(Rgb { r: 1, g: 2, b: 3 })), underline: Some(nerdr_core_protocol::screen::Underline::Single), ..KjerneStil::default() };
        let skjerm = Screen {
            rows: vec![Row { runs: vec![run("hei", rød), run(" du", grønn)], wrapped: false }, Row::default()],
            ..Screen::default()
        };
        let linjer = fra_skjerm(&skjerm);
        assert_eq!(linjer.len(), 2);
        assert_eq!(linjer[0][0].tekst, "hei");
        assert_eq!((linjer[0][0].stil.fg, linjer[0][0].stil.fet), (Farge::Indeks(1), true));
        assert_eq!((linjer[0][1].stil.bg, linjer[0][1].stil.understrek), (Farge::Rgb(1, 2, 3), true));
        assert!(linjer[1].is_empty());
    }
}
