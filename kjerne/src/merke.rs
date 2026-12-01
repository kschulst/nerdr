//! Hva som venter på deg: det Claude melder selv, sammen med når du sist var
//! inne i panen.

use crate::register::{Claude, Tilstand};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merke {
    Spør,
    /// Står fast til noen sender noe, også etter at du har sett den.
    Feil,
    /// Ferdig med noe du ikke har sett.
    Ulest,
    Jobber,
    Sett,
    /// Startet av nerdr og ikke i registeret ennå.
    Starter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gruppe {
    /// Venter på deg.
    Venter,
    Jobber,
    Ferdig,
}

impl Merke {
    /// `sett` er da du sist var inne i panen, i millisekunder siden 1970.
    pub fn fra(claude: &Claude, sett: u64) -> Merke {
        match claude.tilstand {
            Some(Tilstand::Spør) => Merke::Spør,
            Some(Tilstand::Feil) => Merke::Feil,
            Some(Tilstand::Jobber) => Merke::Jobber,
            Some(Tilstand::Klar) if claude.endret > sett => Merke::Ulest,
            // Uten tilstand vet vi ikke om den venter på deg, så den skal ikke
            // tas med som VENTER.
            Some(Tilstand::Klar) | None => Merke::Sett,
        }
    }

    pub fn gruppe(self) -> Gruppe {
        match self {
            Merke::Spør | Merke::Feil | Merke::Ulest => Gruppe::Venter,
            Merke::Jobber | Merke::Starter => Gruppe::Jobber,
            Merke::Sett => Gruppe::Ferdig,
        }
    }

    /// Står i JSON fra `nerdr liste`, og endres ikke.
    pub fn navn(self) -> &'static str {
        match self {
            Merke::Spør => "spør",
            Merke::Feil => "feil",
            Merke::Ulest => "ulest",
            Merke::Jobber => "jobber",
            Merke::Sett => "sett",
            Merke::Starter => "starter",
        }
    }
}

impl Gruppe {
    /// Står i JSON fra `nerdr liste`, og endres ikke.
    pub fn navn(self) -> &'static str {
        match self {
            Gruppe::Venter => "venter",
            Gruppe::Jobber => "jobber",
            Gruppe::Ferdig => "ferdig",
        }
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    fn claude(tilstand: Option<Tilstand>, endret: u64) -> Claude {
        Claude { tilstand, endret, samtale: None }
    }

    #[test]
    fn ferdig_etter_at_du_var_inne_venter_på_deg() {
        assert_eq!(Merke::fra(&claude(Some(Tilstand::Klar), 20), 10), Merke::Ulest);
        assert_eq!(Merke::fra(&claude(Some(Tilstand::Klar), 10), 20), Merke::Sett);
        assert_eq!(Merke::fra(&claude(Some(Tilstand::Spør), 10), 20), Merke::Spør);
        assert_eq!(Merke::fra(&claude(None, 20), 10), Merke::Sett);
        assert_eq!(Merke::Ulest.gruppe(), Gruppe::Venter);
        assert_eq!(Merke::fra(&claude(Some(Tilstand::Feil), 10), 20), Merke::Feil);
        assert_eq!(Merke::Feil.gruppe(), Gruppe::Venter);
    }
}
