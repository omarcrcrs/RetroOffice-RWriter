//! A formula in the notation of LibreOffice Math.
//!
//! LibreOffice keeps every formula twice in a file: as MathML, which is the
//! standard, and as the text it was typed with in its own notation, in an
//! annotation next to the MathML. When that text is there, LibreOffice
//! reads the text and nothing else. So this is the one way to have a
//! formula set in type there exactly as if it had been written there: its
//! reading of MathML drops the marks over letters, for one.
//!
//! The notation is close to how a formula is read aloud: `{a} over {b}` is
//! a fraction, `sqrt{x}` a root, `x^{2}` a power, `sum from{k} to{n}` a sum
//! with its limits, `left( ... right)` brackets that grow.
//!
//! Two things in it need care, and most of this file is that care:
//!
//! - A sign that goes between two things, as `=` or `+`, must have the two
//!   things. `= b` alone is a mistake to LibreOffice, which marks it with a
//!   red `¿`. Where one is missing, an empty group `{}` stands for it.
//! - Brackets must come in pairs. `[0, 1)` is a mistake too. A bracket
//!   with no pair is written as text, in quotes, where anything goes.
//!
//! The text ends with a note that LibreOffice does not show: the LaTeX
//! the formula was written with. LibreOffice keeps the text to the letter
//! when it saves a document, the note with it, and that is how a formula
//! comes back from there as it was typed here.

use crate::parse::{Columns, Mark, Node, Role, parse};
use crate::symbols::{Class, class_of};

/// How the annotation that holds this notation names its language.
pub const STARMATH_ENCODING: &str = "StarMath 5.0";

/// What starts the note with the LaTeX. `%%` starts a comment that goes
/// on to the end of the line.
const NOTE: &str = "%%tex: ";

/// A formula written in LaTeX, in the notation of LibreOffice, with the
/// LaTeX itself in a note at the end.
pub fn to_starmath(source: &str) -> Result<String, String> {
    let tree = parse(source)?;
    let formula = match &tree {
        Node::Row(items) => row(items),
        other => row(std::slice::from_ref(other)),
    };
    Ok(format!("{formula} {NOTE}{source}"))
}

/// The LaTeX of a formula in the notation of LibreOffice, if it is one of
/// ours and it is as we wrote it.
///
/// A formula that was changed in LibreOffice still has the note, with the
/// LaTeX of what it was before. So the note is believed only when writing
/// its LaTeX again gives the very text that is there.
pub fn from_starmath(text: &str) -> Option<String> {
    let text = text.trim();
    // The note starts where its mark is; a formula could have the mark in
    // its own text, so every place is tried.
    text.match_indices(NOTE).find_map(|(at, _)| {
        let source = text[at + NOTE.len()..].trim();
        (to_starmath(source).ok()?.trim() == text).then(|| source.to_string())
    })
}

/// Whether LibreOffice sets a formula taller than the room its drawing
/// with characters takes, which is `rows` lines of the page.
///
/// A drawing is nearly always the taller of the two: a fraction is three
/// whole lines of the page here and less than two and a half there. The
/// other way round happens with what is one line here and more than one
/// there (measured with LibreOffice 24.2, at its 12 points):
///
/// - the rows of a matrix: each is a line here, 12 points, and 15 there;
/// - the sign of a sum, one cell here and tall there. (An integral is
///   three rows here, which is more than it is there.)
///
/// A point or two more does not count: any formula of one line is that
/// much taller there, and it does no harm (see `fodt.rs`).
pub fn is_taller_in_type(source: &str, rows: usize) -> bool {
    /// What may hang out of the room.
    const SLACK: f32 = 3.0;
    let Ok(tree) = parse(source) else {
        return false;
    };
    tallest(&tree) > rows as f32 * 12.0 + SLACK
}

