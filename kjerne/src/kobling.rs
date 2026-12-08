//! Tilkoblingen til nerdr-core: finner binæren, starter kjernen ved behov og
//! snakker med den. Én lesertråd skiller svar fra varsler, så skjermer og
//! hendelser kan komme hele tiden mens kall går ut med id.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use nerdr_core_protocol::rpc::{JsonRpc, Notification, Outcome, Request, Response, RpcError};
use nerdr_core_protocol::{Connection, paths};
use serde_json::Value;

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const BINÆR_NAVN: &str = "nerdr-core";

#[derive(Debug)]
pub enum Melding {
    Svar {
        id: u64,
        svar: Result<Value, RpcError>,
    },
    Varsel(Notification),
    /// En linje fra kjernen som ikke lot seg tolke. Lesingen fortsetter.
    Ugyldig(String),
    /// Kjernen lukket tilkoblingen. Ingenting kommer etter denne.
    Lukket(String),
}

/// Skrivesiden. Lesesiden er kanalen `koble_til` gir tilbake.
pub struct Kobling {
    skriver: UnixStream,
    neste_id: u64,
}

impl Kobling {
    /// Sender kallet og gir id-en svaret kommer tilbake med.
    pub fn kall(&mut self, metode: &str, params: Value) -> io::Result<u64> {
        let id = self.neste_id;
        let forespørsel = Request {
            jsonrpc: JsonRpc,
            id: Some(id.into()),
            method: metode.into(),
            params,
        };
        let mut linje = serde_json::to_string(&forespørsel).map_err(io::Error::other)?;
        linje.push('\n');
        self.skriver.write_all(linje.as_bytes())?;
        self.neste_id += 1;
        Ok(id)
    }
}

/// Kobler til kjernen i `socket_path()`, og starter den først om den ikke lytter.
pub fn koble_til() -> io::Result<(Kobling, Receiver<Melding>)> {
    let socket = paths::socket_path().map_err(io::Error::other)?;
    koble_til_med(&socket, &binær(), false)
}

/// `socket_i_miljø` setter `NERDR_CORE_SOCKET` på kjernen som startes, så den
/// lytter der `socket` peker. `koble_til` lar kjernen finne stien selv.
pub fn koble_til_med(
    socket: &Path,
    binær: &Path,
    socket_i_miljø: bool,
) -> io::Result<(Kobling, Receiver<Melding>)> {
    koble_eller_start(socket, binær, socket_i_miljø, true, koble)?
        .ok_or_else(|| io::Error::other("kjernen startet ikke"))
}

/// `Ok(None)` når ingen kjerne lytter og `start` er av.
fn koble_eller_start<T>(
    socket: &Path,
    binær: &Path,
    socket_i_miljø: bool,
    start: bool,
    koble: impl Fn(&Path) -> io::Result<T>,
) -> io::Result<Option<T>> {
    match koble(socket) {
        Err(e) if lytter_ikke(&e) => {}
        annet => return annet.map(Some),
    }
    if !start {
        return Ok(None);
    }
    start_kjernen(binær, socket_i_miljø.then_some(socket))?;
    koble(socket).map(Some)
}

fn lytter_ikke(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

/// Reglene for å starte kjernen (setsid, `/`, feilen før loggen) står bare i
/// kjernen, så `ls` får den til å gjøre det, og vi viser det den skriver om det feiler.
fn start_kjernen(binær: &Path, socket: Option<&Path>) -> io::Result<()> {
    let mut kommando = Command::new(binær);
    kommando
        .args(["ls", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(socket) = socket {
        kommando.env("NERDR_CORE_SOCKET", socket);
    }
    let ut = kommando.output().map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("Fant ikke eller kunne ikke starte {}: {e}", binær.display()),
        )
    })?;
    if ut.status.success() {
        return Ok(());
    }
    let melding = String::from_utf8_lossy(&ut.stderr);
    let melding = melding.trim();
    Err(io::Error::other(if melding.is_empty() {
        format!("{} avsluttet med {}", binær.display(), ut.status)
    } else {
        melding.to_string()
    }))
}

/// For kommandoene, som gjør noen få kall etter hverandre og ikke trenger
/// lesertråden. `start` styrer om en kjerne som ikke lytter, startes. Uten
/// `start` er svaret `Ok(None)` når ingen kjerne lytter.
pub fn forbindelse(start: bool) -> io::Result<Option<Connection>> {
    forbindelse_med(&binær(), start)
}

pub fn forbindelse_med(binær: &Path, start: bool) -> io::Result<Option<Connection>> {
    let socket = paths::socket_path().map_err(io::Error::other)?;
    koble_eller_start(&socket, binær, false, start, |socket| koble_med_hello(socket).map(|(_, c)| c))
}

/// Kjernen som kom med denne nerdr, også når `NERDR_CORE` peker på en annen,
/// så en oppgradering ikke starter den gamle igjen.
pub fn medfølgende_binær() -> PathBuf {
    binær_fra(None, std::env::current_exe().ok().as_deref(), std::env::var_os("PATH"))
}

