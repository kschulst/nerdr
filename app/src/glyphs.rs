//! Box drawing and block elements as shapes. With line spacing above the font's own, its
//! glyphs stop short of the cell, and the boxes Claude Code draws get gaps.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Glyph {
    /// Thickness of the arm up, right, down and left: 0 none, 1 light, 2 heavy.
    Lines([u8; 4]),
    /// A rounded corner, named by the two sides it joins.
    Arc(Corner),
    /// Parts of the cell as fractions (x0, y0, x1, y1), all at the same opacity.
    Blocks(&'static [(f32, f32, f32, f32)], f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corner {
    DownRight,
    DownLeft,
    UpLeft,
    UpRight,
}

/// Up, right, down, left for U+2500–U+254B. Zero is a dashed line, left to the font.
#[rustfmt::skip]
const LINES: [[u8; 4]; 76] = [
    [0, 1, 0, 1], [0, 2, 0, 2], [1, 0, 1, 0], [2, 0, 2, 0],
    [0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4],
    [0, 1, 1, 0], [0, 2, 1, 0], [0, 1, 2, 0], [0, 2, 2, 0],
    [0, 0, 1, 1], [0, 0, 1, 2], [0, 0, 2, 1], [0, 0, 2, 2],
    [1, 1, 0, 0], [1, 2, 0, 0], [2, 1, 0, 0], [2, 2, 0, 0],
    [1, 0, 0, 1], [1, 0, 0, 2], [2, 0, 0, 1], [2, 0, 0, 2],
    [1, 1, 1, 0], [1, 2, 1, 0], [2, 1, 1, 0], [1, 1, 2, 0],
    [2, 1, 2, 0], [2, 2, 1, 0], [1, 2, 2, 0], [2, 2, 2, 0],
    [1, 0, 1, 1], [1, 0, 1, 2], [2, 0, 1, 1], [1, 0, 2, 1],
    [2, 0, 2, 1], [2, 0, 1, 2], [1, 0, 2, 2], [2, 0, 2, 2],
    [0, 1, 1, 1], [0, 1, 1, 2], [0, 2, 1, 1], [0, 2, 1, 2],
    [0, 1, 2, 1], [0, 1, 2, 2], [0, 2, 2, 1], [0, 2, 2, 2],
    [1, 1, 0, 1], [1, 1, 0, 2], [1, 2, 0, 1], [1, 2, 0, 2],
    [2, 1, 0, 1], [2, 1, 0, 2], [2, 2, 0, 1], [2, 2, 0, 2],
    [1, 1, 1, 1], [1, 1, 1, 2], [1, 2, 1, 1], [1, 2, 1, 2],
    [2, 1, 1, 1], [1, 1, 2, 1], [2, 1, 2, 1], [2, 1, 1, 2],
    [2, 2, 1, 1], [1, 1, 2, 2], [1, 2, 2, 1], [2, 2, 1, 2],
    [1, 2, 2, 2], [2, 1, 2, 2], [2, 2, 2, 1], [2, 2, 2, 2],
];

/// U+2574–U+257F: half lines and lines that change weight in the middle.
#[rustfmt::skip]
const HALVES: [[u8; 4]; 12] = [
    [0, 0, 0, 1], [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0],
    [0, 0, 0, 2], [2, 0, 0, 0], [0, 2, 0, 0], [0, 0, 2, 0],
    [0, 2, 0, 1], [1, 0, 2, 0], [0, 1, 0, 2], [2, 0, 1, 0],
];

const E: f32 = 1.0 / 8.0;
const H: f32 = 0.5;

