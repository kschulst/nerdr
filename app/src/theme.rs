use gpui::{Hsla, Rgba, WindowAppearance};
use nerdr_core_protocol::display::{Colors, Rgb};
use nerdr_core_protocol::screen::{Color, ColorOverrides, Style};

pub const UI_FONT: &str = ".SystemUIFont";

/// Colors the app mixes itself are not here, but come from `ink`, `glass`, `shade` and
/// `sink`, so what is drawn for the dark theme keeps its contrast in the others.
pub struct Theme {
    /// What the settings file says, so the choice survives a restart.
    pub name: &'static str,
    pub label: &'static str,
    pub foreground: Rgb,
    /// The terminal.
    pub background: Rgb,
    /// Around the terminal, so the terminal stands out from the app.
    pub surround: Rgb,
    /// Popups, over the terminal.
    pub raised: Rgb,
    /// What `glass` lays over the list: light where raised is light, so the chosen row comes
    /// forward in both.
    pub lift: Rgb,
    /// What waits for you, and search hits.
    pub accent: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
}

const fn hex(c: u32) -> Rgb {
    Rgb {
        r: (c >> 16) as u8,
        g: (c >> 8) as u8,
        b: c as u8,
    }
}

const BLACK: Rgb = hex(0x000000);
const WHITE: Rgb = hex(0xffffff);

pub static NERDR: Theme = Theme {
    name: "dark",
    label: "Mørk",
    foreground: hex(0xd4d6de),
    background: hex(0x17181d),
    surround: hex(0x0f1014),
    raised: hex(0x17181d),
    lift: hex(0xd4d6de),
    accent: hex(0xd97757),
    cursor: hex(0xf0b86e),
    ansi: [
        hex(0x22232c),
        hex(0xe46c6c),
        hex(0x8fca86),
        hex(0xe6c27c),
        hex(0x71a9f6),
        hex(0xc596ea),
        hex(0x6ccbd0),
        hex(0xc2c5cf),
        hex(0x4b4e5c),
        hex(0xf28888),
        hex(0xa8dd9f),
        hex(0xf3d192),
        hex(0x91bdff),
        hex(0xd8abf6),
        hex(0x91e1e4),
        hex(0xeef0f6),
    ],
};

/// 7 and 15 are dark, since programs print them on the default background.
const LIGHT_ANSI: [Rgb; 16] = [
    hex(0x2b2a31),
    hex(0xc62f3e),
    hex(0x277841),
    hex(0x906000),
    hex(0x2563c9),
    hex(0x9333b8),
    hex(0x0d767f),
    hex(0x6a6974),
    hex(0x8a8893),
    hex(0xce2336),
    hex(0x2d7846),
    hex(0x8e6214),
    hex(0x2465d3),
    hex(0xa134ce),
    hex(0x20747b),
    hex(0x121116),
];

/// The orange of the dark theme, dark enough for light grounds.
const LIGHT_ACCENT: Rgb = hex(0xc95530);

pub static LIGHT: Theme = Theme {
    name: "light",
    label: "Lys",
    foreground: hex(0x24272e),
    background: hex(0xeceef1),
    surround: hex(0xd8dbe1),
    raised: WHITE,
    lift: WHITE,
    accent: LIGHT_ACCENT,
    cursor: LIGHT_ACCENT,
    ansi: LIGHT_ANSI,
};

pub static THEMES: [&Theme; 2] = [&NERDR, &LIGHT];

/// The lights behind the list, top left and then bottom right. They are the same in every
/// theme, since `colors` and the light ground already set how much they show.
pub struct Glows {
    /// What the settings file says.
    pub name: &'static str,
    pub label: &'static str,
    pub colors: [Rgb; 2],
}

pub static GLOWS: [Glows; 6] = [
    Glows { name: "nerdr", label: "Lilla og turkis", colors: [hex(0x8b5cf6), hex(0x14b8a6)] },
    Glows { name: "nordlys", label: "Nordlys", colors: [hex(0x22c55e), hex(0xa855f7)] },
    Glows { name: "skumring", label: "Skumring", colors: [hex(0x6366f1), hex(0xf472b6)] },
    Glows { name: "hav", label: "Hav", colors: [hex(0x3b82f6), hex(0x10b981)] },
    Glows { name: "fersken", label: "Fersken og lilla", colors: [hex(0xfdba74), hex(0xa78bfa)] },
    Glows { name: "petrol", label: "Petrol og magenta", colors: [hex(0x0e7490), hex(0xc026d3)] },
];

