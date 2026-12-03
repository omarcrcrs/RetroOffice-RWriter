//! Formulas: from LaTeX, as they are typed, to a drawing made of
//! characters.
//!
//! Retro Office draws everything on a grid of cells, one character to a
//! cell, like a typewriter. A formula is drawn the same way: a fraction
//! is a numerator, a row of `─` and a denominator; an exponent is a small
//! character after its base; a matrix is rows and columns between
//! brackets made of lines and corners.
//!
//! ```text
//!            ▁▁▁▁▁▁▁▁
//!     -b ± ╲╱b² - 4ac
//! x = ───────────────
//!           2a
//! ```
//!
//! The drawing needs nothing from the terminal but characters, so it is
//! the same in every terminal, and it takes whole cells of the page, as
//! everything else does.
//!
//! The work is done in two steps, each in its file:
//!
//! - `parse.rs` reads what was typed into a tree: "a fraction whose top
//!   is a row of three things...".
//! - `layout.rs` turns the tree into rows of characters.
//!
//! `symbols.rs` has the tables of names (`\alpha` is α), and `mathml.rs`
//! writes the tree the way documents keep formulas.
//!
//! Other crates use two things: `draw`, for the page, and `to_mathml`, for
//! the files.

mod layout;
mod mathml;
mod parse;
mod starmath;
mod symbols;

pub use layout::Cell;
pub use mathml::{TEX_ENCODING, to_mathml};
pub use starmath::{STARMATH_ENCODING, from_starmath, is_taller_in_type, to_starmath};
pub use symbols::{Small, small_of};

/// A formula drawn with characters: rows of cells, all the same length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    rows: Vec<Vec<Cell>>,
    baseline: usize,
}

