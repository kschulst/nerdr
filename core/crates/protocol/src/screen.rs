use crate::display::Rgb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_one(n: &u8) -> bool {
    *n == 1
}

fn one() -> u8 {
    1
}

fn yes() -> bool {
    true
}

/// A color the program chose. The client resolves a palette index with its own theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum Color {
    /// An index into the 256-color palette.
    Palette(u8),
    Rgb(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// A color or flag left out is unset: the client uses its own default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline_color: Option<Color>,
    /// Foreground and background are not swapped here; the client does it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub faint: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub blink: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invisible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub overline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<Underline>,
    /// The OSC 8 hyperlink the text belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// Cells with the same style next to each other. Every cell is `width` columns wide
/// and one character, unless `cluster` is set: then `text` is the characters of one cell.
/// The core decides what a cell is, so clients never measure text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Run {
    pub text: String,
    /// Columns per cell: 1, or 2 for wide characters such as CJK and emoji.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub width: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cluster: bool,
    #[serde(flatten)]
    pub style: Style,
}

impl Run {
    pub fn columns(&self) -> usize {
        let cells = if self.cluster {
            1
        } else {
            self.text.chars().count()
        };
        cells * self.width as usize
    }
}

/// What follows the last run, up to the right edge, is empty with the default style.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Row {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<Run>,
    /// The line continues on the next row (soft wrap).
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrapped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Line {
    pub y: u16,
    #[serde(flatten)]
    pub row: Row,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CursorShape {
    #[default]
    Block,
    Bar,
    Underline,
    BlockHollow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    /// False when the program hid it or it is outside the screen.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub visible: bool,
    #[serde(default)]
    pub shape: CursorShape,
    #[serde(default, skip_serializing_if = "is_false")]
    pub blinking: bool,
}

fn is_true(b: &bool) -> bool {
    *b
}

impl Default for Cursor {
    fn default() -> Cursor {
        Cursor {
            x: 0,
            y: 0,
            visible: true,
            shape: CursorShape::Block,
            blinking: false,
        }
    }
}

/// What the program has asked of the terminal. Kitty keyboard flags and the mouse format
/// are not here: the core encodes input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Modes {
    #[serde(default, skip_serializing_if = "is_false")]
    pub alternate_screen: bool,
    /// Some mouse tracking is on: clicks and the wheel go to the program, not to selection
    /// and scrollback.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mouse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bracketed_paste: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub focus: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse_video: bool,
}

/// The program's own OSC 4, 10, 11 and 12 changes. The client's theme, which the core
/// got from `display.set`, is not repeated here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ColorOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Rgb>,
    /// Palette index to color.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub palette: BTreeMap<u8, Rgb>,
}

/// The `terminal.screen` notification: the screen of a terminal, or what changed on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ScreenParams {
    pub id: String,
    /// Start from an empty screen of this size. Without it, only the listed rows change.
    #[serde(default, skip_serializing_if = "is_false")]
    pub full: bool,
    pub cols: u16,
    pub rows: u16,
    /// The number screen row 0 gets when it enters history, so row `y` is `top + y`. History
    /// rows below it are the ones `terminal.scrollback` returns.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub top: u64,
    /// Each line replaces the row at `y`. A full screen leaves out empty rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<Line>,
    /// Always there on a full screen; otherwise only when it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Cursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Modes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorOverrides>,
}

/// The most rows one `terminal.scrollback` call returns.
pub const MAX_SCROLLBACK_ROWS: u32 = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ScrollbackParams {
    pub id: String,
    /// Number of the first row wanted. The first row that entered history is 0, and the next one
    /// 1, so a number keeps meaning the same row while output scrolls and old rows are dropped.
    pub from: u64,
    /// 0 to 1000. 0 returns only `start` and `end`.
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ScrollbackResult {
    /// Number of `rows[0]`: `from` raised to `start` and cut to `end`.
    pub from: u64,
    /// Oldest first, in the same format as the screen's rows. Wrapped rows are not joined.
    pub rows: Vec<Row>,
    /// The oldest row still kept. Older ones were dropped, or erased by the program.
    pub start: u64,
    /// One past the newest history row. `top` of a screen taken at the same moment.
    pub end: u64,
}

/// A terminal's screen as a client holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    pub cols: u16,
    pub top: u64,
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    pub modes: Modes,
    pub colors: ColorOverrides,
}

