//! Tekst som vises likt i klientene.

use std::fs;
use std::path::{Path, PathBuf};

/// Kort nok til å stå ytterst på en linje i et kort.
pub fn varighet(ms: u64) -> String {
    match ms / 60_000 {
        0 => "<1m".into(),
        m @ 1..60 => format!("{m}m"),
        m @ 60..1440 => format!("{}t", m / 60),
        m => format!("{}d", m / 1440),
    }
}

/// Navnet på mappa, eller hele stien når den ikke har noe, som `/`.
pub fn mappenavn(mappe: &Path) -> String {
    mappe.file_name().map_or_else(|| mappe.display().to_string(), |n| n.to_string_lossy().into())
}

/// Stien med `~` for hjemmemappa. Programmet kan melde stien uten
/// symlenker, så hjemmemappa prøves også slik.
pub fn med_tilde(mappe: &Path) -> String {
    let Some(hjem) = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from) else {
        return mappe.display().to_string();
    };
    let ekte = fs::canonicalize(&hjem).ok();
    match [Some(&hjem), ekte.as_ref()].into_iter().flatten().find_map(|h| mappe.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => mappe.display().to_string(),
    }
}
