//! Hvor terminalen som vises, tegnes: i en boks med avrundede hjørner og luft
//! inni, eller uten ramme.

use ratatui::layout::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rammer {
    Bokser,
    Linjer,
    /// Linjer mellom panene, og én ramme rundt vinduet og én rundt lista.
    Vindu,
}

/// Kolonner mellom rammen og innholdet, til venstre og høyre.
const LUFT_INNI: u16 = 1;
const BOKS_X: u16 = 2 + 2 * LUFT_INNI;
const BOKS_Y: u16 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Boks {
    pub pane: String,
    /// Uten ramme med linjer.
    pub ramme: Option<Rect>,
    pub innhold: Rect,
}

/// Boksen terminalen `id` står i, når den fyller `område`.
pub fn plasser(id: &str, område: Rect, rammer: Rammer) -> Boks {
    match rammer {
        Rammer::Linjer | Rammer::Vindu => Boks { pane: id.into(), ramme: None, innhold: område },
        Rammer::Bokser => {
            let (x, y) = (område.x + 1 + LUFT_INNI, område.y + 1);
            let innhold = Rect::new(x, y, område.width.saturating_sub(BOKS_X), område.height.saturating_sub(BOKS_Y));
            Boks { pane: id.into(), ramme: Some(område), innhold }
        }
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn boksen_har_ramme_og_luft_inni() {
        let boks = plasser("t1", Rect::new(36, 0, 80, 20), Rammer::Bokser);
        assert_eq!(boks.ramme, Some(Rect::new(36, 0, 80, 20)));
        assert_eq!(boks.innhold, Rect::new(38, 1, 76, 18));
    }

    #[test]
    fn med_linjer_fyller_terminalen_visningen() {
        let boks = plasser("t1", Rect::new(36, 0, 80, 20), Rammer::Linjer);
        assert_eq!(boks, Boks { pane: "t1".into(), ramme: None, innhold: Rect::new(36, 0, 80, 20) });
    }

    #[test]
    fn en_visning_som_er_for_liten_gir_en_tom_boks() {
        assert_eq!(plasser("t1", Rect::new(0, 0, 3, 1), Rammer::Bokser).innhold.area(), 0);
    }
}
