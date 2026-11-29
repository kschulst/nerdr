//! Prefikset, navnene på tastene, og tastene og musen som hendelser til kjernen.

use nerdr_core_protocol::input::{InputEvent, Key, KeyAction, KeyEvent as KjerneTast, Mod, MouseAction, MouseButton as KjerneKnapp, MouseEvent as KjerneMus};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

pub const PREFIKS_VARIABEL: &str = "NERDR_PREFIKS";

/// Prefikset ditt i nerdr, `C-b` uten `NERDR_PREFIKS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefiks {
    tegn: char,
    ctrl: bool,
    alt: bool,
}

impl Default for Prefiks {
    fn default() -> Prefiks {
        Prefiks { tegn: 'b', ctrl: true, alt: false }
    }
}

impl Prefiks {
    /// Fra `NERDR_PREFIKS`, når den er satt til et prefiks nerdr kan bruke.
    pub fn fra_miljø() -> Option<Prefiks> {
        Prefiks::fra_tmux(&std::env::var(PREFIKS_VARIABEL).ok()?)
    }

    /// Fra navnet tmux bruker, som `C-b`, `M-a` eller `C-Space`.
    pub fn fra_tmux(navn: &str) -> Option<Prefiks> {
        let (mut ctrl, mut alt, mut rest) = (false, false, navn.trim());
        loop {
            if let Some(r) = rest.strip_prefix("C-") {
                (ctrl, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("M-") {
                (alt, rest) = (true, r);
            } else {
                break;
            }
        }
        let tegn = match rest {
            "Space" => ' ',
            _ => {
                let mut tegn = rest.chars();
                let (Some(c), None) = (tegn.next(), tegn.next()) else { return None };
                c
            }
        };
        Some(Prefiks { tegn, ctrl, alt })
    }

    pub fn er(&self, k: &KeyEvent) -> bool {
        let KeyCode::Char(c) = k.code else { return false };
        let samme = if self.ctrl { c.eq_ignore_ascii_case(&self.tegn) } else { c == self.tegn };
        samme
            && k.modifiers.contains(KeyModifiers::CONTROL) == self.ctrl
            && k.modifiers.contains(KeyModifiers::ALT) == self.alt
    }

    /// Tasten prefikset er, til når den trykkes to ganger.
    pub fn tast(&self) -> KeyEvent {
        let mut m = KeyModifiers::NONE;
        m.set(KeyModifiers::CONTROL, self.ctrl);
        m.set(KeyModifiers::ALT, self.alt);
        KeyEvent::new(KeyCode::Char(self.tegn), m)
    }

    pub fn navn(&self) -> String {
        let tegn = if self.tegn == ' ' { "Space".to_string() } else { self.tegn.to_string() };
        format!("{}{}{tegn}", if self.ctrl { "C-" } else { "" }, if self.alt { "M-" } else { "" })
    }
}

/// Navnet på tasten etter prefikset, slik hjelpen og handlingene viser det.
pub fn vis(k: &KeyEvent) -> String {
    let tegn = match k.code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Left => "←".to_string(),
        KeyCode::Up => "↑".to_string(),
        KeyCode::Down => "↓".to_string(),
        KeyCode::Right => "→".to_string(),
        _ => String::new(),
    };
    if k.modifiers.contains(KeyModifiers::CONTROL) { format!("C-{tegn}") } else { tegn }
}

fn modifikatorer(m: KeyModifiers) -> Vec<Mod> {
    [(KeyModifiers::SHIFT, Mod::Shift), (KeyModifiers::CONTROL, Mod::Ctrl), (KeyModifiers::ALT, Mod::Alt), (KeyModifiers::SUPER, Mod::Super)]
        .into_iter()
        .filter_map(|(flagg, md)| m.contains(flagg).then_some(md))
        .collect()
}

/// Tasten på et amerikansk tastatur som gir tegnet, med W3C-navn. Tegn som
/// trenger shift, har ingen, så Ctrl og Alt sammen med dem sendes ikke som taster.
fn us_tast(c: char) -> Option<Key> {
    let navn = match c.to_ascii_lowercase() {
        c @ 'a'..='z' => format!("Key{}", c.to_ascii_uppercase()),
        c @ '0'..='9' => format!("Digit{c}"),
        '`' => "Backquote".into(),
        '\\' => "Backslash".into(),
        '[' => "BracketLeft".into(),
        ']' => "BracketRight".into(),
        ',' => "Comma".into(),
        '=' => "Equal".into(),
        '-' => "Minus".into(),
        '.' => "Period".into(),
        '\'' => "Quote".into(),
        ';' => "Semicolon".into(),
        '/' => "Slash".into(),
        ' ' => "Space".into(),
        _ => return None,
    };
    serde_json::from_value(serde_json::Value::String(navn)).ok()
}

/// Tasten som hendelse til kjernen, som koder den etter det programmet har
/// bedt om. Skrevet tekst går som `text`, og det som trenger en tast (Ctrl, Alt
/// og de som ikke er tegn) som `key`.
pub fn inn(k: &KeyEvent) -> Option<InputEvent> {
    let mods = modifikatorer(k.modifiers);
    let (ctrl, alt) = (k.modifiers.contains(KeyModifiers::CONTROL), k.modifiers.contains(KeyModifiers::ALT));
    let tast = |key: Key| InputEvent::Key(KjerneTast { key, mods: mods.clone(), action: KeyAction::Press, text: None, unshifted: None });
    let navn = match k.code {
        KeyCode::Char(c) if ctrl => return Some(tast(us_tast(c)?)),
        KeyCode::Char(c) if alt => {
            return Some(match us_tast(c) {
                Some(key) => InputEvent::Key(KjerneTast { text: Some(c.to_string()), ..match tast(key) { InputEvent::Key(t) => t, _ => return None } }),
                None => InputEvent::Text { text: format!("\x1b{c}") },
            });
        }
        KeyCode::Char(c) => return Some(InputEvent::Text { text: c.to_string() }),
        KeyCode::BackTab => {
            let mut mods = mods;
            if !mods.contains(&Mod::Shift) {
                mods.push(Mod::Shift);
            }
            return Some(InputEvent::Key(KjerneTast { key: Key::Tab, mods, action: KeyAction::Press, text: None, unshifted: None }));
        }
        KeyCode::F(n) => format!("F{n}"),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::Backspace => "Backspace".into(),
        KeyCode::Esc => "Escape".into(),
        KeyCode::Up => "ArrowUp".into(),
        KeyCode::Down => "ArrowDown".into(),
        KeyCode::Left => "ArrowLeft".into(),
        KeyCode::Right => "ArrowRight".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        KeyCode::Delete => "Delete".into(),
        KeyCode::Insert => "Insert".into(),
        _ => return None,
    };
    let key = serde_json::from_value(serde_json::Value::String(navn)).ok()?;
    Some(tast(key))
}

/// Musen som hendelse til kjernen, med kolonnen og raden i terminalen.
pub fn mus(m: &MouseEvent, col: u16, row: u16) -> Option<InputEvent> {
    let knapp = |b: MouseButton| match b {
        MouseButton::Left => KjerneKnapp::Left,
        MouseButton::Right => KjerneKnapp::Right,
        MouseButton::Middle => KjerneKnapp::Middle,
    };
    let (action, button) = match m.kind {
        MouseEventKind::Down(b) => (MouseAction::Press, Some(knapp(b))),
        MouseEventKind::Up(b) => (MouseAction::Release, Some(knapp(b))),
        MouseEventKind::Drag(b) => (MouseAction::Motion, Some(knapp(b))),
        MouseEventKind::Moved => (MouseAction::Motion, None),
        MouseEventKind::ScrollUp => (MouseAction::Press, Some(KjerneKnapp::WheelUp)),
        MouseEventKind::ScrollDown => (MouseAction::Press, Some(KjerneKnapp::WheelDown)),
        MouseEventKind::ScrollLeft => (MouseAction::Press, Some(KjerneKnapp::WheelLeft)),
        MouseEventKind::ScrollRight => (MouseAction::Press, Some(KjerneKnapp::WheelRight)),
    };
    Some(InputEvent::Mouse(KjerneMus { action, button, col, row, mods: modifikatorer(m.modifiers) }))
}

#[cfg(test)]
mod tester {
    use super::*;
    use serde_json::{Value, json};