/// The height in points, in LibreOffice, of the tallest of the parts of a
/// formula that are taller there than here.
fn tallest(node: &Node) -> f32 {
    const MATRIX_ROW: f32 = 15.25;
    const SUM: f32 = 16.6;
    const INTEGRAL: f32 = 18.2;
    const LIMIT: f32 = 8.0;
    let of = |node: &Option<Box<Node>>| node.as_deref().map_or(0.0, tallest);
    let large = |sign: char| match sign {
        '∫' | '∬' | '∭' | '∮' => INTEGRAL,
        _ => SUM,
    };
    match node {
        Node::Symbol(_) | Node::Word { .. } | Node::Space(_) => 0.0,
        Node::Large(sign) => large(*sign),
        Node::Row(items) => items.iter().map(tallest).fold(0.0, f32::max),
        Node::Fraction { over, under } => tallest(over).max(tallest(under)),
        Node::Root { index, inside } => of(index).max(tallest(inside)),
        Node::Scripts { base, below, above } => {
            let own = match **base {
                // The sign with what it has under and over it.
                Node::Large(sign) => {
                    let limits = usize::from(below.is_some()) + usize::from(above.is_some());
                    large(sign) + LIMIT * limits as f32
                }
                _ => tallest(base),
            };
            own.max(of(below)).max(of(above))
        }
        Node::Fenced { inside, .. } | Node::Marked { inside, .. } => tallest(inside),
        Node::Table { rows, .. } => {
            let cells = rows.iter().flatten().map(tallest).fold(0.0, f32::max);
            (rows.len() as f32 * MATRIX_ROW).max(cells)
        }
    }
}

/// A bracket or a bar in a row, and whether it has a pair there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pair {
    /// Not a bracket.
    No,
    /// One with no pair: it is written as text.
    Alone,
    /// One that opens, and where the one that closes it is.
    Opens(usize),
    Closes,
}

/// The bracket that closes one that opens.
fn closing_of(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '⟨' => '⟩',
        '⌊' => '⌋',
        '⌈' => '⌉',
        _ => return None,
    })
}

fn is_bracket(character: char) -> bool {
    matches!(class_of(character), Class::Open | Class::Close) || matches!(character, '|' | '‖')
}

/// Finds the pairs of brackets of a row. A bar opens a pair when the last
/// thing left open is not a bar like it, and closes it when it is.
fn pairs(items: &[Node]) -> Vec<Pair> {
    let mut found = vec![Pair::No; items.len()];
    let mut open: Vec<(usize, char)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Node::Symbol(character) = item else {
            continue;
        };
        if !is_bracket(*character) {
            continue;
        }
        found[index] = Pair::Alone;
        // The one it closes: for a bar, the last thing open if it is a
        // bar like it; for a bracket, the nearest one of its kind, and
        // whatever was opened after that one stays with no pair.
        let start = if matches!(character, '|' | '‖') {
            open.len()
                .checked_sub(1)
                .filter(|&last| open[last].1 == *character)
        } else {
            open.iter()
                .rposition(|&(_, opened)| closing_of(opened) == Some(*character))
        };
        match start {
            Some(start) => {
                found[open[start].0] = Pair::Opens(index);
                found[index] = Pair::Closes;
                open.truncate(start);
            }
            None if closing_of(*character).is_some() || matches!(character, '|' | '‖') => {
                open.push((index, *character));
            }
            None => {}
        }
    }
    found
}

/// Whether a sign goes between two things in LibreOffice's notation, and
/// so must have them.
fn joins(character: char) -> bool {
    matches!(class_of(character), Class::Binary | Class::Relation) || matches!(character, '*' | '/')
}

/// The signs that can also go before one thing alone: `-a`.
fn goes_before_one(character: char) -> bool {
    matches!(character, '+' | '-' | '±' | '∓')
}

/// The next part of a row that is not a blank, from `index` on in the
/// direction given.
fn neighbor(items: &[Node], index: usize, forward: bool) -> Option<usize> {
    let is_part = |at: &usize| !matches!(items[*at], Node::Space(_));
    if forward {
        (index + 1..items.len()).find(is_part)
    } else {
        (0..index).rev().find(is_part)
    }
}

