//! Velgeren for en ny Claude: søkefeltet oppå `Search`, som eier kandidatene
//! og treffene.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::id::ConversationId;
use nerdr_client::search::{Candidate, Found, Hit, Roots, Search};

use crate::sokefelt::Søkefelt;

pub struct Velger {
    søk: Search,
    pub felt: Søkefelt,
}

impl Velger {
    /// Samtalene i `kjører` er i gang og vises ikke. Ingenting leses før
    /// `les_i_bakgrunnen`.
    pub fn ny(fortsett: bool, claude_code: ClaudeCode, kjører: HashSet<ConversationId>, røtter: Roots) -> Velger {
        Velger { søk: Search::new(fortsett, claude_code, kjører, røtter), felt: Søkefelt::default() }
    }

    pub fn fortsett(&self) -> bool {
        self.søk.conversations_mode
    }

    pub fn les_i_bakgrunnen(&self, send: impl Fn(Found) + Send + 'static) {
        self.søk.read_in_background(send);
    }

    pub fn ta_imot(&mut self, funn: Found) {
        self.felt.valgt = self.søk.receive(funn, self.felt.valgt);
    }

    /// Det som vises, er ikke lest ferdig.
    pub fn søker(&self) -> bool {
        self.søk.is_reading()
    }

    /// Settes når velgeren lukkes, så lesingen av mappene stopper.
    pub fn stopp(&self) -> Arc<AtomicBool> {
        self.søk.stop()
    }

    /// Mapper fra en velger som er lukket, kan komme etter at en ny er åpnet.
    pub fn leser(&self, stopp: &Arc<AtomicBool>) -> bool {
        self.søk.is_reader(stopp)
    }

    pub fn antall(&self) -> usize {
        self.søk.len()
    }

    pub fn søk(&self) -> &str {
        &self.felt.søk
    }

    pub fn bytt(&mut self) {
        self.søk.toggle_mode();
        self.felt.valgt = 0;
    }

    /// Regner ut treffene på nytt etter at søket i feltet er endret.
    pub fn finn_treff(&mut self) {
        self.søk.set_query(&self.felt.søk);
    }

    pub fn treff(&self) -> Vec<Hit<'_>> {
        self.søk.hits()
    }

    pub fn antall_treff(&self) -> usize {
        self.søk.hit_count()
    }

    pub fn valgt(&self) -> Option<&Candidate> {
        self.søk.hit(self.felt.valgt)
    }
}