/// A name from `GLOWS`, or two colors as `#22c55e,#a855f7` so any pair can be tried from
/// the settings file.
pub fn glows(value: Option<&str>) -> [Rgb; 2] {
    let Some(value) = value else { return GLOWS[0].colors };
    if let Some(g) = GLOWS.iter().find(|g| g.name == value) {
        return g.colors;
    }
    let parse = |s: &str| u32::from_str_radix(s.trim().trim_start_matches('#'), 16).ok().filter(|_| s.trim().trim_start_matches('#').len() == 6).map(hex);
    match value.split_once(',').map(|(a, b)| (parse(a), parse(b))) {
        Some((Some(a), Some(b))) => [a, b],
        _ => GLOWS[0].colors,
    }
}

/// What the settings file says when the theme follows the system.
pub const SYSTEM: &str = "system";

pub fn named(name: Option<&str>, appearance: WindowAppearance) -> &'static Theme {
    match name {
        Some(SYSTEM) => of_system(appearance),
        _ => THEMES.into_iter().find(|t| Some(t.name) == name).unwrap_or(&NERDR),
    }
}

pub fn of_system(appearance: WindowAppearance) -> &'static Theme {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => &LIGHT,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => &NERDR,
    }
}

/// Colors 16–255 are the xterm cube and gray ramp, so programs that pick them get what
/// they expect in every theme.
pub fn xterm(i: u8) -> Rgb {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        16..=231 => {
            let i = i - 16;
            Rgb {
                r: LEVELS[(i / 36) as usize],
                g: LEVELS[(i / 6 % 6) as usize],
                b: LEVELS[(i % 6) as usize],
            }
        }
        232..=255 => {
            let v = 8 + 10 * (i - 232);
            Rgb { r: v, g: v, b: v }
        }
        _ => unreachable!("0–15 come from the theme"),
    }
}

impl Theme {
    pub fn palette(&self, i: u8, overrides: &ColorOverrides) -> Rgb {
        if let Some(c) = overrides.palette.get(&i) {
            return *c;
        }
        match i {
            0..=15 => self.ansi[i as usize],
            _ => xterm(i),
        }
    }

    pub fn display_colors(&self) -> Colors {
        Colors {
            foreground: Some(self.foreground),
            background: Some(self.background),
            cursor: Some(self.cursor),
            palette: self.ansi.to_vec(),
        }
    }

    pub fn dim(&self) -> Rgb {
        self.ink(self.background, 0.55)
    }

    pub fn subdued(&self) -> Rgb {
        self.ink(self.background, 0.5)
    }

    /// Behind the list and the bars.
    pub fn panel(&self) -> Rgb {
        mix(self.surround, self.background, 0.2)
    }

    /// `amount` of the way from `on` to the foreground in the dark theme, and in the others
    /// as far as it takes to get the same contrast.
    pub fn ink(&self, on: Rgb, amount: f32) -> Rgb {
        mix(on, self.foreground, self.equal(on, self.foreground, NERDR.background, NERDR.foreground, amount))
    }

    /// Toward black, as `ink` is toward the foreground.
    pub fn sink(&self, on: Rgb, amount: f32) -> Rgb {
        mix(on, BLACK, self.equal(on, BLACK, NERDR.panel(), BLACK, amount))
    }

    /// `lift` laid over the panel, for surfaces and lines that show what is under.
    pub fn glass(&self, alpha: f32) -> Hsla {
        let a = self.equal(self.panel(), self.lift, NERDR.panel(), NERDR.lift, alpha);
        Hsla { a, ..hsla(self.lift) }
    }

    /// Black laid over the panel, for shadows.
    pub fn shade(&self, alpha: f32) -> Hsla {
        let a = self.equal(self.panel(), BLACK, NERDR.panel(), BLACK, alpha);
        Hsla { a, ..hsla(BLACK) }
    }