    fn hendelse(code: KeyCode, m: KeyModifiers) -> Option<Value> {
        inn(&KeyEvent::new(code, m)).map(|e| serde_json::to_value(e).unwrap())
    }

    fn tast(key: &str, mods: &[&str]) -> Option<Value> {
        Some(json!({ "type": "key", "key": key, "mods": mods, "action": "press", "text": null, "unshifted": null }))
    }

    #[test]
    fn skrevet_tekst_går_som_text_også_med_shift_og_utenfor_us_tastaturet() {
        let text = |t: &str| Some(json!({ "type": "text", "text": t }));
        assert_eq!(hendelse(KeyCode::Char('a'), KeyModifiers::NONE), text("a"));
        assert_eq!(hendelse(KeyCode::Char('A'), KeyModifiers::SHIFT), text("A"));
        assert_eq!(hendelse(KeyCode::Char('æ'), KeyModifiers::NONE), text("æ"));
    }

    #[test]
    fn ctrl_c_er_tasten_c_med_ctrl_og_ingen_tekst() {
        assert_eq!(hendelse(KeyCode::Char('c'), KeyModifiers::CONTROL), tast("KeyC", &["ctrl"]));
        assert_eq!(hendelse(KeyCode::Char(' '), KeyModifiers::CONTROL), tast("Space", &["ctrl"]));
        assert_eq!(hendelse(KeyCode::Char('ø'), KeyModifiers::CONTROL), None, "ingen tast på us-tastaturet");
    }

