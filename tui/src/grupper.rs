//! Rekkefølgen i lista i TUI-et. Måten til nerdr har de aktive først og de ledige
//! under. Lista kan også grupperes etter mappe, eller stå etter når
//! Claude-ene sist gjorde noe.

use std::collections::HashSet;

use nerdr_client::agent::Badge;
use nerdr_client::terminal::Terminal;
use nerdr_client::time::Timestamp;

#[derive(Debug, PartialEq)]
pub enum Rad<'a> {
    Tom,
    Overskrift(Overskrift),
    Kort(&'a Terminal, Badge),
    /// Et prosjekt brettet sammen til én rad.
    Brettet(String, Vec<(&'a Terminal, Badge)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Overskrift {
    Del(Del),
    /// Stien til repoet, eller mappa når den ikke er i et repo.
    Mappe(String),
}

impl Overskrift {
    pub fn tittel(&self) -> &str {
        match self {
            Overskrift::Del(d) => d.tittel(),
            Overskrift::Mappe(sti) => navn(sti),
        }
    }
}

/// Bare navnet, fordi stien til repoet er en annen enn den et worktree av det
/// ligger i, og da ville overskriften vært feil for Claude-ene der.
pub fn navn(sti: &str) -> &str {
    sti.rsplit('/').next().unwrap_or(sti)
}

pub const MERKER: [(Badge, &str); 5] = [
    (Badge::Asking, "spør om noe"),
    (Badge::Unread, "ferdig, og venter på deg"),
    (Badge::Working, "jobber"),
    (Badge::Seen, "ledig, du har gått ut av den"),
    (Badge::Starting, "starter"),
];

/// Lista til nerdr er delt i to. En Claude blir ledig når du har gått ut av den
/// uten å sette den i gang igjen, så den du er inne i, er aldri ledig.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Del {
    Aktive,
    Ledige,
}

impl Del {
    pub fn fra(merke: Badge) -> Del {
        if merke == Badge::Seen { Del::Ledige } else { Del::Aktive }
    }

    pub fn tittel(self) -> &'static str {
        match self {
            Del::Aktive => "AKTIVE",
            Del::Ledige => "LEDIGE",
        }
    }
}


/// Hvor et kort står i lista.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plassering {
    pub del: Del,
    pub merke: Badge,
    /// Da kortet kom inn i delen.
    pub siden: Option<Timestamp>,
}

impl Plassering {
    #[cfg(test)]
    pub fn fra(merke: Badge, siden: Option<Timestamp>) -> Plassering {
        Plassering { del: Del::fra(merke), merke, siden }
    }
}

/// Terminalene som har plass i lista, med plassen.
fn plasserte(terminaler: &[Terminal], plass: impl Fn(&Terminal) -> Option<Plassering>) -> Vec<(&Terminal, Plassering)> {
    terminaler.iter().filter_map(|t| Some((t, plass(t)?))).collect()
}

/// Kortene gruppert, med en overskrift for hver gruppe som ikke er tom. I hver
/// gruppe står den som kom sist inn, øverst. En som ikke har meldt noe ennå,
/// har nettopp startet. Plassen gis for seg, fordi kortet du er inne i, blir
/// stående der det var selv om merket endres.
pub fn rader<'a>(terminaler: &'a [Terminal], plass: impl Fn(&Terminal) -> Option<Plassering>) -> Vec<Rad<'a>> {
    let mut plassert = plasserte(terminaler, plass);
    // Stabil, så like tider beholder rekkefølgen fra kjernen.
    plassert.sort_by(|(_, a), (_, b)| {
        a.del.cmp(&b.del).then_with(|| b.siden.unwrap_or(Timestamp::MAX).cmp(&a.siden.unwrap_or(Timestamp::MAX)))
    });
    med_overskrifter(plassert.into_iter().map(|(t, pl)| (t, pl.merke, Overskrift::Del(pl.del))))
}

