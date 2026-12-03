//! Formulas on paper.
//!
//! A formula is drawn in the PDF the way it is on the page: one character
//! to a cell (see the `retro-math` crate). Three kinds of characters make
//! one, and each is put on paper its own way:
//!
//! - **Letters, digits and plain signs** are text in Courier, like the
//!   rest of the document.
//! - **Greek letters and the signs of mathematics** (∑ ∫ √ ≤ → ...) are not
//!   in Courier. They are in Symbol, another of the fonts every PDF
//!   viewer has, so nothing is embedded for them either. Its characters
//!   are of many widths, so each is centered in its cell, and one wider
//!   than a cell is narrowed to fit.
//! - **Lines and corners** (the bar of a fraction, the brackets of a
//!   matrix, the stroke of a root) are drawn as what they are: thin lines
//!   from edge to edge of their cells, which meet those of the next cell.
//!
//! Two more things are drawn from those:
//!
//! - **The small characters** of what is raised or lowered (`²`, `ₙ`) are
//!   the full ones, smaller and a little up or down. Courier has only
//!   three of them, and Symbol none.
//! - **A mark over a letter** (the dot of `ẋ`) is drawn with lines over
//!   the letter, as high as the letter is tall.
//!
//! What none of this has is written as `?`, and counted.

use retro_math::{Drawing, Small, small_of};

use crate::{BASELINE, FONT_SIZE, encode, literal, points};

/// The width of the lines of a formula, in points: that of the strokes
/// of the letters around them.
pub(crate) const STROKE_WIDTH: f32 = 0.5;

/// How wide a dot is, in points.
const DOT_WIDTH: f32 = 1.2;

/// How large a small character is, next to a full one, and how far up
/// or down from the line it is written, in points.
const SMALL_SIZE: f32 = 0.62;
const RAISED_BY: f32 = 3.7;
const LOWERED_BY: f32 = 1.9;

/// How far over the line the letters of Courier reach, in points: the
/// tall ones (capitals, digits, `b`, `d`...) and the short ones (`x`).
const TALL_LETTER: f32 = 7.3;
const SHORT_LETTER: f32 = 5.4;

/// The name the pages give the Symbol font.
pub(crate) const SYMBOL_FONT: &str = "F5";

/// What draws a formula on a page.
#[derive(Debug, Default)]
pub(crate) struct Ink {
    /// Orders that show text: they go between `BT` and `ET`.
    pub text: String,
    /// Orders that draw lines.
    pub strokes: String,
    /// Whether the text uses the Symbol font.
    pub uses_symbol: bool,
}