/// Lesetidsgrensen står igjen på strømmen, så et kall mot en kjerne som henger,
/// ikke blir stående for alltid.
fn koble_med_hello(socket: &Path) -> io::Result<(UnixStream, Connection)> {
    let strøm = UnixStream::connect(socket)?;
    strøm.set_read_timeout(Some(HELLO_TIMEOUT))?;
    let mut forbindelse = Connection::new(strøm.try_clone()?)?;
    let hei = forbindelse
        .hello()
        .map_err(|e| io::Error::other(format!("hello mot kjernen feilet: {e}")))?;
    if let Some(tekst) = versjonsbeskjed(&hei.core_version, nerdr_core_protocol::CORE_VERSION) {
        let _ = ANNEN_VERSJON.set(tekst);
        let _ = KJERNEVERSJON.set(hei.core_version);
    }
    Ok((strøm, forbindelse))
}

static ANNEN_VERSJON: OnceLock<String> = OnceLock::new();
static KJERNEVERSJON: OnceLock<String> = OnceLock::new();

/// Versjonen til kjernen når den er en annen enn den som følger med nerdr.
pub fn annen_kjerneversjon() -> Option<&'static str> {
    KJERNEVERSJON.get().map(String::as_str)
}

/// En kjerne som kjører, står igjen når nerdr oppdateres, og noe nytt kan
/// feile mot den til den er byttet.
pub fn annen_versjon() -> Option<&'static str> {
    ANNEN_VERSJON.get().map(String::as_str)
}

fn versjonsbeskjed(kjernen: &str, medfølgende: &str) -> Option<String> {
    (kjernen != medfølgende).then(|| format!("Kjernen er {kjernen}, og nerdr har {medfølgende}. Kjør nerdr oppgrader."))
}

fn koble(socket: &Path) -> io::Result<(Kobling, Receiver<Melding>)> {
    // Kjernen sender ingenting før første kall, så `Connection` rekker ikke å
    // lese noe som hører til lesertråden.
    let (strøm, _) = koble_med_hello(socket)?;
    strøm.set_read_timeout(None)?;

    let (sender, mottaker) = mpsc::channel();
    let lesestrøm = strøm.try_clone()?;
    std::thread::Builder::new()
        .name("kjerne-leser".into())
        .spawn(move || les(lesestrøm, sender))?;
    Ok((
        Kobling {
            skriver: strøm,
            neste_id: 1,
        },
        mottaker,
    ))
}

fn les(strøm: UnixStream, sender: Sender<Melding>) {
    let mut leser = BufReader::new(strøm);
    let mut linje = Vec::new();
    let slutt = loop {
        linje.clear();
        match leser.read_until(b'\n', &mut linje) {
            Ok(0) => break "Kjernen lukket tilkoblingen".to_string(),
            Ok(_) => {
                linje.pop_if(|b| *b == b'\n');
                if sender.send(tolk(&linje)).is_err() {
                    return;
                }
            }
            Err(e) => break format!("Leste ikke fra kjernen: {e}"),
        }
    };
    let _ = sender.send(Melding::Lukket(slutt));
}

fn tolk(linje: &[u8]) -> Melding {
    let ugyldig = |hvorfor: String| {
        Melding::Ugyldig(format!("{hvorfor}: {}", String::from_utf8_lossy(linje)))
    };
    let verdi: Value = match serde_json::from_slice(linje) {
        Ok(v) => v,
        Err(e) => return ugyldig(e.to_string()),
    };
    if verdi.get("method").is_some() && verdi.get("id").is_none() {
        return match serde_json::from_value(verdi) {
            Ok(varsel) => Melding::Varsel(varsel),
            Err(e) => ugyldig(e.to_string()),
        };
    }
    match serde_json::from_value::<Response>(verdi) {
        Ok(Response {
            id,
            outcome: Outcome::Result(v),
            ..
        }) => id.as_u64().map_or_else(
            || ugyldig("svar uten id".into()),
            |id| Melding::Svar { id, svar: Ok(v) },
        ),
        Ok(Response {
            id,
            outcome: Outcome::Error(e),
            ..
        }) => match id.as_u64() {
            Some(id) => Melding::Svar { id, svar: Err(e) },
            None => ugyldig(format!("feil uten id: {e}")),
        },
        Err(e) => ugyldig(e.to_string()),
    }
}

/// Kjernens binær: `NERDR_CORE`, ellers ved siden av denne binæren, ellers i
/// `PATH`. Finnes den ingen steder, returneres bare navnet, så feilen ved start
/// sier hva som ble forsøkt.
fn binær() -> PathBuf {
    binær_fra(
        std::env::var_os("NERDR_CORE"),
        std::env::current_exe().ok().as_deref(),
        std::env::var_os("PATH"),
    )
}