/// En gruppe for hver mappe, og kortene i hver i den rekkefølgen de ble laget,
/// så ingen flytter seg når tilstanden endres. Et prosjekt i `brettet` er én
/// rad.
pub fn etter_mappe<'a>(
    terminaler: &'a [Terminal],
    brettet: &HashSet<String>,
    mappe: impl Fn(&Terminal) -> Option<(Badge, String)>,
) -> Vec<Rad<'a>> {
    let mut plassert: Vec<(&Terminal, Badge, String)> =
        terminaler.iter().filter_map(|t| mappe(t).map(|(m, navn)| (t, m, navn))).collect();
    plassert.sort_by(|(a, ..), (b, ..)| a.id.cmp(&b.id));
    let mut mapper: Vec<(String, Vec<(&Terminal, Badge)>)> = Vec::new();
    for (terminal, merke, navn) in plassert {
        match mapper.iter_mut().find(|(n, _)| *n == navn) {
            Some((_, kort)) => kort.push((terminal, merke)),
            None => mapper.push((navn, vec![(terminal, merke)])),
        }
    }
    let mut rader = Vec::new();
    for (i, (navn, kort)) in mapper.into_iter().enumerate() {
        if i > 0 {
            rader.push(Rad::Tom);
        }
        if brettet.contains(&navn) {
            rader.push(Rad::Brettet(navn, kort));
        } else {
            rader.push(Rad::Overskrift(Overskrift::Mappe(navn)));
            rader.extend(kort.into_iter().map(|(t, m)| Rad::Kort(t, m)));
        }
    }
    rader
}

/// Bare kortene, med den som sist endret tilstand, øverst. En som ikke har
/// meldt noe ennå, har nettopp startet.
pub fn etter_aktivitet<'a>(terminaler: &'a [Terminal], plass: impl Fn(&Terminal) -> Option<Plassering>) -> Vec<Rad<'a>> {
    let mut plassert = plasserte(terminaler, plass);
    plassert.sort_by_key(|(_, pl)| std::cmp::Reverse(pl.siden.unwrap_or(Timestamp::MAX)));
    plassert.into_iter().map(|(t, pl)| Rad::Kort(t, pl.merke)).collect()
}

/// En overskrift der overskriften skifter, med en tom rad over.
fn med_overskrifter<'a>(kort: impl IntoIterator<Item = (&'a Terminal, Badge, Overskrift)>) -> Vec<Rad<'a>> {
    let mut rader = Vec::new();
    let mut forrige: Option<Overskrift> = None;
    for (terminal, merke, overskrift) in kort {
        if forrige.as_ref() != Some(&overskrift) {
            if forrige.is_some() {
                rader.push(Rad::Tom);
            }
            rader.push(Rad::Overskrift(overskrift.clone()));
            forrige = Some(overskrift);
        }
        rader.push(Rad::Kort(terminal, merke));
    }
    rader
}

#[cfg(test)]
mod tester {
    use nerdr_client::terminal::{Foreground, Labels, Life};

    use super::*;

    fn terminal(id: &str) -> Terminal {
        Terminal {
            id: id.into(),
            session: format!("s{}", id.trim_start_matches('t')).into(),
            session_name: String::new(),
            title: String::new(),
            folder: format!("/finnes/ikke/{id}").into(),
            cols: 80,
            rows: 24,
            started: Timestamp::default(),
            pid: 0,
            foreground: Foreground::Unknown,
            life: Life::Running(None),
            claude: false,
            labels: Labels::default(),
        }
    }

    fn plass(merke: Badge, siden: u64) -> Option<Plassering> {
        Some(Plassering::fra(merke, Some(Timestamp::from_millis(siden))))
    }

