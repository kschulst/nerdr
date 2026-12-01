use gpui::{Hsla, Rgba};
use nerdr_core_protocol::display::{Colors, Rgb};
use nerdr_core_protocol::screen::{Color, ColorOverrides, Style};

pub const UI_FONT: &str = ".SystemUIFont";

pub struct Theme {
    pub foreground: Rgb,
    pub background: Rgb,
    /// Around the terminal, darker so the terminal stands out from the app.
    pub surround: Rgb,
    /// The orange of nerdr, as in the TUI: what waits for you, and search hits.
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

pub const NERDR: Theme = Theme {
    foreground: hex(0xd4d6de),
    background: hex(0x17181d),
    surround: hex(0x0f1014),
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
        mix(self.foreground, self.background, 0.45)
    }

    pub fn subdued(&self) -> Rgb {
        mix(self.foreground, self.background, 0.5)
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