/// Whether what follows a part of a row is something a sign can apply to.
fn has_something_after(items: &[Node], found: &[Pair], index: usize) -> bool {
    let Some(next) = neighbor(items, index, true) else {
        return false;
    };
    match (&items[next], found[next]) {
        (_, Pair::Closes) => false,
        (_, Pair::Opens(_) | Pair::Alone) => true,
        (Node::Symbol(sign), _) if joins(*sign) => goes_before_one(*sign),
        (Node::Symbol(sign), _) => class_of(*sign) != Class::Punctuation,
        _ => true,
    }
}

/// Whether what comes before a part of a row is something a sign can
/// apply to.
fn has_something_before(items: &[Node], found: &[Pair], index: usize) -> bool {
    let Some(last) = neighbor(items, index, false) else {
        return false;
    };
    match (&items[last], found[last]) {
        (_, Pair::Opens(_)) => false,
        (_, Pair::Closes | Pair::Alone) => true,
        // A sign before this one has already put a group after itself.
        (Node::Symbol(sign), _) => class_of(*sign) != Class::Punctuation,
        _ => true,
    }
}

/// Parts side by side, with a blank between them.
fn row(items: &[Node]) -> String {
    let found = pairs(items);
    let mut words: Vec<String> = Vec::new();
    let mut number = String::new();
    for (index, item) in items.iter().enumerate() {
        // Digits that follow one another are one number, and a point
        // between two digits is part of it.
        let digit = match item {
            Node::Symbol(character) if character.is_ascii_digit() => Some(*character),
            Node::Symbol('.')
                if !number.is_empty()
                    && matches!(items.get(index + 1), Some(Node::Symbol(next)) if next.is_ascii_digit()) =>
            {
                Some('.')
            }
            _ => None,
        };
        if let Some(digit) = digit {
            number.push(digit);
            continue;
        }
        if !number.is_empty() {
            words.push(std::mem::take(&mut number));
        }
        let after = || has_something_after(items, &found, index);
        let nothing = || "{}".to_string();
        match (item, found[index]) {
            (Node::Symbol(bracket), Pair::Alone) => words.push(quoted(&bracket.to_string())),
            (Node::Symbol(bracket), Pair::Opens(end)) => {
                words.push(bracket_name(*bracket, true).to_string());
                // Brackets with nothing in them hold an empty group.
                if neighbor(items, index, true) == Some(end) {
                    words.push(nothing());
                }
            }
            (Node::Symbol(bracket), Pair::Closes) => {
                words.push(bracket_name(*bracket, false).to_string());
            }
            (Node::Symbol(sign), _) if joins(*sign) => {
                if !goes_before_one(*sign) && !has_something_before(items, &found, index) {
                    words.push(nothing());
                }
                words.push(sign_name(*sign));
                if !after() {
                    words.push(nothing());
                }
            }
            (Node::Symbol(sign), _) => words.push(sign_name(*sign)),
            // The sign of a sum applies to what follows it.
            (Node::Large(sign), _) => {
                words.push(large(*sign, None, None));
                if large_name(*sign).is_some() && !after() {
                    words.push(nothing());
                }
            }
            (Node::Scripts { base, below, above }, _) => match &**base {
                Node::Large(sign) => {
                    words.push(large(*sign, below.as_deref(), above.as_deref()));
                    if large_name(*sign).is_some() && !after() {
                        words.push(nothing());
                    }
                }
                _ => words.push(scripts(base, below.as_deref(), above.as_deref())),
            },
            (other, _) => words.push(part(other)),
        }
    }
    if !number.is_empty() {
        words.push(number);
    }
    words.join(" ")
}

/// A part as one thing: between braces, which LibreOffice does not show.
fn group(node: &Node) -> String {
    let inside = match node {
        Node::Row(items) => row(items),
        other => row(std::slice::from_ref(other)),
    };
    format!("{{{inside}}}")
}