/// The number Symbol gives a character, and how wide the character is
/// there, in thousandths of the font size. (From the metrics Adobe
/// publishes for the font.)
fn symbol(character: char) -> Option<(u8, u16)> {
    Some(match character {
        'α' => (0x61, 631),
        'β' => (0x62, 549),
        'γ' => (0x67, 411),
        'δ' => (0x64, 494),
        'ε' => (0x65, 439),
        'ζ' => (0x7A, 494),
        'η' => (0x68, 603),
        'θ' => (0x71, 521),
        'ϑ' => (0x4A, 631),
        'ι' => (0x69, 329),
        'κ' => (0x6B, 549),
        'λ' => (0x6C, 549),
        'μ' => (0x6D, 576),
        'ν' => (0x6E, 521),
        'ξ' => (0x78, 493),
        'π' => (0x70, 549),
        'ρ' => (0x72, 549),
        'σ' => (0x73, 603),
        'ς' => (0x56, 439),
        'τ' => (0x74, 439),
        'υ' => (0x75, 576),
        'φ' => (0x66, 521),
        'ϕ' => (0x6A, 603),
        'χ' => (0x63, 549),
        'ψ' => (0x79, 686),
        'ω' => (0x77, 686),
        'Γ' => (0x47, 603),
        'Δ' => (0x44, 612),
        'Θ' => (0x51, 741),
        'Λ' => (0x4C, 686),
        'Ξ' => (0x58, 645),
        'Π' => (0x50, 768),
        'Σ' => (0x53, 592),
        'Υ' => (0x55, 690),
        'Φ' => (0x46, 763),
        'Ψ' => (0x59, 795),
        'Ω' => (0x57, 768),
        '∑' => (0xE5, 713),
        '∏' => (0xD5, 823),
        '∫' => (0xF2, 274),
        '√' => (0xD6, 549),
        '∞' => (0xA5, 713),
        '≤' => (0xA3, 549),
        '≥' => (0xB3, 549),
        '≠' => (0xB9, 549),
        '≈' => (0xBB, 549),
        '≡' => (0xBA, 549),
        '∼' => (0x7E, 549),
        '≅' => (0x40, 549),
        '∝' => (0xB5, 713),
        '∂' => (0xB6, 494),
        '∇' => (0xD1, 713),
        '∈' => (0xCE, 713),
        '∉' => (0xCF, 713),
        '∋' => (0x27, 439),
        '⊂' => (0xCC, 713),
        '⊆' => (0xCD, 713),
        '⊃' => (0xC9, 713),
        '⊇' => (0xCA, 713),
        '∪' => (0xC8, 768),
        '∩' => (0xC7, 768),
        '⋃' => (0xC8, 768),
        '⋂' => (0xC7, 768),
        '∅' => (0xC6, 823),
        '∀' => (0x22, 713),
        '∃' => (0x24, 549),
        '∧' => (0xD9, 603),
        '∨' => (0xDA, 603),
        '⊥' => (0x5E, 658),
        '∠' => (0xD0, 768),
        '→' => (0xAE, 987),
        '←' => (0xAC, 987),
        '↑' => (0xAD, 603),
        '↓' => (0xAF, 603),
        '↔' => (0xAB, 1042),
        '⇒' => (0xDE, 987),
        '⇐' => (0xDC, 987),
        '⇔' => (0xDB, 1042),
        '⊕' => (0xC5, 768),
        '⊗' => (0xC4, 768),
        '∗' => (0x2A, 500),
        '⋆' => (0x2A, 500),
        '′' => (0xA2, 247),
        'ℵ' => (0xC0, 823),
        'ℑ' => (0xC1, 686),
        'ℜ' => (0xC2, 795),
        '⟨' => (0xE1, 329),
        '⟩' => (0xF1, 329),
        _ => return None,
    })
}

