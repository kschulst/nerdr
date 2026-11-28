use serde::{Deserialize, Serialize};

/// A color as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(test, schemars(with = "String"))]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<Rgb> for String {
    fn from(c: Rgb) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(s: String) -> Result<Rgb, String> {
        let bad = || format!("{s:?} is not a color like #1e1e2e");
        let hex = s.strip_prefix('#').ok_or_else(bad)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        Ok(Rgb {
            r: byte(0),
            g: byte(2),
            b: byte(4),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Colors {
    /// Without a foreground and a background the core does not answer OSC 10 and 11.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Rgb>,
    /// Up to 256. Entry `i` replaces palette color `i`; the rest keep the default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<Rgb>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct CellPx {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct DisplaySetParams {
    /// Replaces the previous colors as a whole: a color left out is unset.
    #[serde(default)]
    pub colors: Colors,
    /// Size reports in pixels are 0 without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_px: Option<CellPx>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_is_a_hex_string_both_ways() {
        let c = Rgb {
            r: 0x1e,
            g: 0x1e,
            b: 0x2e,
        };
        assert_eq!(serde_json::to_string(&c).unwrap(), r##""#1e1e2e""##);
        assert_eq!(serde_json::from_str::<Rgb>(r##""#1E1e2e""##).unwrap(), c);
    }

    #[test]
    fn malformed_colors_are_refused() {
        for bad in ["1e1e2e", "#12345", "#gggggg", "#1234567", ""] {
            assert!(serde_json::from_value::<Rgb>(bad.into()).is_err(), "{bad}");
        }
    }

    #[test]
    fn empty_params_mean_no_display() {
        let p: DisplaySetParams = serde_json::from_str("{}").unwrap();
        assert_eq!(p, DisplaySetParams::default());
    }
}