/// A part that is not a sign nor a bracket: those need to know what is
/// around them, and `row` writes them.
fn part(node: &Node) -> String {
    match node {
        Node::Row(_) => group(node),
        Node::Symbol(_) | Node::Large(_) | Node::Scripts { .. } => row(std::slice::from_ref(node)),
        Node::Word { text, role } => match role {
            Role::Function if is_known_function(text) => text.clone(),
            Role::Text | Role::Function | Role::Limit => quoted(text),
        },
        Node::Space(cells) => match cells {
            // A thin blank and a wide one.
            0 | 1 => "`".to_string(),
            cells => vec!["~"; cells / 2].join(" "),
        },
        Node::Fraction { over, under } => {
            format!("{{{} over {}}}", group(over), group(under))
        }
        Node::Root {
            index: None,
            inside,
        } => format!("sqrt{}", group(inside)),
        Node::Root {
            index: Some(index),
            inside,
        } => format!("nroot{}{}", group(index), group(inside)),
        Node::Fenced {
            open,
            close,
            inside,
        } => {
            let name = |bracket: &Option<char>, opens: bool| match bracket {
                Some(bracket) => bracket_name(*bracket, opens),
                None => "none",
            };
            format!(
                "left {} {} right {}",
                name(open, true),
                group(inside),
                name(close, false)
            )
        }
        Node::Marked { mark, inside } => {
            // Over one letter, the mark is the size of the letter; over
            // more, it is as long as they are.
            let is_long = !matches!(**inside, Node::Symbol(_));
            let name = match (mark, is_long) {
                (Mark::Hat, false) => "hat",
                (Mark::Hat, true) => "widehat",
                (Mark::Tilde, false) => "tilde",
                (Mark::Tilde, true) => "widetilde",
                (Mark::Bar, false) => "bar",
                (Mark::Bar, true) => "overline",
                (Mark::Arrow, false) => "vec",
                (Mark::Arrow, true) => "widevec",
                (Mark::Dot, _) => "dot",
                (Mark::TwoDots, _) => "ddot",
                (Mark::ThreeDots, _) => "dddot",
                (Mark::Under, _) => "underline",
            };
            format!("{name} {}", group(inside))
        }
        Node::Table { rows, columns } => {
            // Every row has as many cells as the longest.
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            let rows: Vec<String> = rows
                .iter()
                .map(|cells| {
                    let cells: Vec<String> = (0..width)
                        .map(|column| {
                            let cell = cells.get(column).map_or("{}".to_string(), group);
                            match columns {
                                Columns::Centered => cell,
                                Columns::Left => format!("alignl {cell}"),
                                Columns::Pairs if column % 2 == 0 => format!("alignr {cell}"),
                                Columns::Pairs => format!("alignl {cell}"),
                            }
                        })
                        .collect();
                    cells.join(" # ")
                })
                .collect();
            format!("matrix{{{}}}", rows.join(" ## "))
        }
    }
}

/// A part with something lower after it, higher, or both.
fn scripts(base: &Node, below: Option<&Node>, above: Option<&Node>) -> String {
    // Under and over the name of a limit; lower and higher after anything
    // else.
    let goes_under = matches!(
        base,
        Node::Word {
            role: Role::Limit,
            ..
        }
    );
    let (lower, higher) = if goes_under {
        (" csub", " csup")
    } else {
        ("_", "^")
    };
    let base = match base {
        Node::Symbol(character) if !joins(*character) && !is_bracket(*character) => {
            sign_name(*character)
        }
        Node::Word { .. } => part(base),
        other => group(other),
    };
    let mut out = base;
    if let Some(below) = below {
        out.push_str(&format!("{lower}{}", group(below)));
    }
    if let Some(above) = above {
        out.push_str(&format!("{higher}{}", group(above)));
    }
    out
}