impl Screen {
    pub fn apply(&mut self, update: ScreenParams) {
        if update.full {
            *self = Screen::default();
        }
        self.cols = update.cols;
        self.top = update.top;
        self.rows.resize(update.rows as usize, Row::default());
        for line in update.lines {
            if let Some(row) = self.rows.get_mut(line.y as usize) {
                *row = line.row;
            }
        }
        self.cursor = update.cursor.unwrap_or(self.cursor);
        self.modes = update.modes.unwrap_or(self.modes);
        if let Some(colors) = update.colors {
            self.colors = colors;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(text: &str) -> Run {
        Run {
            text: text.into(),
            width: 1,
            cluster: false,
            style: Style::default(),
        }
    }

    #[test]
    fn a_run_is_text_with_its_style_beside_it() {
        let styled = Run {
            style: Style {
                fg: Some(Color::Palette(1)),
                bold: true,
                ..Style::default()
            },
            ..run("hei")
        };
        let value = json!({"text": "hei", "fg": 1, "bold": true});
        assert_eq!(serde_json::to_value(&styled).unwrap(), value);
        assert_eq!(serde_json::from_value::<Run>(value).unwrap(), styled);
        assert_eq!(
            serde_json::to_value(run("hei")).unwrap(),
            json!({"text": "hei"})
        );
    }

    #[test]
    fn a_color_is_an_index_or_a_hex_string() {
        let rgb = Color::Rgb(Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(serde_json::to_value(rgb).unwrap(), json!("#010203"));
        assert_eq!(
            serde_json::from_value::<Color>(json!(2)).unwrap(),
            Color::Palette(2)
        );
        assert_eq!(
            serde_json::from_value::<Color>(json!("#010203")).unwrap(),
            rgb
        );
        assert!(serde_json::from_value::<Color>(json!(256)).is_err());
    }

    #[test]
    fn a_row_with_nothing_on_it_is_just_its_number() {
        let line = Line {
            y: 3,
            row: Row::default(),
        };
        assert_eq!(serde_json::to_value(line).unwrap(), json!({"y": 3}));
    }

    #[test]
    fn columns_count_wide_cells_and_clusters() {
        assert_eq!(run("abc").columns(), 3);
        let wide = Run {
            width: 2,
            ..run("漢字")
        };
        assert_eq!(wide.columns(), 4);
        let cluster = Run {
            width: 2,
            cluster: true,
            ..run("👨‍👩‍👧")
        };
        assert_eq!(cluster.columns(), 2);
    }

    fn update(full: bool, lines: &[(u16, &str)]) -> ScreenParams {
        ScreenParams {
            id: "t1".into(),
            full,
            cols: 10,
            rows: 3,
            top: 0,
            lines: lines
                .iter()
                .map(|(y, t)| Line {
                    y: *y,
                    row: Row {
                        runs: vec![run(t)],
                        wrapped: false,
                    },
                })
                .collect(),
            cursor: None,
            modes: None,
            colors: None,
        }
    }

    #[test]
    fn a_full_screen_starts_from_a_blank_one() {
        let mut screen = Screen::default();
        screen.apply(update(true, &[(0, "old"), (2, "old")]));
        screen.apply(ScreenParams {
            cursor: Some(Cursor {
                x: 5,
                ..Cursor::default()
            }),
            ..update(true, &[(1, "new")])
        });
        assert_eq!(screen.rows.len(), 3);
        assert_eq!(screen.rows[0], Row::default());
        assert_eq!(screen.rows[1].runs[0].text, "new");
        assert_eq!(screen.cursor.x, 5);
    }

    #[test]
    fn an_update_replaces_only_the_listed_rows_and_the_parts_it_carries() {
        let mut screen = Screen::default();
        screen.apply(ScreenParams {
            modes: Some(Modes {
                bracketed_paste: true,
                ..Modes::default()
            }),
            ..update(true, &[(0, "a"), (1, "b")])
        });
        screen.apply(update(false, &[(1, "c")]));
        assert_eq!(screen.rows[0].runs[0].text, "a");
        assert_eq!(screen.rows[1].runs[0].text, "c");
        assert!(screen.modes.bracketed_paste);
    }

    #[test]
    fn a_new_size_without_full_keeps_what_fits() {
        let mut screen = Screen::default();
        screen.apply(update(true, &[(0, "a"), (2, "c")]));
        screen.apply(ScreenParams {
            rows: 2,
            ..update(false, &[(1, "b")])
        });
        assert_eq!(screen.rows.len(), 2);
        assert_eq!(screen.rows[1].runs[0].text, "b");
    }

    #[test]
    fn the_notification_is_the_same_both_ways() {
        let params = ScreenParams {
            cursor: Some(Cursor {
                shape: CursorShape::BlockHollow,
                blinking: true,
                visible: false,
                ..Cursor::default()
            }),
            colors: Some(ColorOverrides {
                background: Some(Rgb { r: 0, g: 0, b: 0 }),
                palette: BTreeMap::from([(1, Rgb { r: 255, g: 0, b: 0 })]),
                ..ColorOverrides::default()
            }),
            ..update(true, &[(0, "hei")])
        };
        let text = serde_json::to_string(&params).unwrap();
        assert_eq!(serde_json::from_str::<ScreenParams>(&text).unwrap(), params);
        assert!(text.contains(r##""palette":{"1":"#ff0000"}"##), "{text}");
    }

    #[test]
    fn a_screen_knows_which_number_its_first_row_gets() {
        let mut screen = Screen::default();
        screen.apply(ScreenParams {
            top: 4200,
            ..update(true, &[])
        });
        assert_eq!(screen.top, 4200);
        screen.apply(ScreenParams {
            top: 4213,
            ..update(false, &[])
        });
        assert_eq!(screen.top, 4213);
        assert_eq!(
            serde_json::to_value(update(true, &[])).unwrap()["top"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn scrollback_is_numbers_in_and_rows_with_their_range_out() {
        let params = serde_json::from_value::<ScrollbackParams>(
            json!({"id": "t1", "from": 4100, "count": 100}),
        )
        .unwrap();
        assert_eq!((params.from, params.count), (4100, 100));
        let result = ScrollbackResult {
            from: 4100,
            rows: vec![Row::default()],
            start: 0,
            end: 4213,
        };
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            json!({"from": 4100, "rows": [{}], "start": 0, "end": 4213})
        );
    }
}