    /// Behind the list, halfway down its gradient.
    pub fn list(&self) -> Rgb {
        self.sink(self.panel(), 0.52)
    }

    /// Text on the list, mixed as `ink` from the background but matched against the list,
    /// since the list is darker than the terminal in both themes.
    pub fn on_list(&self, amount: f32) -> Rgb {
        let target = contrast_f(mix_f(NERDR.background, NERDR.foreground, amount), lin(NERDR.list()));
        let s = self.reach(self.background, self.foreground, self.list(), target, amount);
        mix(self.background, self.foreground, s)
    }

    /// How far from `on` toward `to` gives the contrast the dark theme gets from `amount`
    /// of the way from `like_on` to `like_to`.
    fn equal(&self, on: Rgb, to: Rgb, like_on: Rgb, like_to: Rgb, amount: f32) -> f32 {
        let target = contrast_f(mix_f(like_on, like_to, amount), lin(like_on));
        self.reach(on, to, on, target, amount)
    }

    /// How far from `from` toward `to` reaches `target` against `against`. The dark theme
    /// is where the targets come from, so it keeps `amount`.
    fn reach(&self, from: Rgb, to: Rgb, against: Rgb, target: f32, amount: f32) -> f32 {
        if std::ptr::eq(self, &NERDR) {
            return amount;
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if contrast_f(mix_f(from, to, mid), lin(against)) < target {
                low = mid;
            } else {
                high = mid;
            }
        }
        high
    }

    fn default_fg(&self, o: &ColorOverrides, reverse: bool) -> Rgb {
        if reverse {
            o.background.unwrap_or(self.background)
        } else {
            o.foreground.unwrap_or(self.foreground)
        }
    }

    pub fn default_bg(&self, o: &ColorOverrides, reverse: bool) -> Rgb {
        if reverse {
            o.foreground.unwrap_or(self.foreground)
        } else {
            o.background.unwrap_or(self.background)
        }
    }

    /// Foreground, and a background only when it differs from the default, so empty cells
    /// cost nothing to paint.
    pub fn resolve(&self, style: &Style, o: &ColorOverrides, reverse: bool) -> (Rgb, Option<Rgb>) {
        let color = |c: Color| match c {
            Color::Palette(i) => self.palette(i, o),
            Color::Rgb(rgb) => rgb,
        };
        let default_bg = self.default_bg(o, reverse);
        let mut fg = style.fg.map_or_else(|| self.default_fg(o, reverse), color);
        let mut bg = style.bg.map(color);
        if style.inverse {
            (fg, bg) = (bg.unwrap_or(default_bg), Some(fg));
        }
        let behind = bg.unwrap_or(default_bg);
        if style.invisible {
            fg = behind;
        } else if style.faint {
            fg = mix(fg, behind, 0.5);
        }
        (fg, bg.filter(|b| *b != default_bg))
    }
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgb {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
    }
}