/// The name LibreOffice has for the sign of a sum or an integral, if it
/// has one: those apply to what follows them.
fn large_name(sign: char) -> Option<&'static str> {
    Some(match sign {
        '∑' => "sum",
        '∏' => "prod",
        '∐' => "coprod",
        '∫' => "int",
        '∬' => "iint",
        '∭' => "iiint",
        '∮' => "lint",
        _ => return None,
    })
}

/// The sign of a sum, with what goes under and over it.
fn large(sign: char, below: Option<&Node>, above: Option<&Node>) -> String {
    let (mut out, lower, higher) = match large_name(sign) {
        Some(name) => (name.to_string(), " from", " to"),
        // One with no name is a character like any other, with what it
        // has under and over it in the middle.
        None => (sign.to_string(), " csub", " csup"),
    };
    if let Some(below) = below {
        out.push_str(&format!("{lower}{}", group(below)));
    }
    if let Some(above) = above {
        out.push_str(&format!("{higher}{}", group(above)));
    }
    out
}

/// The name of a bracket: of one that opens or of one that closes.
fn bracket_name(bracket: char, opens: bool) -> &'static str {
    match bracket {
        '(' => "(",
        ')' => ")",
        '[' => "[",
        ']' => "]",
        '{' => "lbrace",
        '}' => "rbrace",
        '⟨' => "langle",
        '⟩' => "rangle",
        '⌊' => "lfloor",
        '⌋' => "rfloor",
        '⌈' => "lceil",
        '⌉' => "rceil",
        '|' if opens => "lline",
        '|' => "rline",
        '‖' if opens => "ldline",
        '‖' => "rdline",
        _ => "none",
    }
}

/// How one character is written: by its name if LibreOffice has one for
/// it, as it is if it means nothing else there, and as text if it does.
fn sign_name(character: char) -> String {
    let name = match character {
        '×' => "times",
        '·' => "cdot",
        '÷' => "div",
        '±' => "+-",
        '∓' => "-+",
        '∘' => "circ",
        '∗' => "*",
        '⊕' => "oplus",
        '⊗' => "otimes",
        '∪' => "union",
        '∩' => "intersection",
        '∧' => "and",
        '∨' => "or",
        '≤' => "<=",
        '≥' => ">=",
        '≠' => "<>",
        '≈' => "approx",
        '≡' => "equiv",
        '∼' => "sim",
        '≃' => "simeq",
        '∝' => "prop",
        '≪' => "<<",
        '≫' => ">>",
        '∈' => "in",
        '∉' => "notin",
        '∋' => "owns",
        '⊂' => "subset",
        '⊆' => "subseteq",
        '⊃' => "supset",
        '⊇' => "supseteq",
        '⊥' => "ortho",
        '∥' => "parallel",
        '∣' => "divides",
        '→' => "toward",
        '⇒' => "drarrow",
        '⇐' => "dlarrow",
        '⇔' => "dlrarrow",
        '∞' => "infinity",
        '∂' => "partial",
        '∇' => "nabla",
        '∀' => "forall",
        '∃' => "exists",
        '∅' => "emptyset",
        '…' => "dotslow",
        '⋯' => "dotsaxis",
        '⋮' => "dotsvert",
        '⋱' => "dotsdown",
        'ℏ' => "hbar",
        'ℂ' => "setC",
        'ℕ' => "setN",
        'ℚ' => "setQ",
        'ℝ' => "setR",
        'ℤ' => "setZ",
        // These mean something of their own in the notation.
        '%' | '#' | '&' | '^' | '_' | '~' | '`' | '"' => {
            return quoted(&character.to_string());
        }
        '\\' => BACKSLASH,
        other => return other.to_string(),
    };
    name.to_string()
}

/// The functions LibreOffice knows by name. Any other is written as text,
/// which looks the same.
fn is_known_function(name: &str) -> bool {
    matches!(
        name,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sinh"
            | "cosh"
            | "tanh"
            | "coth"
            | "arcsin"
            | "arccos"
            | "arctan"
            | "ln"
            | "log"
            | "exp"
    )
}