impl Drawing {
    /// How many cells across it is.
    pub fn cols(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    /// Its rows, top to bottom: for each cell, its character and the
    /// mark over it, if it has one.
    pub fn rows(&self) -> &[Vec<Cell>] {
        &self.rows
    }

    /// The row the formula "stands on": the one with the `=` of an
    /// equation, or the bar of a fraction.
    pub fn baseline(&self) -> usize {
        self.baseline
    }

    /// Its rows as text.
    pub fn lines(&self) -> Vec<String> {
        let text = |row: &Vec<Cell>| row.iter().map(Cell::to_string).collect();
        self.rows.iter().map(text).collect()
    }
}

/// Draws a formula written in LaTeX. The error says what is wrong with
/// it, in words for the status bar.
pub fn draw(source: &str) -> Result<Drawing, String> {
    let tree = parse::parse(source)?;
    let block = layout::block(&tree, false);
    let (mut rows, mut baseline) = (block.rows, block.baseline);

    // Blank rows and columns around the drawing are not part of it.
    let is_blank = |row: &Vec<Cell>| row.iter().all(|&cell| cell == Cell::BLANK);
    while rows.last().is_some_and(is_blank) {
        rows.pop();
    }
    let blank_above = rows.iter().take_while(|row| is_blank(row)).count();
    rows.drain(..blank_above);
    baseline = baseline
        .saturating_sub(blank_above)
        .min(rows.len().saturating_sub(1));
    let width = rows.first().map_or(0, Vec::len);
    let filled = |col: usize| {
        rows.iter()
            .any(|row| row.get(col).is_some_and(|&cell| cell != Cell::BLANK))
    };
    let Some(first) = (0..width).find(|&col| filled(col)) else {
        return Err("there is nothing in the formula".to_string());
    };
    let last = (0..width).rfind(|&col| filled(col)).unwrap_or(first);
    for row in &mut rows {
        row.truncate(last + 1);
        row.drain(..first);
    }
    Ok(Drawing { rows, baseline })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{Node, parse};
    use unicode_width::UnicodeWidthChar;

    /// A formula as it is drawn, row by row, without the blanks at the
    /// end of each row.
    fn drawn(source: &str) -> Vec<String> {
        let drawing = draw(source).unwrap_or_else(|problem| panic!("{source}: {problem}"));
        let lines = drawing.lines();
        lines
            .iter()
            .map(|line| line.trim_end().to_string())
            .collect()
    }

    fn problem(source: &str) -> String {
        draw(source).expect_err("the formula should be refused")
    }

    #[test]
    fn letters_digits_and_signs_are_one_row_with_blanks_around_the_signs() {
        assert_eq!(drawn("a+b=c"), ["a + b = c"]);
        assert_eq!(drawn("  a +   b=c "), ["a + b = c"]);
        // A sign with nothing before it belongs to what follows.
        assert_eq!(drawn("-a"), ["-a"]);
        assert_eq!(drawn("a=-b"), ["a = -b"]);
        assert_eq!(drawn("(a+b)(c-d)"), ["(a + b)(c - d)"]);
        assert_eq!(drawn("(-a,+b)"), ["(-a, +b)"]);
        assert_eq!(drawn("2\\pi r"), ["2πr"]);
        assert_eq!(drawn("f:A\\to B"), ["f : A → B"]);
        assert_eq!(drawn("a \\leq b \\neq c \\approx d"), ["a ≤ b ≠ c ≈ d"]);
        assert_eq!(drawn("x \\in \\mathbb{R}"), ["x ∈ ℝ"]);
        assert_eq!(drawn("n! , 50\\%"), ["n!, 50%"]);
        // Dollar signs around a formula are not part of it.
        assert_eq!(drawn("$E = mc$"), ["E = mc"]);
        assert_eq!(drawn("$$a$$"), ["a"]);
    }

    #[test]
    fn greek_letters_and_other_signs_have_names() {
        assert_eq!(drawn("\\alpha\\beta\\gamma\\delta"), ["αβγδ"]);
        assert_eq!(drawn("\\Gamma\\Delta\\Sigma\\Omega"), ["ΓΔΣΩ"]);
        assert_eq!(
            drawn("\\infty \\partial \\nabla \\forall \\exists"),
            ["∞∂∇∀∃"]
        );
        assert_eq!(drawn("a \\cdot b \\times c \\pm d"), ["a · b × c ± d"]);
        assert_eq!(drawn("\\{a, b\\}"), ["{a, b}"]);
        assert_eq!(problem("\\foo"), "\\foo is not known");
        assert_eq!(problem("\\mathbb{x}"), "there is no \\mathbb{x} here");
    }

    #[test]
    fn functions_are_words_with_a_blank_before_what_they_act_on() {
        assert_eq!(drawn("\\sin x"), ["sin x"]);
        assert_eq!(drawn("2\\cos\\theta"), ["2 cos θ"]);
        assert_eq!(drawn("\\sin(x)"), ["sin(x)"]);
        assert_eq!(drawn("\\ln\\ln x"), ["ln ln x"]);
        // A sign with nothing before it belongs to the function.
        assert_eq!(drawn("-\\sin\\theta"), ["-sin θ"]);
        assert_eq!(drawn("\\cos -x"), ["cos -x"]);
        // (Before a fraction it keeps its blank: it would run into the bar.)
        assert_eq!(
            drawn("a = -\\frac{b}{c}"),
            ["      b", "a = - ─", "      c"]
        );
        assert_eq!(drawn("\\operatorname{sinc} x"), ["sinc x"]);
        // Plain words keep their own blanks.
        assert_eq!(drawn("\\text{si } x > 0"), ["si x > 0"]);
        assert_eq!(drawn("v_{\\text{max}}"), ["vₘₐₓ"]);
    }

    #[test]
    fn what_is_raised_or_lowered_is_small_on_its_row_when_it_can_be() {
        assert_eq!(drawn("x^2"), ["x²"]);
        assert_eq!(drawn("x_i"), ["xᵢ"]);
        // The lower one first, whichever was typed first.
        assert_eq!(drawn("x_i^2"), ["xᵢ²"]);
        assert_eq!(drawn("x^2_i"), ["xᵢ²"]);
        assert_eq!(drawn("E = mc^2"), ["E = mc²"]);
        assert_eq!(drawn("x^2 + y^2 = r^2"), ["x² + y² = r²"]);
        assert_eq!(drawn("x^2y"), ["x²y"]);
        assert_eq!(drawn("\\sin^2\\theta"), ["sin² θ"]);
        // Braces say how much is raised.
        assert_eq!(drawn("2^{n+1}"), ["2ⁿ⁺¹"]);
        assert_eq!(drawn("a_{ij} + a_{i,j}"), ["aᵢⱼ + aᵢ,ⱼ"]);
        assert_eq!(drawn("x_1, x_2"), ["x₁, x₂"]);
        assert_eq!(drawn("\\omega_n^2 + A^T + 90^\\circ"), ["ωₙ² + Aᵀ + 90°"]);
        assert_eq!(drawn("e^{-st} + 10^{-3}"), ["e⁻ˢᵗ + 10⁻³"]);

        // One character with no small form, and all of it goes full size
        // on the row above: there is no small `π`, nor a small `/`.
        assert_eq!(drawn("e^{i\\pi} + 1 = 0"), [" iπ", "e  + 1 = 0"]);
        assert_eq!(drawn("e^{-t/RC}"), [" -t/RC", "e"]);
        assert_eq!(drawn("x^{q}"), [" q", "x"]);
        // What is raised there can have its own small characters.
        assert_eq!(drawn("e^{-x^2}"), [" -x²", "e"]);

        // A lowered name with a letter that has no small lowered form is
        // written in small capitals, with a blank before a letter that
        // follows it. Its digits are the small lowered ones.
        assert_eq!(drawn("K_d"), ["Kᴅ"]);
        assert_eq!(drawn("K_p + K_i + K_d"), ["Kₚ + Kᵢ + Kᴅ"]);
        assert_eq!(drawn("V_{CC} = I_C R_C + V_{CE}"), ["Vᴄᴄ = Iᴄ Rᴄ + Vᴄᴇ"]);
        assert_eq!(drawn("v_C(t) + K_d e(t)"), ["vᴄ(t) + Kᴅ e(t)"]);
        assert_eq!(
            drawn("R_z + F_y + x_{ref} + q_{B2}"),
            ["Rᴢ + Fʏ + xʀᴇꜰ + qʙ₂"]
        );
        assert_eq!(drawn("\\omega_d^2 t"), ["ωᴅ²t"]);
        // A name that has neither, as a Greek letter, is written after
        // a `_`, as it is typed.
        assert_eq!(drawn("x_\\alpha + T_{\\theta 1}"), ["x_α + T_θ1"]);
        // What is not a name goes on the row below, with what is raised
        // on the row above.
        assert_eq!(drawn("x_{b+1}"), ["x", " b+1"]);
        assert_eq!(drawn("x_{b+1}^2"), [" 2", "x", " b+1"]);
        assert_eq!(
            problem("x^2^3"),
            "two ^ in a row: braces say what goes with what, as in x^{a^b}"
        );
        assert_eq!(problem("x^"), "something is missing at the end");
    }

    #[test]
    fn a_fraction_is_one_thing_over_another_with_a_bar() {
        assert_eq!(drawn("\\frac{a}{b}"), ["a", "─", "b"]);
        assert_eq!(drawn("\\frac12"), ["1", "─", "2"]);
        assert_eq!(drawn("\\frac{x+1}{2}"), ["x + 1", "─────", "  2"]);
        // The bar is on the row of what stands beside the fraction, and
        // a blank keeps it from touching.
        assert_eq!(drawn("y = \\frac{a}{b}x"), ["    a", "y = ─ x", "    b"]);
        assert_eq!(drawn("\\frac{a}{b}\\frac{c}{d}"), ["a  c", "─  ─", "b  d"]);
        assert_eq!(
            drawn("\\frac{1}{1+\\frac{1}{x}}"),
            ["  1", "─────", "    1", "1 + ─", "    x"]
        );
        assert_eq!(draw("\\frac{a}{b}").unwrap().baseline(), 1);
        assert_eq!(problem("\\frac{a}"), "something is missing at the end");
    }

    #[test]
    fn a_root_has_its_sign_and_a_line_over_what_it_covers() {
        assert_eq!(drawn("\\sqrt{x}"), ["  ▁", "╲╱x"]);
        assert_eq!(drawn("\\sqrt{x+1}"), ["  ▁▁▁▁▁", "╲╱x + 1"]);
        assert_eq!(drawn("\\sqrt 2"), ["  ▁", "╲╱2"]);
        assert_eq!(drawn("\\sqrt{b^2 - 4ac}"), ["  ▁▁▁▁▁▁▁▁", "╲╱b² - 4ac"]);
        assert_eq!(drawn("\\sqrt[3]{x}"), ["3 ▁", "╲╱x"]);
        assert_eq!(drawn("\\sqrt[10]{x}"), ["10 ▁", " ╲╱x"]);
        // Over more than one row the sign is as tall as they are.
        assert_eq!(
            drawn("\\sqrt{\\frac{a}{b}}"),
            ["    ▁▁▁", "   ╱ a", "  ╱  ─", "╲╱   b"]
        );
        assert_eq!(drawn("\\sqrt{\\sqrt{x}}"), ["   ▁▁▁", "  ╱  ▁", "╲╱ ╲╱x"]);
        assert_eq!(
            drawn("\\sqrt[n]{\\frac{a}{b}}"),
            ["    ▁▁▁", "   ╱ a", "n ╱  ─", "╲╱   b"]
        );
        assert_eq!(problem("\\sqrt[3{x}"), "the [ of \\sqrt is never closed");
    }

    #[test]
    fn the_formula_of_the_roots_of_a_quadratic() {
        assert_eq!(
            drawn("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}"),
            [
                "           ▁▁▁▁▁▁▁▁",
                "    -b ± ╲╱b² - 4ac",
                "x = ───────────────",
                "          2a",
            ]
        );
        assert_eq!(
            draw("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}")
                .unwrap()
                .baseline(),
            2
        );
    }

    #[test]
    fn sums_and_limits_have_theirs_under_and_over() {
        // The sign of a sum is the capital letter: every font has it.
        assert_eq!(drawn("\\sum_{k=1}^{n} k"), [" n", " Σ k", "k=1"]);
        assert_eq!(drawn("\\sum_{k=1}^n k^2"), [" n", " Σ k²", "k=1"]);
        assert_eq!(drawn("\\prod_i a_i"), ["Π aᵢ", "i"]);
        assert_eq!(drawn("\\coprod_i \\bigcup_i A_i"), ["∐ ⋃ Aᵢ", "i i"]);
        assert_eq!(
            drawn("\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1"),
            ["    sin x", "lim ───── = 1", "x→0   x"]
        );
        assert_eq!(drawn("\\max_i x_i"), ["max xᵢ", " i"]);
        assert_eq!(drawn("2\\sum_k a_k"), ["2 Σ aₖ", "  k"]);
        // Limits side by side do not run into each other.
        assert_eq!(
            drawn("\\lim_{T\\to\\infty} \\sum_{k=0}^{n} a_k"),
            ["     n", "lim  Σ aₖ", "T→∞ k=0"]
        );
    }

    #[test]
    fn an_integral_is_a_stroke_three_rows_tall_with_its_limits_at_its_ends() {
        assert_eq!(drawn("\\int f(x)\\,dx"), ["╭", "│ f(x) dx", "╯"]);
        assert_eq!(
            drawn("\\int_0^\\infty e^{-x}\\,dx = 1"),
            ["╭∞", "│ e⁻ˣ dx = 1", "╯0"]
        );
        assert_eq!(draw("\\int_a^b f").unwrap().baseline(), 1);
        // With one limit, or with a long one.
        assert_eq!(drawn("\\int_a f"), ["╭", "│ f", "╯a"]);
        assert_eq!(drawn("\\int_{-\\infty}^{\\infty} f"), ["╭∞", "│  f", "╯-∞"]);
        // Beside a fraction, the three rows are the three of the fraction.
        assert_eq!(drawn("\\int \\frac{dx}{x}"), ["╭ dx", "│ ──", "╯ x"]);
        // Two and three are as many strokes, and the closed one has a
        // ring in its middle.
        assert_eq!(drawn("\\iint_D f\\,dA"), ["╭╭", "││ f dA", "╯╯D"]);
        assert_eq!(drawn("\\iiint_V f"), ["╭╭╭", "│││ f", "╯╯╯V"]);
        assert_eq!(drawn("\\oint_C \\vec{F}"), ["╭", "Φ F\u{20D7}", "╯C"]);
        // A limit of several rows does not break the stroke.
        assert_eq!(
            drawn("\\int_0^{\\frac{a}{b}} f"),
            ["  a", "╭ ─", "│ b", "│   f", "╯0"]
        );
    }

    #[test]
    fn brackets_grow_to_the_height_of_what_they_hold() {
        // Around one row they are the ordinary characters.
        assert_eq!(drawn("\\left( x \\right)"), ["(x)"]);
        assert_eq!(drawn("\\left[ x \\right]"), ["[x]"]);
        assert_eq!(drawn("\\left| x \\right|"), ["|x|"]);
        // Around more, lines and corners.
        assert_eq!(
            drawn("\\left(\\frac{a}{b}\\right)"),
            ["╭ a ╮", "│ ─ │", "╰ b ╯"]
        );
        assert_eq!(
            drawn("\\left[\\frac{a}{b}\\right]"),
            ["┌ a ┐", "│ ─ │", "└ b ┘"]
        );
        assert_eq!(
            drawn("\\left\\{\\frac{a}{b}\\right\\}"),
            ["╭ a ╮", "┤ ─ ├", "╰ b ╯"]
        );
        assert_eq!(
            drawn("\\left|\\frac{a}{b}\\right|"),
            ["│ a │", "│ ─ │", "│ b │"]
        );
        assert_eq!(
            drawn("\\left\\langle\\frac{a}{b}\\right\\rangle"),
            ["╱ a ╲", "╱ ─ ╲", "╲ b ╱"]
        );
        assert_eq!(
            drawn("\\left\\lfloor\\frac{a}{b}\\right\\rceil"),
            ["│ a ┐", "│ ─ │", "└ b │"]
        );
        // What is raised after a tall thing starts at its top row, and
        // what is lowered at its bottom row. A dot is "no bracket".
        assert_eq!(
            drawn("\\left(\\frac{a}{b}\\right)^2"),
            ["╭ a ╮²", "│ ─ │", "╰ b ╯"]
        );
        assert_eq!(
            drawn("\\left.\\frac{df}{dx}\\right|_{x=0}"),
            ["df │", "── │", "dx │ₓ₌₀"]
        );
        assert_eq!(problem("\\left( x"), "a \\left without its \\right");
        assert_eq!(problem("x \\right)"), "a \\right without its \\left");
        assert_eq!(
            problem("\\left x \\right)"),
            "\\left and \\right take a bracket: ( ) [ ] \\{ \\} | or ."
        );
    }

    #[test]
    fn a_mark_shares_the_cell_of_one_letter_and_has_a_row_over_several() {
        // One letter and its mark are one cell: the letter and then the
        // character of Unicode that is drawn over what is before it.
        assert_eq!(drawn("\\dot{x}"), ["x\u{307}"]);
        assert_eq!(drawn("\\ddot{\\theta}"), ["θ\u{308}"]);
        assert_eq!(drawn("\\dddot{x}"), ["x\u{20DB}"]);
        assert_eq!(drawn("\\hat{x}"), ["x\u{302}"]);
        assert_eq!(drawn("\\tilde{x}"), ["x\u{303}"]);
        assert_eq!(drawn("\\bar{x}"), ["x\u{304}"]);
        assert_eq!(drawn("\\underline{c}"), ["c\u{332}"]);
        assert_eq!(drawn("\\vec{F} = m\\vec{a}"), ["F\u{20D7} = ma\u{20D7}"]);
        let drawing = draw("\\dot{x}y").unwrap();
        assert_eq!((drawing.cols(), drawing.rows().len()), (2, 1));
        assert_eq!(
            drawing.rows()[0],
            [
                Cell {
                    character: 'x',
                    mark: Some('\u{307}')
                },
                Cell::from('y')
            ]
        );
        assert_eq!(
            drawn("\\ddot{x} + 2\\zeta\\omega_n\\dot{x} + \\omega_n^2 x = 0"),
            ["x\u{308} + 2ζωₙx\u{307} + ωₙ²x = 0"]
        );
        // Over several letters, and over one that has a mark already, the
        // mark is on a row of its own.
        assert_eq!(drawn("\\overline{abc}"), ["▁▁▁", "abc"]);
        assert_eq!(drawn("\\overrightarrow{AB}"), ["─→", "AB"]);
        assert_eq!(drawn("\\underline{abc}"), ["abc", "▔▔▔"]);
        assert_eq!(drawn("\\widehat{ab}"), ["^", "ab"]);
        assert_eq!(drawn("\\hat{\\hat{x}}"), ["^", "x\u{302}"]);
    }

    #[test]
    fn a_matrix_is_rows_and_columns_between_brackets() {
        assert_eq!(
            drawn("\\begin{matrix} a & b \\\\ c & d \\end{matrix}"),
            ["a  b", "c  d"]
        );
        assert_eq!(
            drawn("A = \\begin{bmatrix} a & b \\\\ c & d \\end{bmatrix}"),
            ["A = ┌ a  b ┐", "    └ c  d ┘"]
        );
        assert_eq!(
            drawn("\\begin{pmatrix} 1 & 0 & 0 \\\\ 0 & 1 & 0 \\\\ 0 & 0 & 1 \\end{pmatrix}"),
            ["╭ 1  0  0 ╮", "│ 0  1  0 │", "╰ 0  0  1 ╯"]
        );
        assert_eq!(
            drawn("\\begin{vmatrix} a & b \\\\ c & d \\end{vmatrix} = ad - bc"),
            ["│ a  b │ = ad - bc", "│ c  d │"]
        );
        // Each column is as wide as its widest cell, and cells are in
        // the middle of their column.
        assert_eq!(
            drawn("\\begin{bmatrix} 100 & 2 \\\\ 3 & 4000 \\end{bmatrix}"),
            ["┌ 100   2   ┐", "└  3   4000 ┘"]
        );
        // A tall row is kept apart from its neighbors by a blank row.
        assert_eq!(
            drawn("\\begin{pmatrix} \\frac{1}{2} & 0 \\\\ 0 & 1 \\end{pmatrix}"),
            [
                "╭ 1     ╮",
                "│ ─   0 │",
                "│ 2     │",
                "│       │",
                "╰ 0   1 ╯"
            ]
        );
        // A row with fewer cells has blanks for the rest, and a `\\`
        // after the last row adds none.
        assert_eq!(
            drawn("\\begin{bmatrix} a & b \\\\ c \\\\ \\end{bmatrix}"),
            ["┌ a  b ┐", "└ c    ┘"]
        );
        assert_eq!(drawn("\\binom{n}{k}"), ["╭ n ╮", "╰ k ╯"]);
        assert_eq!(
            problem("\\begin{matrix} a \\end{pmatrix}"),
            "\\begin{matrix} is closed by \\end{pmatrix}"
        );
        assert_eq!(
            problem("\\begin{matrix} a"),
            "\\begin{matrix} without its \\end{matrix}"
        );
        assert_eq!(
            problem("\\begin{foo} a \\end{foo}"),
            "\\begin{foo} is not known"
        );
        assert_eq!(problem("a \\end{matrix}"), "an \\end without its \\begin");
    }

    #[test]
    fn the_cases_of_a_function_hang_from_a_brace() {
        // Two cases have a row between them: the point of the brace.
        assert_eq!(
            drawn("|x| = \\begin{cases} x & x \\geq 0 \\\\ -x & x < 0 \\end{cases}"),
            ["      ╭ x   x ≥ 0", "|x| = ┤", "      ╰ -x  x < 0"]
        );
        assert_eq!(
            drawn("f(x) = \\begin{cases} x^2 & x \\geq 0 \\\\ -x & x < 0 \\end{cases}"),
            ["       ╭ x²  x ≥ 0", "f(x) = ┤", "       ╰ -x  x < 0"]
        );
        // Three have their middle one there.
        assert_eq!(
            drawn("\\begin{cases} a \\\\ b \\\\ c \\end{cases}"),
            ["╭ a", "┤ b", "╰ c"]
        );
    }

    #[test]
    fn lines_of_equations_meet_at_their_ampersands() {
        assert_eq!(drawn("a &= b + c \\\\ &= d"), ["a = b + c", "  = d"]);
        assert_eq!(
            drawn("\\begin{aligned} x + y &= 10 \\\\ x &= 4 \\end{aligned}"),
            ["x + y = 10", "    x = 4"]
        );
        assert_eq!(drawn("a \\\\ bcd"), ["  a", "bcd"]);
        assert_eq!(
            problem("\\frac{a & b}{c}"),
            "& and \\\\ cannot be inside braces or brackets"
        );
    }

    #[test]
    fn what_is_wrong_with_a_formula_is_said_in_words() {
        assert_eq!(problem(""), "there is nothing in the formula");
        assert_eq!(problem("   "), "there is nothing in the formula");
        assert_eq!(problem("{}"), "there is nothing in the formula");
        assert_eq!(problem("x^{2"), "a { is never closed");
        assert_eq!(problem("x}"), "a } without its {");
        assert_eq!(problem("\\"), "a \\ with nothing after it");
        assert_eq!(problem("\\?"), "\\? is not known");
        assert_eq!(problem("\\text x"), "\\text takes its words in braces");
        // A formula is one character to a cell.
        assert_eq!(problem("日"), "日 cannot be written in a formula");
        assert_eq!(problem("\\text{日本}"), "日 cannot be written in a formula");
    }

    #[test]
    fn spaces_can_be_asked_for_and_sizes_are_taken_as_said() {
        assert_eq!(drawn("a\\,b"), ["a b"]);
        assert_eq!(drawn("a\\quad b"), ["a  b"]);
        assert_eq!(drawn("a\\qquad b"), ["a    b"]);
        assert_eq!(drawn("a\\!b"), ["ab"]);
        // Nothing is added next to a space that was asked for.
        assert_eq!(drawn("a\\,+\\,b"), ["a + b"]);
        assert_eq!(
            drawn("\\displaystyle\\sum\\limits_k \\big( a \\big)"),
            ["Σ(a)", "k"]
        );
        assert_eq!(drawn("\\mathbf{F} = m\\mathbf{a}"), ["F = ma"]);
    }

    #[test]
    fn every_row_of_a_drawing_is_as_long_as_the_others_and_every_cell_is_one_cell() {
        let sources = [
            "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}",
            "\\sum_{k=1}^{n} k^2 = \\frac{n(n+1)(2n+1)}{6}",
            "\\left\\{ \\frac{a}{b} \\right\\} \\left\\langle x \\right\\rangle \\|x\\|",
            "\\begin{Vmatrix} a & b \\\\ c & d \\end{Vmatrix}",
            "\\sqrt[3]{\\frac{\\alpha}{\\beta}} \\dddot{x} \\underline{\\hat{y}}",
            "\\iint \\iiint \\oint \\bigcup \\bigcap \\coprod \\prod",
            "\\ldots \\cdots \\vdots \\ddots \\prime \\hbar \\ell \\Re \\Im \\aleph \\triangle \\star",
            "\\simeq \\cong \\ni \\supseteq \\mapsto \\Leftrightarrow \\lceil x \\rceil \\lfloor y \\rfloor",
            "\\hat{x} \\tilde{y} \\bar{z} \\vec{F} \\dot{q} \\ddot{q} \\dddot{s} \\underline{c}",
            "x^{0123456789+-=()abcdefghijklmnoprstuvwxyz} y^{ABDEGHIJKLMNOPRTUVW\\beta\\gamma\\delta\\theta\\phi\\chi}",
            "x_{0123456789+-=()aehijklmnoprstuvx\\beta\\gamma\\rho\\phi\\chi} 90^\\circ a_{i,j}",
            "x_{ABCDEFGHIJKLMNOPQRSTUVWXYZ} y_{bcdfgqwyz}",
        ];
        for source in sources {
            let drawing = draw(source).unwrap();
            assert!(drawing.cols() > 0 && !drawing.rows().is_empty(), "{source}");
            assert!(drawing.baseline() < drawing.rows().len(), "{source}");
            for row in drawing.rows() {
                assert_eq!(row.len(), drawing.cols(), "{source}");
                for cell in row {
                    assert_eq!(cell.character.width(), Some(1), "{cell:?} in {source}");
                    // A mark takes no room of its own.
                    let mark = cell.mark.map(|mark| mark.width());
                    assert!(matches!(mark, None | Some(Some(0))), "{cell:?} in {source}");
                }
            }
        }
    }

    #[test]
    fn a_formula_is_read_into_a_tree_of_its_parts() {
        let tree = parse("\\frac{a}{2}").unwrap();
        assert_eq!(
            tree,
            Node::Fraction {
                over: Box::new(Node::Symbol('a')),
                under: Box::new(Node::Symbol('2')),
            }
        );
        // What comes after `^` hangs on the part before it.
        let tree = parse("x^2 y").unwrap();
        let raised = Node::Scripts {
            base: Box::new(Node::Symbol('x')),
            below: None,
            above: Some(Box::new(Node::Symbol('2'))),
        };
        assert_eq!(tree, Node::Row(vec![raised, Node::Symbol('y')]));
    }
}