    #[test]
    fn alt_er_tasten_med_teksten_så_kjernen_kan_velge_kode() {
        let alt_b = Some(json!({ "type": "key", "key": "KeyB", "mods": ["alt"], "action": "press", "text": "b", "unshifted": null }));
        assert_eq!(hendelse(KeyCode::Char('b'), KeyModifiers::ALT), alt_b);
        let alt_store_b = hendelse(KeyCode::Char('B'), KeyModifiers::ALT | KeyModifiers::SHIFT).unwrap();
        assert_eq!((&alt_store_b["key"], &alt_store_b["mods"], &alt_store_b["text"]), (&json!("KeyB"), &json!(["shift", "alt"]), &json!("B")));
    }

    #[test]
    fn alt_med_et_tegn_uten_tast_sendes_som_escape_og_tegnet() {
        assert_eq!(hendelse(KeyCode::Char('æ'), KeyModifiers::ALT), Some(json!({ "type": "text", "text": "\u{1b}æ" })));
    }

    #[test]
    fn spesialtastene_har_w3c_navn_og_modifikatorene_med() {
        assert_eq!(hendelse(KeyCode::Enter, KeyModifiers::NONE), tast("Enter", &[]));
        assert_eq!(hendelse(KeyCode::Enter, KeyModifiers::SHIFT), tast("Enter", &["shift"]));
        assert_eq!(hendelse(KeyCode::Esc, KeyModifiers::NONE), tast("Escape", &[]));
        assert_eq!(hendelse(KeyCode::Backspace, KeyModifiers::NONE), tast("Backspace", &[]));
        assert_eq!(hendelse(KeyCode::Up, KeyModifiers::NONE), tast("ArrowUp", &[]));
        assert_eq!(hendelse(KeyCode::Left, KeyModifiers::ALT), tast("ArrowLeft", &["alt"]));
        assert_eq!(hendelse(KeyCode::PageDown, KeyModifiers::NONE), tast("PageDown", &[]));
        assert_eq!(hendelse(KeyCode::Delete, KeyModifiers::NONE), tast("Delete", &[]));
        assert_eq!(hendelse(KeyCode::F(1), KeyModifiers::NONE), tast("F1", &[]));
        assert_eq!(hendelse(KeyCode::F(12), KeyModifiers::NONE), tast("F12", &[]));
        assert_eq!(hendelse(KeyCode::BackTab, KeyModifiers::SHIFT), tast("Tab", &["shift"]));
    }

    #[test]
    fn prefikset_er_tasten_det_er() {
        assert_eq!(
            inn(&Prefiks::default().tast()).map(|e| serde_json::to_value(e).unwrap()),
            tast("KeyB", &["ctrl"])
        );
    }

    fn mus_til(kind: MouseEventKind, modifiers: KeyModifiers) -> Value {
        serde_json::to_value(mus(&MouseEvent { kind, column: 0, row: 0, modifiers }, 2, 1).unwrap()).unwrap()
    }

    #[test]
    fn musen_er_knapp_og_handling_med_kolonne_og_rad() {
        let hendelse = |action: &str, button: Value, mods: Value| json!({ "type": "mouse", "action": action, "button": button, "col": 2, "row": 1, "mods": mods });
        assert_eq!(mus_til(MouseEventKind::Down(MouseButton::Left), KeyModifiers::NONE), hendelse("press", json!("left"), json!([])));
        assert_eq!(mus_til(MouseEventKind::Up(MouseButton::Right), KeyModifiers::CONTROL), hendelse("release", json!("right"), json!(["ctrl"])));
        assert_eq!(mus_til(MouseEventKind::Drag(MouseButton::Left), KeyModifiers::NONE), hendelse("motion", json!("left"), json!([])));
        assert_eq!(mus_til(MouseEventKind::Moved, KeyModifiers::NONE), hendelse("motion", Value::Null, json!([])));
        assert_eq!(mus_til(MouseEventKind::ScrollUp, KeyModifiers::NONE), hendelse("press", json!("wheel_up"), json!([])));
        assert_eq!(mus_til(MouseEventKind::ScrollDown, KeyModifiers::SHIFT), hendelse("press", json!("wheel_down"), json!(["shift"])));
    }

    #[test]
    fn prefiks_fra_tmux() {
        let p = Prefiks::fra_tmux("C-a").unwrap();
        assert!(p.er(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert!(!p.er(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)));
        assert_eq!(p.navn(), "C-a");
        assert_eq!(Prefiks::fra_tmux("C-Space").map(|p| p.navn()).as_deref(), Some("C-Space"));
        assert_eq!(Prefiks::fra_tmux("`").map(|p| p.navn()).as_deref(), Some("`"));
        assert_eq!(Prefiks::fra_tmux("F12"), None);
        assert_eq!(Prefiks::default().navn(), "C-b");
    }

    #[test]
    fn tastene_vises_som_i_hjelpen() {
        let tast = |code, m| vis(&KeyEvent::new(code, m));
        assert_eq!(tast(KeyCode::Char('f'), KeyModifiers::NONE), "f");
        assert_eq!(tast(KeyCode::Char(' '), KeyModifiers::NONE), "Space");
        assert_eq!(tast(KeyCode::Char('o'), KeyModifiers::CONTROL), "C-o");
        assert_eq!(tast(KeyCode::Left, KeyModifiers::NONE), "←");
    }
}