/// What is written for a backslash: the sign of "this set without that
/// one", which looks the same. A backslash itself cannot be written: even
/// in text it changes what the character after it means.
const BACKSLASH: &str = "∖";

/// Plain text: between quotes, where a character means only itself. The
/// two that cannot be there, the quote and the backslash, are written
/// with others that look like them.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "''").replace('\\', BACKSLASH))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formula alone, without the note.
    fn written(source: &str) -> String {
        let whole = to_starmath(source).unwrap();
        let (formula, note) = whole.split_once(" %%tex: ").expect("the note");
        assert_eq!(note, source);
        formula.to_string()
    }

    #[test]
    fn a_formula_is_written_as_libreoffice_reads_it_aloud() {
        assert_eq!(written("x = \\frac{a}{b}"), "x = {{a} over {b}}");
        assert_eq!(written("\\sqrt{x} + \\sqrt[3]{y}"), "sqrt{x} + nroot{3}{y}");
        assert_eq!(written("x_i^2 + e^{-x}"), "x_{i}^{2} + e^{- x}");
        assert_eq!(written("12.5 \\alpha"), "12.5 α");
        assert_eq!(written("\\sin^2 x + \\sec x"), "sin^{2} x + \"sec\" x");
        assert_eq!(
            written("a \\leq b \\neq c \\to \\infty"),
            "a <= b <> c toward infinity"
        );
        assert_eq!(
            written("x \\in \\mathbb{R} \\text{ si } x > 0"),
            "x in setR \" si \" x > 0"
        );
        assert_eq!(written("a \\, b \\quad c"), "a ` b ~ c");
        assert_eq!(written("50\\%"), "50 \"%\"");
        // Neither a quote nor a backslash can be written as they are.
        assert_eq!(written("a \\backslash b"), "a ∖ b");
        assert_eq!(written("\\text{a \"b\" c}"), "\"a ''b'' c\"");
    }

    #[test]
    fn sums_and_limits_have_theirs_under_and_over() {
        assert_eq!(
            written("\\sum_{k=1}^{n} a_k"),
            "sum from{k = 1} to{n} a_{k}"
        );
        assert_eq!(
            written("\\int_a^b f(x)\\,dx"),
            "int from{a} to{b} f ( x ) ` d x"
        );
        assert_eq!(
            written("\\lim_{x \\to 0} \\frac{\\sin x}{x}"),
            "\"lim\" csub{x toward 0} {{sin x} over {x}}"
        );
        // One with nothing after it applies to an empty group.
        assert_eq!(written("\\sum"), "sum {}");
        assert_eq!(written("\\int = 1"), "int {} = 1");
        assert_eq!(written("\\bigcup_i A_i"), "⋃ csub{i} A_{i}");
    }

    #[test]
    fn a_sign_between_two_things_always_has_the_two() {
        assert_eq!(written("= b"), "{} = b");
        assert_eq!(written("a ="), "a = {}");
        assert_eq!(written("a + = b"), "a + {} = b");
        assert_eq!(written("a = -b"), "a = - b");
        assert_eq!(written("-a"), "- a");
        assert_eq!(written("x^*"), "x^{{} * {}}");
        assert_eq!(written("0^+"), "0^{+ {}}");
        assert_eq!(written("(a +)"), "( a + {} )");
        assert_eq!(written("a, = b"), "a , {} = b");
        assert_eq!(
            written("a &= b \\\\ &= c"),
            "matrix{alignr {a} # alignl {{} = b} ## alignr {} # alignl {{} = c}}"
        );
    }

    #[test]
    fn brackets_go_in_pairs_or_as_text() {
        assert_eq!(written("f(x)"), "f ( x )");
        assert_eq!(written("\\{a\\}"), "lbrace a rbrace");
        assert_eq!(written("|x| + \\|y\\|"), "lline x rline + ldline y rdline");
        assert_eq!(written("[0, 1)"), "\"[\" 0 , 1 \")\"");
        assert_eq!(written("|x"), "\"|\" x");
        assert_eq!(written("f()"), "f ( {} )");
        assert_eq!(
            written("\\langle a | b \\rangle"),
            "langle a \"|\" b rangle"
        );
        assert_eq!(
            written("\\left( \\frac{a}{b} \\right]"),
            "left ( {{{a} over {b}}} right ]"
        );
        assert_eq!(written("\\left. x \\right|"), "left none {x} right rline");
        assert_eq!(
            written("\\begin{cases} x & a \\\\ y \\end{cases}"),
            "left lbrace {matrix{alignl {x} # alignl {a} ## alignl {y} # alignl {}}} right none"
        );
        assert_eq!(
            written("\\binom{n}{k}"),
            "left ( {matrix{{n} ## {k}}} right )"
        );
    }

    #[test]
    fn marks_are_short_over_a_letter_and_long_over_more() {
        assert_eq!(
            written("\\hat{x} \\dot{q} \\vec{F}"),
            "hat {x} dot {q} vec {F}"
        );
        assert_eq!(
            written("\\overline{AB} \\overrightarrow{PQ} \\underline{c}"),
            "overline {A B} widevec {P Q} underline {c}"
        );
    }

    #[test]
    fn what_libreoffice_sets_taller_than_its_drawing_is_known() {
        /// Whether it is taller there than its own drawing here.
        fn taller(source: &str) -> bool {
            let rows = crate::draw(source).unwrap().rows().len();
            is_taller_in_type(source, rows)
        }
        // Most formulas are not: one line, fractions, roots, sums with
        // their limits, integrals (three rows here), the cases of a
        // function (with a row between them here).
        for source in [
            "x",
            "f(x) = ax + b",
            "E = mc^2",
            "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}",
            "\\sum_{k=1}^{n} a_k",
            "\\sum_{i} |x_i|",
            "\\int_0^\\infty e^{-x^2} dx",
            "\\int f(x)\\,dx",
            "\\hat{x} + \\vec{y}",
            "|x| = \\begin{cases} x & x \\geq 0 \\\\ -x & x < 0 \\end{cases}",
            "f(x) = \\begin{cases} x^2 & x \\geq 0 \\\\ -x & x < 0 \\end{cases}",
        ] {
            assert!(!taller(source), "{source}");
        }
        // The rows of a matrix are, and the sign of a sum on a line of
        // its own.
        for source in [
            "\\begin{bmatrix} a & b \\\\ c & d \\end{bmatrix}",
            "a &= b + c \\\\ &= d",
            "\\binom{n}{k}",
            "\\sum a",
        ] {
            assert!(taller(source), "{source}");
        }
        // A matrix of fractions is taller here: three lines a row.
        assert!(!taller(
            "\\begin{bmatrix} \\frac{a}{b} \\\\ \\frac{c}{d} \\end{bmatrix}"
        ));
    }

    #[test]
    fn the_latex_comes_back_only_from_a_formula_as_we_wrote_it() {
        let source = "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}";
        let text = to_starmath(source).unwrap();
        assert_eq!(from_starmath(&text).as_deref(), Some(source));
        // Blanks around it mean nothing.
        assert_eq!(
            from_starmath(&format!("  {text}\n")).as_deref(),
            Some(source)
        );

        // One changed in LibreOffice still has the note of what it was.
        let changed = text.replacen("x =", "y =", 1);
        assert_eq!(from_starmath(&changed), None);
        // One written there has no note.
        assert_eq!(from_starmath("x = {a} over {b}"), None);
        assert_eq!(from_starmath("x %%tex: \\frac{"), None);
        // The mark of the note in the text of a formula does not confuse.
        let odd = "\\text{%%tex: a}";
        assert_eq!(
            from_starmath(&to_starmath(odd).unwrap()).as_deref(),
            Some(odd)
        );
    }
}
