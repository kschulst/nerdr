mod appen;
mod diff;
#[cfg(test)]
mod fasit;
mod forklar;
mod hjelp;
mod kommandoer;
mod oppgrader;
mod styr;
mod tui;

use std::env;
use std::time::Duration;

use kommandoer::Valg;

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let prompt = args.iter().position(|a| a == "--").map(|i| args.split_off(i)[1..].join(" "));
    let (Some(fortsett), Some(navn), Some(modell), Some(fra), Some(kjerne), Some(linjer), Some(tidsgrense)) = (
        ta_verdi(&mut args, "--fortsett"),
        ta_verdi(&mut args, "--navn"),
        ta_verdi(&mut args, "--modell"),
        ta_verdi(&mut args, "--fra"),
        ta_verdi(&mut args, "--kjerne"),
        ta_verdi(&mut args, "--linjer"),
        ta_verdi(&mut args, "--tidsgrense"),
    ) else {
        bruk();
    };
    kommandoer::velg_kjerne(kjerne);
    let Ok(linjer) = linjer.map(|n| n.parse::<u32>()).transpose() else { bruk() };
    let Ok(tidsgrense) = tidsgrense.map(|s| s.parse::<u64>().map(Duration::from_secs)).transpose() else { bruk() };
    let json = ta_flagg(&mut args, "--json");
    let chat = ta_flagg(&mut args, "--chat");
    let ja = ta_flagg(&mut args, "--ja");
    let alle = ta_flagg(&mut args, "--alle");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if (fra.is_some() && args != ["oppgrader"])
        || (alle && args != ["kjerner"])
        || (linjer.is_some() && args.first() != Some(&"les"))
        || (tidsgrense.is_some() && args.first() != Some(&"vent"))
    {
        bruk();
    }
    let valg = Valg {
        samtale: fortsett.as_deref(),
        navn: navn.as_deref().filter(|n| !n.is_empty()),
        modell: modell.as_deref().filter(|m| !m.is_empty()),
        prompt: prompt.as_deref().filter(|p| !p.is_empty()),
    };
    let flagg_for_ny = fortsett.is_some() || navn.is_some() || modell.is_some() || prompt.is_some() || chat;

    let res = match args.as_slice() {
        [] if !json && !flagg_for_ny => appen::åpne(),
        ["--tui"] if !json && !flagg_for_ny => tui::åpne(),
        ["liste"] if !flagg_for_ny => kommandoer::liste(json),
        ["samtaler"] if !flagg_for_ny => kommandoer::samtaler(json),
        ["kjerner"] if !flagg_for_ny => kommandoer::kjerner(json, alle),
        ["forklar"] if !json && !flagg_for_ny => kommandoer::skriv(&forklar::tekst()),
        ["oppgrader"] if !json && !flagg_for_ny => oppgrader::oppgrader(ja, fra.as_deref()),
        ["les", terminal] if !json && !flagg_for_ny => styr::les(terminal, linjer),
        ["send", terminal, tekst] if !json && !flagg_for_ny => styr::send(terminal, tekst),
        ["vent", terminal] if !json && !flagg_for_ny => styr::vent(terminal, tidsgrense.unwrap_or(styr::TIDSGRENSE)),
        ["diff"] if !json && !flagg_for_ny => diff::diff(None),
        ["diff", kilde] if !json && !flagg_for_ny => diff::diff(Some(kilde)),
        ["ny"] if chat && valg.samtale.is_none() => kommandoer::ny_chat(valg, json),
        ["ny"] if valg.samtale.is_some() && !chat => kommandoer::ny(None, valg, json),
        ["ny", mappe] if !chat => kommandoer::ny(Some(mappe), valg, json),
        ["-h" | "--help"] => {
            print!("{}", hjelp::tekst());
            Ok(())
        }
        ["-v" | "-V" | "--version"] => {
            println!("nerdr {}", hjelp::versjon());
            Ok(())
        }
        _ => bruk(),
    };
    if let Err(feil) = res {
        eprintln!("nerdr: {feil}");
        std::process::exit(1);
    }
}

fn bruk() -> ! {
    eprintln!(
        "bruk: nerdr [--tui | liste | samtaler | kjerner [--alle] | ny <mappe> | ny --chat | ny --fortsett <id> [mappe] | diff [mappe | pr-lenke] | forklar | oppgrader [--ja]] [--json] [--kjerne <kjerne>], eller nerdr --help\n      \
         nerdr ny tar også --navn <navn>, --modell <modell> og -- <prompt>\n      \
         nerdr les <terminal> [--linjer <n>] | send <terminal> <tekst> | vent <terminal> [--tidsgrense <sekunder>]"
    );
    std::process::exit(2);
}

/// Fjerner `navn verdi` fra `args`. Ytterst `None` når verdien mangler.
fn ta_verdi(args: &mut Vec<String>, navn: &str) -> Option<Option<String>> {
    let Some(i) = args.iter().position(|a| a == navn) else { return Some(None) };
    if i + 1 >= args.len() {
        return None;
    }
    let verdi = args.remove(i + 1);
    args.remove(i);
    Some(Some(verdi))
}

fn ta_flagg(args: &mut Vec<String>, navn: &str) -> bool {
    let før = args.len();
    args.retain(|a| a != navn);
    args.len() < før
}