fn channel(v: f32) -> f32 {
    let v = v / 255.0;
    if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn mix_f(a: Rgb, b: Rgb, t: f32) -> f32 {
    let m = |x: u8, y: u8| channel(x as f32 + (y as f32 - x as f32) * t);
    0.2126 * m(a.r, b.r) + 0.7152 * m(a.g, b.g) + 0.0722 * m(a.b, b.b)
}

fn lin(c: Rgb) -> f32 {
    mix_f(c, c, 0.0)
}

fn contrast_f(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A shadow outside the window, on the desktop, which is the same in every theme.
pub fn outside(alpha: f32) -> Hsla {
    Hsla { a: alpha, ..hsla(BLACK) }
}

pub fn hsla(c: Rgb) -> Hsla {
    Rgba {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The WCAG ratio, from 1 for the same color to 21 for black on white.
    fn contrast(a: Rgb, b: Rgb) -> f32 {
        contrast_f(lin(a), lin(b))
    }

    #[test]
    fn every_theme_keeps_the_contrast_of_the_dark_one() {
        for t in THEMES {
            for amount in [0.04, 0.08, 0.12, 0.18, 0.35, 0.42, 0.55, 0.85] {
                let want = contrast(NERDR.ink(NERDR.background, amount), NERDR.background);
                let got = contrast(t.ink(t.background, amount), t.background);
                assert!((got / want - 1.0).abs() < 0.03, "{} ink {amount}: {got} against {want}", t.name);
                let want = contrast(NERDR.on_list(amount), NERDR.list());
                let got = contrast(t.on_list(amount), t.list());
                assert!((got / want - 1.0).abs() < 0.03, "{} on the list {amount}: {got} against {want}", t.name);
            }
        }
    }

    #[test]
    fn text_can_be_read_in_every_theme() {
        for t in THEMES {
            let readable = |what: &str, a: Rgb, b: Rgb, least: f32| {
                let c = contrast(a, b);
                assert!(c >= least, "{}: {what} is {c:.2}", t.name);
            };
            readable("dim", t.dim(), t.background, 4.5);
            readable("the accent", t.accent, t.background, 3.0);
            readable("text on the accent", t.background, t.accent, 3.0);
            for i in (1..=7).chain(9..=15) {
                readable(&format!("ansi {i}"), t.ansi[i], t.background, 4.5);
            }
            readable("dim on the list", t.on_list(0.55), t.list(), 4.5);
            readable("the accent on the list", t.accent, t.list(), 3.0);
            for i in [1, 2, 4] {
                readable(&format!("ansi {i} on the list"), t.ansi[i], t.list(), 3.0);
            }
        }
    }

    /// A color written somewhere else is one the other themes do not get to choose.
    #[test]
    fn colors_come_from_the_theme() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("theme.rs") {
                    out.push(p);
                }
            }
        }
        let mut found = Vec::new();
        files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        for p in found {
            let text = std::fs::read_to_string(&p).unwrap();
            for (n, line) in text.lines().enumerate() {
                let hex = line.match_indices("0x").any(|(i, _)| {
                    let digits = line[i + 2..].chars().take_while(char::is_ascii_hexdigit).count();
                    digits == 6
                });
                let line = line.replace("transparent_black()", "").replace("transparent_white()", "");
                let named = ["black()", "white()", "gpui::rgb(", "gpui::rgba("].iter().any(|c| line.contains(c));
                assert!(!hex && !named, "{}:{}: {}", p.display(), n + 1, line.trim());
            }
        }
    }

    #[test]
    fn glows_by_name_or_by_color() {
        assert_eq!(glows(None), GLOWS[0].colors);
        assert_eq!(glows(Some("hav")), GLOWS[3].colors);
        assert_eq!(glows(Some("#123456, abcdef")), [hex(0x123456), hex(0xabcdef)]);
        assert_eq!(glows(Some("#12345,#abcdef")), GLOWS[0].colors);
        assert_eq!(glows(Some("ukjent")), GLOWS[0].colors);
    }

    #[test]
    fn the_cube_and_the_gray_ramp_are_xterms() {
        assert_eq!(xterm(16), hex(0x000000));
        assert_eq!(xterm(196), hex(0xff0000));
        assert_eq!(xterm(231), hex(0xffffff));
        assert_eq!(xterm(232), hex(0x080808));
        assert_eq!(xterm(255), hex(0xeeeeee));
    }

    #[test]
    fn inverse_with_default_colors_paints_the_foreground_behind() {
        let style = Style {
            inverse: true,
            ..Style::default()
        };
        let (fg, bg) = NERDR.resolve(&style, &ColorOverrides::default(), false);
        assert_eq!(fg, NERDR.background);
        assert_eq!(bg, Some(NERDR.foreground));
    }

    #[test]
    fn a_background_equal_to_the_default_is_not_painted() {
        let style = Style {
            bg: Some(Color::Rgb(NERDR.background)),
            ..Style::default()
        };
        assert_eq!(NERDR.resolve(&style, &ColorOverrides::default(), false).1, None);
    }

    #[test]
    fn the_programs_palette_wins_over_the_theme() {
        let o = ColorOverrides {
            palette: [(1, hex(0x123456))].into(),
            ..ColorOverrides::default()
        };
        assert_eq!(NERDR.palette(1, &o), hex(0x123456));
        assert_eq!(NERDR.palette(2, &o), NERDR.ansi[2]);
    }
}