fn binær_fra(
    nerdr_core: Option<OsString>,
    denne: Option<&Path>,
    path: Option<OsString>,
) -> PathBuf {
    if let Some(sti) = nerdr_core.filter(|s| !s.is_empty()) {
        return PathBuf::from(sti);
    }
    let ved_siden_av = denne
        .and_then(Path::parent)
        .map(|mappe| mappe.join(BINÆR_NAVN))
        .filter(|sti| sti.is_file());
    if let Some(sti) = ved_siden_av {
        return sti;
    }
    path.iter()
        .flat_map(std::env::split_paths)
        .map(|mappe| mappe.join(BINÆR_NAVN))
        .find(|sti| sti.is_file())
        .unwrap_or_else(|| PathBuf::from(BINÆR_NAVN))
}

#[cfg(test)]
mod tester {
    use super::*;
    use serde_json::json;
    use std::fs;

    const SVAR: &str = r#"{"jsonrpc":"2.0","id":7,"result":{"x":1}}"#;
    const VARSEL: &str = r#"{"jsonrpc":"2.0","method":"events.bell","params":{"id":"t1"}}"#;

    fn tolk_alle(linjer: &[&str]) -> Vec<Melding> {
        linjer.iter().map(|l| tolk(l.as_bytes())).collect()
    }

    #[test]
    fn svar_og_varsler_om_hverandre_blir_hver_sin_melding() {
        let meldinger = tolk_alle(&[VARSEL, SVAR, VARSEL]);
        assert!(matches!(&meldinger[..], [
            Melding::Varsel(a),
            Melding::Svar { id: 7, svar: Ok(v) },
            Melding::Varsel(b),
        ] if a.method == "events.bell" && b.method == "events.bell" && v == &json!({"x": 1})));
    }

    #[test]
    fn feilsvar_beholder_id_og_feiltype() {
        let linje = r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"ingen t9","data":{"kind":"not_found"}}}"#;
        let meldinger = tolk_alle(&[linje]);
        assert!(
            matches!(&meldinger[..], [Melding::Svar { id: 3, svar: Err(e) }]
            if e.data.kind == nerdr_core_protocol::ErrorKind::NotFound)
        );
    }

    #[test]
    fn en_kjerne_fra_en_annen_versjon_gir_beskjed_om_oppgrader() {
        assert_eq!(versjonsbeskjed("0.15.1", "0.15.1"), None);
        assert_eq!(
            versjonsbeskjed("0.15.0", "0.15.1").as_deref(),
            Some("Kjernen er 0.15.0, og nerdr har 0.15.1. Kjør nerdr oppgrader.")
        );
    }

    #[test]
    fn en_ugyldig_linje_gir_ugyldig_og_svar_uten_id_også() {
        let meldinger = tolk_alle(&[
            "ikke json",
            r#"{"jsonrpc":"2.0","id":null,"result":{}}"#,
            SVAR,
        ]);
        assert!(matches!(
            &meldinger[..],
            [
                Melding::Ugyldig(_),
                Melding::Ugyldig(_),
                Melding::Svar { id: 7, .. },
            ]
        ));
    }

    fn mappe(navn: &str) -> PathBuf {
        let mappe = std::env::temp_dir().join(format!("nk-{}-{navn}", std::process::id()));
        fs::create_dir_all(&mappe).unwrap();
        mappe
    }

    #[test]
    fn nerdr_core_i_miljøet_vinner() {
        let sti = binær_fra(Some("/et/sted/kjerne".into()), None, None);
        assert_eq!(sti, PathBuf::from("/et/sted/kjerne"));
    }

    #[test]
    fn binæren_ved_siden_av_gar_foran_path() {
        let ved_siden = mappe("ved-siden");
        let i_path = mappe("i-path");
        fs::write(ved_siden.join(BINÆR_NAVN), "").unwrap();
        fs::write(i_path.join(BINÆR_NAVN), "").unwrap();
        let sti = binær_fra(
            Some("".into()),
            Some(&ved_siden.join("nerdr")),
            Some(i_path.clone().into_os_string()),
        );
        assert_eq!(sti, ved_siden.join(BINÆR_NAVN));
    }

    #[test]
    fn binæren_finnes_i_path_og_ellers_gir_navnet() {
        let i_path = mappe("path-alene");
        let tom = mappe("tom");
        fs::write(i_path.join(BINÆR_NAVN), "").unwrap();
        let path = std::env::join_paths([&tom, &i_path]).unwrap();
        assert_eq!(
            binær_fra(None, Some(&tom.join("nerdr")), Some(path)),
            i_path.join(BINÆR_NAVN)
        );
        assert_eq!(
            binær_fra(None, Some(&tom.join("nerdr")), Some(tom.into_os_string())),
            PathBuf::from(BINÆR_NAVN)
        );
    }

    #[test]
    fn manglende_binær_gir_en_feil_som_sier_hvilken() {
        let socket = mappe("mangler").join("k.sock");
        let Err(e) = koble_til_med(&socket, Path::new("/finnes/ikke/nerdr-core"), true) else {
            panic!("ventet feil");
        };
        assert!(e.to_string().contains("/finnes/ikke/nerdr-core"), "{e}");
    }
}
