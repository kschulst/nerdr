//! En isolert nerdr-core for tester: egen sesjon, socket og tilstand under en
//! kort temp-mappe, og stoppes på PID-en vi startet selv. Brukerens `default`-
//! kjerne røres aldri.

#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use nerdr_kjerne::kobling::{Kobling, Melding, koble_til_med};
use serde_json::{Value, json};

const VENTETID: Duration = Duration::from_secs(10);
static TELLER: AtomicU32 = AtomicU32::new(0);

pub struct IsolertKjerne {
    pub socket: PathBuf,
    mappe: PathBuf,
    barn: Child,
}

impl IsolertKjerne {
    pub fn start() -> IsolertKjerne {
        IsolertKjerne::start_med(&[])
    }

    /// `miljø` settes på kjernen, så terminalene den starter, arver det.
    pub fn start_med(miljø: &[(&str, &Path)]) -> IsolertKjerne {
        let nr = TELLER.fetch_add(1, Ordering::SeqCst);
        // Kort, så socketen holder seg under grensen på 104 byte.
        let mappe = PathBuf::from(format!("/tmp/nt-{}-{nr}", std::process::id()));
        let _ = fs::remove_dir_all(&mappe);
        fs::create_dir_all(mappe.join("tilstand")).unwrap();
        // Kjernen nekter å lytte i en mappe andre kan lese.
        fs::set_permissions(&mappe, fs::Permissions::from_mode(0o700)).unwrap();
        let socket = mappe.join("k.sock");
        let barn = Command::new(kjerne_binær())
            .arg("server")
            .env(
                "NERDR_CORE_SESSION",
                format!("nerdr-test-{}-{nr}", std::process::id()),
            )
            .env("NERDR_CORE_SOCKET", &socket)
            .env("XDG_STATE_HOME", mappe.join("tilstand"))
            .envs(miljø.iter().copied())
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("kunne ikke starte nerdr-core");
        let mut kjerne = IsolertKjerne {
            socket,
            mappe,
            barn,
        };
        let start = Instant::now();
        while !kjerne.socket.exists() {
            if let Some(status) = kjerne.barn.try_wait().unwrap() {
                panic!("kjernen avsluttet før den lyttet: {status}");
            }
            assert!(start.elapsed() < VENTETID, "kjernen begynte ikke å lytte");
            std::thread::sleep(Duration::from_millis(20));
        }
        kjerne
    }

    pub fn koble(&self) -> (Kobling, Receiver<Melding>) {
        // Kjernen lytter alt, så binæren trengs ikke.
        koble_til_med(&self.socket, Path::new("nerdr-core"), true).expect("kunne ikke koble til")
    }
}

impl Drop for IsolertKjerne {
    fn drop(&mut self) {
        // SIGTERM til akkurat denne PID-en, så kjernen rydder terminalene sine.
        let _ = Command::new("kill")
            .arg(self.barn.id().to_string())
            .status();
        let start = Instant::now();
        while self.barn.try_wait().ok().flatten().is_none() {
            if start.elapsed() > VENTETID {
                let _ = self.barn.kill();
                let _ = self.barn.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = fs::remove_dir_all(&self.mappe);
    }
}

/// `NERDR_CORE`, ellers bygges kjernen i `target/kjerne` så vi ikke skriver i
/// target-mappa til et annet worktree. Bygges én gang per testprosess.
fn kjerne_binær() -> PathBuf {
    static BINÆR: OnceLock<PathBuf> = OnceLock::new();
    static BYGG: Mutex<()> = Mutex::new(());
    BINÆR
        .get_or_init(|| {
            if let Some(sti) = std::env::var_os("NERDR_CORE").filter(|s| !s.is_empty()) {
                return PathBuf::from(sti);
            }
            let _lås = BYGG.lock().unwrap();
            let rot = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
            let mål = rot.join("target/kjerne");
            let status = Command::new("cargo")
                .args(["build", "--quiet", "-p", "nerdr-core", "--manifest-path"])
                .arg(rot.join("Cargo.toml"))
                .arg("--target-dir")
                .arg(&mål)
                .status()
                .expect("kunne ikke kjøre cargo");
            assert!(status.success(), "bygget av nerdr-core feilet");
            mål.join("debug/nerdr-core")
        })
        .clone()
}

/// Meldinger til `betingelse` gir `Some`, og alt som kom før den blir kastet.
pub fn vent_på<T>(
    mottaker: &Receiver<Melding>,
    mut betingelse: impl FnMut(&Melding) -> Option<T>,
) -> T {
    let start = Instant::now();
    loop {
        let igjen = VENTETID
            .checked_sub(start.elapsed())
            .expect("fikk ikke meldingen i tide");
        let melding = mottaker
            .recv_timeout(igjen)
            .expect("fikk ikke meldingen i tide");
        if let Some(t) = betingelse(&melding) {
            return t;
        }
    }
}

/// Svaret på kallet `id`, eller feilen kjernen ga.
pub fn vent_på_svar(
    mottaker: &Receiver<Melding>,
    id: u64,
) -> Result<Value, nerdr_core_protocol::rpc::RpcError> {
    vent_på(mottaker, |m| match m {
        Melding::Svar { id: i, svar } if *i == id => Some(svar.clone()),
        _ => None,
    })
}

pub fn kall(
    kobling: &mut Kobling,
    mottaker: &Receiver<Melding>,
    metode: &str,
    params: Value,
) -> Value {
    let id = kobling.kall(metode, params).unwrap();
    vent_på_svar(mottaker, id).unwrap_or_else(|e| panic!("{metode} feilet: {e}"))
}

/// Starter `sleep` i en terminal og gir id-en til kallet.
pub fn start_sleep(kobling: &mut Kobling) -> u64 {
    kobling
        .kall(
            "terminal.start",
            json!({"command": ["sleep", "60"], "cwd": "/tmp"}),
        )
        .unwrap()
}