pub fn glyph(c: char) -> Option<Glyph> {
    let n = c as u32;
    Some(match n {
        0x2500..=0x254b => {
            let arms = LINES[(n - 0x2500) as usize];
            if arms == [0; 4] {
                return None;
            }
            Glyph::Lines(arms)
        }
        0x256d => Glyph::Arc(Corner::DownRight),
        0x256e => Glyph::Arc(Corner::DownLeft),
        0x256f => Glyph::Arc(Corner::UpLeft),
        0x2570 => Glyph::Arc(Corner::UpRight),
        0x2574..=0x257f => Glyph::Lines(HALVES[(n - 0x2574) as usize]),
        0x2580 => blocks(&[(0.0, 0.0, 1.0, H)]),
        0x2581..=0x2588 => {
            const LOWER: [[(f32, f32, f32, f32); 1]; 8] = {
                let mut a = [[(0.0, 0.0, 1.0, 1.0)]; 8];
                let mut i = 0;
                while i < 8 {
                    a[i][0].1 = 1.0 - (i as f32 + 1.0) * E;
                    i += 1;
                }
                a
            };
            blocks(&LOWER[(n - 0x2581) as usize])
        }
        0x2589..=0x258f => {
            const LEFT: [[(f32, f32, f32, f32); 1]; 7] = {
                let mut a = [[(0.0, 0.0, 1.0, 1.0)]; 7];
                let mut i = 0;
                while i < 7 {
                    a[i][0].2 = (7 - i) as f32 * E;
                    i += 1;
                }
                a
            };
            blocks(&LEFT[(n - 0x2589) as usize])
        }
        0x2590 => blocks(&[(H, 0.0, 1.0, 1.0)]),
        0x2591 => Glyph::Blocks(&[(0.0, 0.0, 1.0, 1.0)], 0.25),
        0x2592 => Glyph::Blocks(&[(0.0, 0.0, 1.0, 1.0)], 0.5),
        0x2593 => Glyph::Blocks(&[(0.0, 0.0, 1.0, 1.0)], 0.75),
        0x2594 => blocks(&[(0.0, 0.0, 1.0, E)]),
        0x2595 => blocks(&[(1.0 - E, 0.0, 1.0, 1.0)]),
        0x2596 => blocks(&[LL]),
        0x2597 => blocks(&[LR]),
        0x2598 => blocks(&[UL]),
        0x2599 => blocks(&[UL, LL, LR]),
        0x259a => blocks(&[UL, LR]),
        0x259b => blocks(&[UL, UR, LL]),
        0x259c => blocks(&[UL, UR, LR]),
        0x259d => blocks(&[UR]),
        0x259e => blocks(&[UR, LL]),
        0x259f => blocks(&[UR, LL, LR]),
        _ => return None,
    })
}

const UL: (f32, f32, f32, f32) = (0.0, 0.0, H, H);
const UR: (f32, f32, f32, f32) = (H, 0.0, 1.0, H);
const LL: (f32, f32, f32, f32) = (0.0, H, H, 1.0);
const LR: (f32, f32, f32, f32) = (H, H, 1.0, 1.0);

fn blocks(parts: &'static [(f32, f32, f32, f32)]) -> Glyph {
    Glyph::Blocks(parts, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_matches_the_characters() {
        assert_eq!(glyph('─'), Some(Glyph::Lines([0, 1, 0, 1])));
        assert_eq!(glyph('┌'), Some(Glyph::Lines([0, 1, 1, 0])));
        assert_eq!(glyph('┤'), Some(Glyph::Lines([1, 0, 1, 1])));
        assert_eq!(glyph('┼'), Some(Glyph::Lines([1, 1, 1, 1])));
        assert_eq!(glyph('╋'), Some(Glyph::Lines([2, 2, 2, 2])));
        assert_eq!(glyph('╿'), Some(Glyph::Lines([2, 0, 1, 0])));
        assert_eq!(glyph('╭'), Some(Glyph::Arc(Corner::DownRight)));
    }

    #[test]
    fn dashes_and_double_lines_are_left_to_the_font() {
        assert_eq!(glyph('┄'), None);
        assert_eq!(glyph('═'), None);
        assert_eq!(glyph('a'), None);
    }

    #[test]
    fn eighths_grow_from_their_edge() {
        assert_eq!(glyph('▁'), Some(Glyph::Blocks(&[(0.0, 7.0 / 8.0, 1.0, 1.0)], 1.0)));
        assert_eq!(glyph('█'), Some(Glyph::Blocks(&[(0.0, 0.0, 1.0, 1.0)], 1.0)));
        assert_eq!(glyph('▉'), Some(Glyph::Blocks(&[(0.0, 0.0, 7.0 / 8.0, 1.0)], 1.0)));
        assert_eq!(glyph('▏'), Some(Glyph::Blocks(&[(0.0, 0.0, 1.0 / 8.0, 1.0)], 1.0)));
    }
}
