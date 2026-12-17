//! Rekkefølgen i lista, og hva som hører til hvert kort.

use super::App;
use nerdr_client::agent::{Agent, Badge, Unseen};
use nerdr_client::id::TerminalId;
use nerdr_client::terminal::Terminal;
use nerdr_client::text;
use crate::Fokus;
use crate::grupper::{self, Del, Plassering, Rad};
use crate::utseende::Orden;

impl App {
    /// Prosjektet til kortet som er markert, når lista er ordnet etter mappe.
    pub(crate) fn valgt_prosjekt(&self) -> Option<String> {
        let id = self.markert().filter(|_| self.utseende.orden == Orden::Mappe)?;
        self.agent_terminaler.iter().find(|p| p.id == *id).map(|p| self.prosjekt(p))
    }

    pub(crate) fn brett(&mut self, sammen: bool) -> bool {
        let Some(prosjekt) = self.valgt_prosjekt() else { return false };
        if sammen { self.brettet.insert(prosjekt) } else { self.brettet.remove(&prosjekt) }
    }

    /// Flytter pekeren, ikke det som vises.
    pub(crate) fn flytt(&mut self, steg: isize) {
        let fra = self.peker.clone();
        if let Some(neste) = self.nabo(fra.as_ref(), steg) {
            self.peker = Some(neste.id);
            self.liste_følger = true;
        }
    }

    /// Claude-en `steg` kort fra `fra` i lista, stoppet ved endene.
    pub(crate) fn nabo(&self, fra: Option<&TerminalId>, steg: isize) -> Option<Terminal> {
        let terminaler = self.i_rekkefølge();
        if terminaler.is_empty() {
            return None;
        }
        let nå = fra.and_then(|id| terminaler.iter().position(|p| &p.id == id)).unwrap_or(0);
        let ny = (nå as isize + steg).clamp(0, terminaler.len() as isize - 1) as usize;
        (ny != nå).then(|| terminaler[ny].clone())
    }

    /// Første kort i en annen sesjon enn `fra`, `steg` retning nedover lista, stoppet
    /// ved endene. Sesjoner med flere kort hoppes over i ett steg.
    pub(crate) fn sesjonsnabo(&self, fra: Option<&TerminalId>, steg: isize) -> Option<Terminal> {
        let terminaler = self.i_rekkefølge();
        let nå = fra.and_then(|id| terminaler.iter().position(|p| &p.id == id)).unwrap_or(0);
        let sesjon = &terminaler.get(nå)?.session;
        let mut rekkefølge: Box<dyn Iterator<Item = &Terminal>> = match steg >= 0 {
            true => Box::new(terminaler.iter().skip(nå + 1)),
            false => Box::new(terminaler.iter().take(nå).rev()),
        };
        rekkefølge.find(|p| &p.session != sesjon).cloned()
    }

    /// Kortet som er markert i lista: pekeren når tastene går dit, ellers den
    /// valgte.
    pub(crate) fn markert(&self) -> Option<&TerminalId> {
        match self.fokus {
            Fokus::Liste => self.peker.as_ref(),
            Fokus::Pane => self.valgt.as_ref(),
        }
    }

    /// Velger kortet pekeren står på, og går inn i det, også når en annen
    /// terminal i sesjonen vises.
    pub(crate) fn gå_inn(&mut self) {
        let pekt = self.peker.as_ref().and_then(|id| self.agent_terminaler.iter().find(|p| &p.id == id)).cloned();
        if let Some(terminal) = pekt {
            let vises = self.vist.as_ref() == Some(&terminal.id);
            if !vises {
                self.velg(terminal);
            }
        }
        self.bytt_fokus(Fokus::Pane);
    }

    pub(crate) fn merke(&self, terminal: &Terminal) -> Option<Badge> {
        let agent = self.agenter.get(&terminal.id)?;
        Some(agent.badge(self.sett.get(&terminal.id).copied(), Unseen::AsSeen))
    }

    pub(crate) fn plass(&self, terminal: &Terminal) -> Option<Plassering> {
        let merke = self.merke(terminal)?;
        let del = Del::fra(merke);
        // Som tiden på kortet, så de ledige ikke flytter seg når du har vært inne i en.
        let siden = self.agenter.get(&terminal.id).and_then(Agent::changed);
        let låst = self.låst.iter().map(|(id, plass)| (id, plass));
        let forlatt = self.forlatt.iter().map(|(id, plass, _)| (id, plass));
        Some(match låst.chain(forlatt).find(|(id, _)| **id == terminal.id) {
            // Den du er inne i, blir ikke ledig før du er ute og registeret
            // er lest. En ny Claude regnes som sett fra den dukker opp i
            // registeret. Settes en ledig i gang, havner den øverst blant de
            // aktive.
            Some((_, låst)) => {
                let del = del.min(låst.del);
                Plassering { del, merke, siden: if del == låst.del { låst.siden } else { None } }
            }
            _ => Plassering { del, merke, siden },
        })
    }

    pub(crate) fn rader(&self) -> Vec<Rad<'_>> {
        let terminaler = &self.agent_terminaler;
        match self.utseende.orden {
            Orden::Nerdr => grupper::rader(terminaler, |p| self.plass(p)),
            Orden::Mappe => {
                grupper::etter_mappe(terminaler, &self.brettet, |p| Some((self.plass(p)?.merke, self.prosjekt(p))))
            }
            Orden::Aktivitet => grupper::etter_aktivitet(terminaler, |p| self.plass(p)),
        }
    }

    /// Repoet panen jobber i, eller mappa når den ikke er i et repo.
    pub(crate) fn sted(&self, terminal: &Terminal) -> String {
        text::place(terminal, self.repoer.get(&terminal.id))
    }

    /// Stien til repoet panen jobber i, så et worktree hører til repoet det
    /// er laget fra, og to repoer med samme navn er to prosjekter.
    pub(crate) fn prosjekt(&self, terminal: &Terminal) -> String {
        text::with_tilde(self.repoer.get(&terminal.id).map_or(&terminal.folder, |repo| &repo.root))
    }

    /// Hvor panen jobber, når det ikke er i mappa til prosjektet: stien inne
    /// i repoet, eller hele stien til et worktree.
    pub(crate) fn undermappe(&self, terminal: &Terminal) -> Option<String> {
        let (repo, mappe) = (self.repoer.get(&terminal.id)?, &terminal.folder);
        if *mappe == repo.root {
            return None;
        }
        Some(mappe.strip_prefix(&repo.root).map_or_else(|_| text::with_tilde(mappe), |inne| inne.display().to_string()))
    }

    pub(crate) fn i_rekkefølge(&self) -> Vec<Terminal> {
        let rader = self.rader();
        rader
            .into_iter()
            .filter_map(|r| match r {
                Rad::Kort(p, _) => Some(p.clone()),
                // Pekeren står for prosjektet, så du kan flytte deg forbi det.
                Rad::Brettet(_, terminaler) => {
                    let valgt = terminaler.iter().find(|(p, _)| self.peker.as_ref() == Some(&p.id));
                    valgt.or(terminaler.first()).map(|(p, _)| (*p).clone())
                }
                _ => None,
            })
            .collect()
    }
}