    fn rekkefølge<'a>(rader: &'a [Rad]) -> Vec<&'a str> {
        rader
            .iter()
            .filter_map(|r| match r {
                Rad::Kort(p, _) => Some(p.id.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn grupperer_med_overskrifter() {
        let terminaler = [terminal("t1"), terminal("t2"), terminal("t3")];
        let rader = rader(&terminaler, |p| match p.id.as_str() {
            "t1" => plass(Badge::Seen, 0),
            "t2" => plass(Badge::Unread, 0),
            _ => plass(Badge::Asking, 0),
        });
        assert_eq!(
            rader,
            [
                Rad::Overskrift(Overskrift::Del(Del::Aktive)),
                Rad::Kort(&terminaler[1], Badge::Unread),
                Rad::Kort(&terminaler[2], Badge::Asking),
                Rad::Tom,
                Rad::Overskrift(Overskrift::Del(Del::Ledige)),
                Rad::Kort(&terminaler[0], Badge::Seen),
            ]
        );
    }

    #[test]
    fn nyeste_først_i_hver_gruppe() {
        let terminaler = [terminal("t1"), terminal("t2"), terminal("t3"), terminal("t4")];
        let rader = rader(&terminaler, |p| match p.id.as_str() {
            "t1" => plass(Badge::Asking, 20),
            "t2" => plass(Badge::Unread, 10),
            "t3" => plass(Badge::Seen, 10),
            _ => plass(Badge::Seen, 20),
        });
        assert_eq!(rekkefølge(&rader), ["t1", "t2", "t4", "t3"]);
    }

    #[test]
    fn delen_kan_avvike_fra_merket() {
        let terminaler = [terminal("t1")];
        let rader = rader(&terminaler, |_| Some(Plassering { del: Del::Aktive, merke: Badge::Seen, siden: None }));
        assert_eq!(rader, [Rad::Overskrift(Overskrift::Del(Del::Aktive)), Rad::Kort(&terminaler[0], Badge::Seen)]);
    }

    #[test]
    fn en_overskrift_for_hver_mappe() {
        let terminaler = [terminal("t1"), terminal("t2"), terminal("t3")];
        let rader = etter_mappe(&terminaler, &HashSet::new(), |p| match p.id.as_str() {
            "t2" => Some((Badge::Asking, "dotfiles".into())),
            _ => Some((Badge::Seen, "Nerdr".into())),
        });
        assert_eq!(
            rader,
            [
                Rad::Overskrift(Overskrift::Mappe("Nerdr".into())),
                Rad::Kort(&terminaler[0], Badge::Seen),
                Rad::Kort(&terminaler[2], Badge::Seen),
                Rad::Tom,
                Rad::Overskrift(Overskrift::Mappe("dotfiles".into())),
                Rad::Kort(&terminaler[1], Badge::Asking),
            ]
        );
    }

    #[test]
    fn prosjektene_og_kortene_i_den_rekkefølgen_de_ble_laget() {
        let terminaler = [terminal("t12"), terminal("t3"), terminal("t7")];
        let rader = etter_mappe(&terminaler, &HashSet::new(), |p| match p.id.as_str() {
            "t7" => Some((Badge::Asking, "nerdr".into())),
            _ => Some((Badge::Seen, "awl".into())),
        });
        assert_eq!(rekkefølge(&rader), ["t3", "t12", "t7"]);
    }

    #[test]
    fn et_brettet_prosjekt_er_én_rad() {
        let terminaler = [terminal("t1"), terminal("t2"), terminal("t3")];
        let brettet = HashSet::from(["awl".to_string()]);
        let rader = etter_mappe(&terminaler, &brettet, |p| match p.id.as_str() {
            "t2" => Some((Badge::Asking, "nerdr".into())),
            "t1" => Some((Badge::Working, "awl".into())),
            _ => Some((Badge::Seen, "awl".into())),
        });
        assert_eq!(
            rader,
            [
                Rad::Brettet("awl".into(), vec![(&terminaler[0], Badge::Working), (&terminaler[2], Badge::Seen)]),
                Rad::Tom,
                Rad::Overskrift(Overskrift::Mappe("nerdr".into())),
                Rad::Kort(&terminaler[1], Badge::Asking),
            ]
        );
    }

    #[test]
    fn sist_aktiv_først_uten_overskrifter() {
        let terminaler = [terminal("t1"), terminal("t2"), terminal("t3")];
        let rader = etter_aktivitet(&terminaler, |p| match p.id.as_str() {
            "t1" => plass(Badge::Asking, 10),
            "t2" => plass(Badge::Seen, 30),
            _ => Some(Plassering::fra(Badge::Starting, None)),
        });
        assert_eq!(rekkefølge(&rader), ["t3", "t2", "t1"]);
        assert!(rader.iter().all(|r| matches!(r, Rad::Kort(..))));
    }
}