/// A piece of a character that is drawn with lines. Positions are in
/// parts of the cell: across from its left edge, and down from its top.
enum Piece {
    /// A line through some points.
    Line(&'static [(f32, f32)]),
    /// A rounded corner: from a point, around a corner, to another.
    Corner((f32, f32), (f32, f32), (f32, f32)),
    /// A dot.
    Dot(f32, f32),
    /// A small circle: its middle and how far it reaches across.
    Circle(f32, f32, f32),
}

/// The pieces of a character that is drawn with lines.
fn pieces(character: char) -> Option<&'static [Piece]> {
    use Piece::{Circle, Corner, Dot, Line};
    const MIDDLE: (f32, f32) = (0.5, 0.5);
    Some(match character {
        '─' => &[Line(&[(0.0, 0.5), (1.0, 0.5)])],
        '│' => &[Line(&[(0.5, 0.0), (0.5, 1.0)])],
        '┌' => &[Line(&[(0.5, 1.0), MIDDLE, (1.0, 0.5)])],
        '┐' => &[Line(&[(0.0, 0.5), MIDDLE, (0.5, 1.0)])],
        '└' => &[Line(&[(0.5, 0.0), MIDDLE, (1.0, 0.5)])],
        '┘' => &[Line(&[(0.0, 0.5), MIDDLE, (0.5, 0.0)])],
        '╭' => &[Corner((0.5, 1.0), MIDDLE, (1.0, 0.5))],
        '╮' => &[Corner((0.0, 0.5), MIDDLE, (0.5, 1.0))],
        '╰' => &[Corner((0.5, 0.0), MIDDLE, (1.0, 0.5))],
        '╯' => &[Corner((0.0, 0.5), MIDDLE, (0.5, 0.0))],
        '┤' => &[Line(&[(0.5, 0.0), (0.5, 1.0)]), Line(&[(0.0, 0.5), MIDDLE])],
        '├' => &[Line(&[(0.5, 0.0), (0.5, 1.0)]), Line(&[MIDDLE, (1.0, 0.5)])],
        '╱' => &[Line(&[(0.0, 1.0), (1.0, 0.0)])],
        '╲' => &[Line(&[(0.0, 0.0), (1.0, 1.0)])],
        '║' => &[
            Line(&[(0.3, 0.0), (0.3, 1.0)]),
            Line(&[(0.7, 0.0), (0.7, 1.0)]),
        ],
        '‖' | '∥' => &[
            Line(&[(0.3, 0.1), (0.3, 0.9)]),
            Line(&[(0.7, 0.1), (0.7, 0.9)]),
        ],
        // At the very bottom of its cell and at the very top: the line
        // over a root, and the one under an underlined thing.
        '▁' => &[Line(&[(0.0, 0.98), (1.0, 0.98)])],
        '▔' => &[Line(&[(0.0, 0.02), (1.0, 0.02)])],
        '⌊' => &[Line(&[(0.3, 0.0), (0.3, 0.95), (0.8, 0.95)])],
        '⌋' => &[Line(&[(0.7, 0.0), (0.7, 0.95), (0.2, 0.95)])],
        '⌈' => &[Line(&[(0.3, 1.0), (0.3, 0.05), (0.8, 0.05)])],
        '⌉' => &[Line(&[(0.7, 1.0), (0.7, 0.05), (0.2, 0.05)])],
        '˙' => &[Dot(0.5, 0.2)],
        '⋯' => &[Dot(0.15, 0.55), Dot(0.5, 0.55), Dot(0.85, 0.55)],
        '⋮' => &[Dot(0.5, 0.2), Dot(0.5, 0.5), Dot(0.5, 0.8)],
        '⋱' => &[Dot(0.15, 0.2), Dot(0.5, 0.5), Dot(0.85, 0.8)],
        // The circle of an integral around a closed path; the integral
        // itself is a character of Symbol.
        '∮' => &[Circle(0.5, 0.52, 0.3)],
        // The bar of Planck's constant; the `h` is a slanted letter.
        'ℏ' => &[Line(&[(0.2, 0.33), (0.75, 0.2)])],
        _ => return None,
    })
}

/// The orders that draw a mark over a letter (or, for the line under one,
/// under it). `over` and `under` are how far down the cell the mark and
/// the line go, and `at` gives a point of the cell in points of the paper.
fn mark_strokes(mark: char, over: f32, under: f32, at: &dyn Fn((f32, f32)) -> String) -> String {
    let line = |through: &[(f32, f32)]| {
        let mut path = String::new();
        for (index, &point) in through.iter().enumerate() {
            let order = if index == 0 { "m" } else { "l" };
            path.push_str(&format!("{} {order} ", at(point)));
        }
        format!("{path}S\n")
    };
    let dots = |across: &[f32]| {
        let mut drawn = format!("{} w ", points(DOT_WIDTH));
        for &across in across {
            let point = at((across, over));
            drawn.push_str(&format!("{point} m {point} l S "));
        }
        format!("{drawn}{} w\n", points(STROKE_WIDTH))
    };
    // How far a hat or a wave goes up and down around its row.
    const WAVE: f32 = 0.045;
    match mark {
        '\u{307}' => dots(&[0.5]),
        '\u{308}' => dots(&[0.33, 0.67]),
        '\u{20DB}' => dots(&[0.22, 0.5, 0.78]),
        '\u{302}' => line(&[(0.25, over + WAVE), (0.5, over - WAVE), (0.75, over + WAVE)]),
        '\u{303}' => line(&[
            (0.2, over + WAVE),
            (0.38, over - WAVE),
            (0.62, over + WAVE),
            (0.8, over - WAVE),
        ]),
        '\u{304}' => line(&[(0.2, over), (0.8, over)]),
        '\u{20D7}' => {
            let shaft = line(&[(0.15, over), (0.85, over)]);
            let head = line(&[(0.62, over - WAVE), (0.85, over), (0.62, over + WAVE)]);
            shaft + &head
        }
        '\u{332}' => line(&[(0.05, under), (0.95, under)]),
        _ => String::new(),
    }
}

/// The orders that draw a formula whose top left corner is at `left`,
/// `top` (in points, from the bottom left of the paper), with cells of
/// `cell.0` by `cell.1` points. Characters no font has are counted in
/// `replaced`.
pub(crate) fn ink(
    drawing: &Drawing,
    left: f32,
    top: f32,
    cell: (f32, f32),
    replaced: &mut usize,
) -> Ink {
    let mut ink = Ink::default();
    for (row, cells) in drawing.rows().iter().enumerate() {
        let cell_top = top - row as f32 * cell.1;
        for (col, &content) in cells.iter().enumerate() {
            if content == retro_math::Cell::from(' ') {
                continue;
            }
            // A small character is the full one, smaller and moved.
            let (character, size, rise) = match small_of(content.character) {
                Some((full, Small::Raised)) => (full, FONT_SIZE * SMALL_SIZE, RAISED_BY),
                Some((full, Small::Lowered)) => (full, FONT_SIZE * SMALL_SIZE, -LOWERED_BY),
                None => (content.character, FONT_SIZE, 0.0),
            };
            let baseline = cell_top - BASELINE + rise;
            let cell_left = left + col as f32 * cell.0;
            // A point of the cell, in points on the paper.
            let at = |(across, down): (f32, f32)| {
                format!(
                    "{} {}",
                    points(cell_left + across * cell.0),
                    points(cell_top - down * cell.1)
                )
            };
            let in_courier = |font: usize, character: char, replaced: &mut usize| {
                let byte = encode(character, replaced);
                // Every character of Courier is six tenths of its size
                // wide. A full one fills its cell; a small one goes in
                // the middle of it.
                let x = cell_left + (cell.0 - size * 0.6) / 2.0;
                format!(
                    "/F{font} {} Tf 1 0 0 1 {} {} Tm {} Tj\n",
                    points(size),
                    points(x),
                    points(baseline),
                    literal(&[byte])
                )
            };
            // A character of Symbol, moved `shift` points from the middle
            // of the cell.
            let in_symbol = |(byte, width): (u8, u16), shift: f32| {
                let wide = f32::from(width) * size / 1000.0;
                // Narrowed to the cell if it is wider, centered if not.
                let squeeze = (cell.0 / wide).min(1.0);
                let x = cell_left + (cell.0 - wide * squeeze) / 2.0 + shift;
                let (narrow, back) = if squeeze < 1.0 {
                    (format!("{} Tz ", points(squeeze * 100.0)), " 100 Tz")
                } else {
                    (String::new(), "")
                };
                format!(
                    "/{SYMBOL_FONT} {} Tf {narrow}1 0 0 1 {} {} Tm {} Tj{back}\n",
                    points(size),
                    points(x),
                    points(baseline),
                    literal(&[byte])
                )
            };
            if let Some(mark) = content.mark {
                // Over the letter: higher over a tall one.
                let is_short = character.is_lowercase() && !"bdfhkltβδζθλξ".contains(character);
                let reach = if is_short { SHORT_LETTER } else { TALL_LETTER };
                let over = (BASELINE - reach - 1.1) / cell.1;
                let under = (BASELINE + 1.4) / cell.1;
                ink.strokes.push_str(&mark_strokes(mark, over, under, &at));
            }

            // Several integrals in one cell: the sign, as many times,
            // side by side. One around a closed path: the sign and its
            // circle.
            let integrals: &[f32] = match character {
                '∮' => &[0.0],
                '∬' => &[-1.3, 1.3],
                '∭' => &[-2.3, 0.0, 2.3],
                _ => &[],
            };
            if let Some(integral) = symbol('∫').filter(|_| !integrals.is_empty()) {
                for &shift in integrals {
                    ink.text.push_str(&in_symbol(integral, shift));
                }
                ink.uses_symbol = true;
            }
            // Two letters that are a slanted one of Courier: the second
            // with a bar across, which is one of the pieces below.
            let slanted = match character {
                'ℏ' => Some('h'),
                'ℓ' => Some('l'),
                _ => None,
            };
            if let Some(letter) = slanted {
                ink.text.push_str(&in_courier(3, letter, replaced));
            }
            if let Some(pieces) = pieces(character) {
                for piece in pieces {
                    ink.strokes.push_str(&match *piece {
                        Piece::Line(through) => {
                            let mut path = String::new();
                            for (index, &point) in through.iter().enumerate() {
                                let order = if index == 0 { "m" } else { "l" };
                                path.push_str(&format!("{} {order} ", at(point)));
                            }
                            format!("{path}S\n")
                        }
                        // `c` draws a curve: here one that leaves towards
                        // the corner and arrives from it.
                        Piece::Corner(from, corner, to) => format!(
                            "{} m {} {} {} c S\n",
                            at(from),
                            at(corner),
                            at(corner),
                            at(to)
                        ),
                        // A line of no length with round ends is a dot.
                        Piece::Dot(across, down) => format!(
                            "{} w {} m {} l S {} w\n",
                            points(DOT_WIDTH),
                            at((across, down)),
                            at((across, down)),
                            points(STROKE_WIDTH)
                        ),
                        Piece::Circle(across, down, reach) => {
                            // Four curves, one for each quarter.
                            let (x, y) = (cell_left + across * cell.0, cell_top - down * cell.1);
                            let radius = reach * cell.0;
                            let bend = radius * 0.5523;
                            let point =
                                |dx: f32, dy: f32| format!("{} {}", points(x + dx), points(y + dy));
                            format!(
                                "{} m {} {} {} c {} {} {} c {} {} {} c {} {} {} c S\n",
                                point(radius, 0.0),
                                point(radius, bend),
                                point(bend, radius),
                                point(0.0, radius),
                                point(-bend, radius),
                                point(-radius, bend),
                                point(-radius, 0.0),
                                point(-radius, -bend),
                                point(-bend, -radius),
                                point(0.0, -radius),
                                point(bend, -radius),
                                point(radius, -bend),
                                point(radius, 0.0)
                            )
                        }
                    });
                }
            } else if !integrals.is_empty() || slanted.is_some() {
                // Drawn above.
            } else if let Some(glyph) = symbol(character) {
                ink.text.push_str(&in_symbol(glyph, 0.0));
                ink.uses_symbol = true;
            } else {
                // The sets of numbers are bold capitals, which is what
                // their "blackboard" letters stand for.
                let (font, letter) = match character {
                    'ℂ' => (2, 'C'),
                    'ℍ' => (2, 'H'),
                    'ℕ' => (2, 'N'),
                    'ℙ' => (2, 'P'),
                    'ℚ' => (2, 'Q'),
                    'ℝ' => (2, 'R'),
                    'ℤ' => (2, 'Z'),
                    // "Divides" is the bar of the keyboard.
                    '∣' => (1, '|'),
                    other => (1, other),
                };
                ink.text.push_str(&in_courier(font, letter, replaced));
            }
        }
    }
    ink
}
