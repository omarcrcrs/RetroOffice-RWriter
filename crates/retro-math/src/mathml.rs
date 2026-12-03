//! A formula as MathML: the way documents keep formulas.
//!
//! MathML is to formulas what HTML is to pages: `<mfrac>` holds the two
//! parts of a fraction, `<msup>` a base and what is raised next to it,
//! `<mi>` a letter, `<mn>` a number and `<mo>` a sign. An OpenDocument file
//! keeps a formula this way, and LibreOffice sets it in type from it, with
//! its own letters and its own rules.
//!
//! Our tree of parts (see `parse.rs`) is close to it, so writing it is one
//! small rule for each kind of part.
//!
//! MathML has a place for "the same formula in another language": an
//! annotation. Ours has two:
//!
//! - the formula in the notation of LibreOffice (see `starmath.rs`), which
//!   is what LibreOffice reads when it is there;
//! - the LaTeX it was written with, which is what this program reads
//!   back: the formula as it was typed, to the letter.
//!
//! The MathML itself is for every other program that opens the file. It is
//! written the way LibreOffice writes its own, which is plain MathML.

use crate::parse::{Columns, Mark, Node, Role, parse};
use crate::starmath::{STARMATH_ENCODING, to_starmath};
use crate::symbols::{Class, class_of};

/// How the annotation that holds the LaTeX of a formula names its
/// language.
pub const TEX_ENCODING: &str = "application/x-tex";

/// The MathML of a formula written in LaTeX: a whole `<math>` element,
/// with the formula in the notation of LibreOffice and the LaTeX itself
/// kept in annotations.
pub fn to_mathml(source: &str) -> Result<String, String> {
    let tree = parse(source)?;
    // One element, whatever the formula is: the annotations have to come
    // after one thing inside `<semantics>`.
    let body = match &tree {
        Node::Row(_) => markup(&tree),
        other => format!("<mrow>{}</mrow>", markup(other)),
    };
    Ok(format!(
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><semantics>{body}\
         <annotation encoding=\"{STARMATH_ENCODING}\">{}</annotation>\
         <annotation encoding=\"{TEX_ENCODING}\">{}</annotation></semantics></math>",
        escaped(&to_starmath(source)?),
        escaped(source)
    ))
}

/// The element of a part.
fn markup(node: &Node) -> String {
    match node {
        Node::Row(items) => format!("<mrow>{}</mrow>", row(items)),
        Node::Symbol(character) => symbol(*character),
        Node::Large(sign) => format!("<mo>{sign}</mo>"),
        Node::Word { text, role } => match role {
            Role::Text => format!("<mtext>{}</mtext>", escaped(text)),
            // A name of several letters is set upright, as functions are.
            Role::Function | Role::Limit => format!("<mi>{}</mi>", escaped(text)),
        },
        Node::Space(cells) => {
            // A cell is about half the width of a wide letter, the "em".
            let width = match cells {
                1 => "0.22em".to_string(),
                cells => format!("{}em", *cells as f32 / 2.0),
            };
            format!("<mspace width=\"{width}\"/>")
        }
        Node::Fraction { over, under } => {
            format!("<mfrac>{}{}</mfrac>", markup(over), markup(under))
        }
        Node::Root {
            index: None,
            inside,
        } => format!("<msqrt>{}</msqrt>", markup(inside)),
        Node::Root {
            index: Some(index),
            inside,
        } => format!("<mroot>{}{}</mroot>", markup(inside), markup(index)),
        Node::Scripts { base, below, above } => {
            // Under and over a sum or a limit; lower and higher after
            // anything else.
            let goes_under = matches!(
                **base,
                Node::Large(_)
                    | Node::Word {
                        role: Role::Limit,
                        ..
                    }
            );
            let base = markup(base);
            let tag =
                |under: &'static str, after: &'static str| if goes_under { under } else { after };
            match (below, above) {
                (Some(below), Some(above)) => {
                    let tag = tag("munderover", "msubsup");
                    format!("<{tag}>{base}{}{}</{tag}>", markup(below), markup(above))
                }
                (Some(below), None) => {
                    let tag = tag("munder", "msub");
                    format!("<{tag}>{base}{}</{tag}>", markup(below))
                }
                (None, Some(above)) => {
                    let tag = tag("mover", "msup");
                    format!("<{tag}>{base}{}</{tag}>", markup(above))
                }
                (None, None) => base,
            }
        }
        Node::Fenced {
            open,
            close,
            inside,
        } => {
            // A side with no bracket has no element: the other says
            // which side it is of.
            let open = open.map(|open| fence(open, true, true));
            let close = close.map(|close| fence(close, false, true));
            format!(
                "<mrow>{}{}{}</mrow>",
                open.unwrap_or_default(),
                markup(inside),
                close.unwrap_or_default()
            )
        }
        Node::Marked { mark, inside } => {
            // Over one letter a bar or an arrow is an accent of that
            // letter; over more, it is as long as they are.
            let is_long = !matches!(**inside, Node::Symbol(_));
            let inside = markup(inside);
            const SHORT: &str = " stretchy=\"false\"";
            let (sign, stretchy) = match mark {
                Mark::Hat => ('^', SHORT),
                Mark::Tilde => ('~', SHORT),
                Mark::Dot => ('˙', SHORT),
                Mark::TwoDots => ('¨', SHORT),
                Mark::ThreeDots => ('\u{20DB}', SHORT),
                Mark::Bar if is_long => ('¯', ""),
                Mark::Bar => ('¯', SHORT),
                Mark::Arrow if is_long => ('\u{20D7}', " stretchy=\"true\""),
                Mark::Arrow => ('\u{20D7}', SHORT),
                Mark::Under => ('\u{332}', ""),
            };
            if *mark == Mark::Under {
                format!("<munder accentunder=\"true\">{inside}<mo{stretchy}>{sign}</mo></munder>")
            } else {
                format!("<mover accent=\"true\">{inside}<mo{stretchy}>{sign}</mo></mover>")
            }
        }
        Node::Table { rows, columns } => {
            let align = match columns {
                Columns::Centered => "",
                Columns::Left => " columnalign=\"left\"",
                Columns::Pairs => " columnalign=\"right left\"",
            };
            let rows: String = rows
                .iter()
                .map(|cells| {
                    let cells: String = cells
                        .iter()
                        .map(|cell| format!("<mtd>{}</mtd>", markup(cell)))
                        .collect();
                    format!("<mtr>{cells}</mtr>")
                })
                .collect();
            format!("<mtable{align}>{rows}</mtable>")
        }
    }
}

/// Parts side by side. Digits that follow one another are one number.
fn row(items: &[Node]) -> String {
    let mut out = String::new();
    let mut number = String::new();
    // A sign that compares with nothing before it, as the `=` that starts
    // the second line of `a &= b \\ &= c`, gets an empty group to stand
    // for what is missing: LibreOffice marks it as a mistake otherwise.
    let stands_alone = |item: Option<&Node>, classes: &[Class]| match item {
        Some(Node::Symbol(sign)) => classes.contains(&class_of(*sign)),
        _ => false,
    };
    if stands_alone(items.first(), &[Class::Relation]) {
        out.push_str("<mrow/>");
    }
    // The same for one with nothing after it, as a line that ends in `+`.
    let ends_alone =
        items.len() > 1 && stands_alone(items.last(), &[Class::Relation, Class::Binary]);
    // Whether the next bar opens a pair: `|x|` is a bar that opens and
    // one that closes, and has to be written so.
    let mut opens = true;
    let mut items = items.iter().peekable();
    while let Some(item) = items.next() {
        let digit = match item {
            Node::Symbol(character) if character.is_ascii_digit() => Some(*character),
            // A point between two digits is part of the number.
            Node::Symbol('.')
                if !number.is_empty()
                    && matches!(items.peek(), Some(Node::Symbol(next)) if next.is_ascii_digit()) =>
            {
                Some('.')
            }
            _ => None,
        };
        match digit {
            Some(digit) => number.push(digit),
            None => {
                if !number.is_empty() {
                    out.push_str(&format!("<mn>{number}</mn>"));
                    number.clear();
                }
                match item {
                    Node::Symbol(bar @ ('|' | '‖')) => {
                        out.push_str(&fence(*bar, opens, false));
                        opens = !opens;
                    }
                    _ => out.push_str(&markup(item)),
                }
            }
        }
    }
    if !number.is_empty() {
        out.push_str(&format!("<mn>{number}</mn>"));
    }
    if ends_alone {
        out.push_str("<mrow/>");
    }
    out
}

/// A bracket: one that opens or one that closes, as tall as what it holds
/// or the size it is.
fn fence(bracket: char, opens: bool, grows: bool) -> String {
    format!(
        "<mo fence=\"true\" form=\"{}\" stretchy=\"{grows}\">{}</mo>",
        if opens { "prefix" } else { "postfix" },
        escaped(&bracket.to_string())
    )
}

/// One character: a letter, a digit or a sign.
fn symbol(character: char) -> String {
    let text = escaped(&character.to_string());
    if character.is_alphabetic() {
        format!("<mi>{text}</mi>")
    } else if character.is_ascii_digit() {
        format!("<mn>{text}</mn>")
    } else if matches!(character, '(' | ')' | '[' | ']' | '{' | '}' | '|' | '∣') {
        // An ordinary bracket stays the size it is.
        format!("<mo stretchy=\"false\">{text}</mo>")
    } else {
        format!("<mo>{text}</mo>")
    }
}

/// Text made safe to put inside XML.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The MathML of a formula without what is around every one of them.
    fn body(source: &str) -> String {
        let whole = to_mathml(source).unwrap();
        let start = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><semantics><mrow>";
        let inside = whole.strip_prefix(start).expect("the usual start");
        let (body, _) = inside
            .split_once("</mrow><annotation")
            .expect("the annotations");
        body.to_string()
    }

    #[test]
    fn a_formula_is_written_as_mathml_with_its_latex_beside_it() {
        assert_eq!(
            to_mathml("x^2").unwrap(),
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><semantics>\
             <mrow><msup><mi>x</mi><mn>2</mn></msup></mrow>\
             <annotation encoding=\"StarMath 5.0\">x^{2} %%tex: x^2</annotation>\
             <annotation encoding=\"application/x-tex\">x^2</annotation></semantics></math>"
        );
        // What XML would take for its own is written so that it does not.
        let whole = to_mathml("a < b \\& c").unwrap();
        assert!(whole.contains("<mi>a</mi><mo>&lt;</mo><mi>b</mi><mo>&amp;</mo><mi>c</mi>"));
        assert!(whole.contains(">a &lt; b \"&amp;\" c %%tex: a &lt; b \\&amp; c</annotation>"));
        assert!(whole.contains(">a &lt; b \\&amp; c</annotation>"));
        assert_eq!(
            to_mathml("\\frac{a"),
            Err("a { is never closed".to_string())
        );
    }

    #[test]
    fn letters_numbers_and_signs_each_have_their_element() {
        assert_eq!(body("a+b"), "<mi>a</mi><mo>+</mo><mi>b</mi>");
        assert_eq!(body("\\alpha = 42"), "<mi>α</mi><mo>=</mo><mn>42</mn>");
        assert_eq!(body("3.14x"), "<mn>3.14</mn><mi>x</mi>");
        assert_eq!(body("x."), "<mi>x</mi><mo>.</mo>");
        assert_eq!(
            body("f(x)"),
            "<mi>f</mi><mo stretchy=\"false\">(</mo><mi>x</mi><mo stretchy=\"false\">)</mo>"
        );
        assert_eq!(body("\\sin x"), "<mi>sin</mi><mi>x</mi>");
        assert_eq!(body("\\text{si }x"), "<mtext>si </mtext><mi>x</mi>");
        assert_eq!(
            body("a\\,b\\quad c"),
            "<mi>a</mi><mspace width=\"0.22em\"/><mi>b</mi><mspace width=\"1em\"/><mi>c</mi>"
        );
    }

    #[test]
    fn fractions_roots_and_what_is_raised_hold_their_parts() {
        assert_eq!(
            body("\\frac{a+1}{2}"),
            "<mfrac><mrow><mi>a</mi><mo>+</mo><mn>1</mn></mrow><mn>2</mn></mfrac>"
        );
        assert_eq!(body("\\sqrt{x}"), "<msqrt><mi>x</mi></msqrt>");
        assert_eq!(body("\\sqrt[3]{x}"), "<mroot><mi>x</mi><mn>3</mn></mroot>");
        assert_eq!(body("x_i"), "<msub><mi>x</mi><mi>i</mi></msub>");
        assert_eq!(
            body("x_i^2"),
            "<msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup>"
        );
        // Under and over a sum or a limit.
        assert_eq!(
            body("\\sum_{k=1}^n k"),
            "<munderover><mo>∑</mo><mrow><mi>k</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><mi>k</mi>"
        );
        assert_eq!(
            body("\\lim_{x \\to 0} x"),
            "<munder><mi>lim</mi><mrow><mi>x</mi><mo>→</mo><mn>0</mn></mrow></munder><mi>x</mi>"
        );
        assert_eq!(
            body("\\int^b f"),
            "<mover><mo>∫</mo><mi>b</mi></mover><mi>f</mi>"
        );
    }

    #[test]
    fn brackets_that_grow_marks_and_tables_have_theirs() {
        const OPEN: &str = "<mo fence=\"true\" form=\"prefix\" stretchy=\"true\">";
        const CLOSE: &str = "<mo fence=\"true\" form=\"postfix\" stretchy=\"true\">";
        assert_eq!(
            body("\\left( x \\right]"),
            format!("<mrow>{OPEN}(</mo><mrow><mi>x</mi></mrow>{CLOSE}]</mo></mrow>")
        );
        // A side with no bracket is not written.
        assert_eq!(
            body("\\left. x \\right|"),
            format!("<mrow><mrow><mi>x</mi></mrow>{CLOSE}|</mo></mrow>")
        );
        assert!(
            body("\\begin{cases} a & b \\end{cases}")
                .starts_with(&format!("<mrow>{OPEN}{{</mo><mtable columnalign=\"left\">"))
        );
        // Plain bars go in pairs: one that opens and one that closes.
        assert_eq!(
            body("|x| + \\|y\\|"),
            "<mo fence=\"true\" form=\"prefix\" stretchy=\"false\">|</mo><mi>x</mi>\
             <mo fence=\"true\" form=\"postfix\" stretchy=\"false\">|</mo><mo>+</mo>\
             <mo fence=\"true\" form=\"prefix\" stretchy=\"false\">‖</mo><mi>y</mi>\
             <mo fence=\"true\" form=\"postfix\" stretchy=\"false\">‖</mo>"
        );
        assert_eq!(
            body("a \\mid b"),
            "<mi>a</mi><mo stretchy=\"false\">∣</mo><mi>b</mi>"
        );

        // Marks over one letter are accents of it.
        assert_eq!(
            body("\\dot{x}"),
            "<mover accent=\"true\"><mi>x</mi><mo stretchy=\"false\">˙</mo></mover>"
        );
        assert_eq!(
            body("\\hat{x}"),
            "<mover accent=\"true\"><mi>x</mi><mo stretchy=\"false\">^</mo></mover>"
        );
        assert_eq!(
            body("\\vec{F}"),
            "<mover accent=\"true\"><mi>F</mi><mo stretchy=\"false\">\u{20D7}</mo></mover>"
        );
        // Over several letters, a bar and an arrow are as long as they.
        assert_eq!(
            body("\\overline{AB}"),
            "<mover accent=\"true\"><mrow><mi>A</mi><mi>B</mi></mrow><mo>¯</mo></mover>"
        );
        assert_eq!(
            body("\\overrightarrow{AB}"),
            "<mover accent=\"true\"><mrow><mi>A</mi><mi>B</mi></mrow>\
             <mo stretchy=\"true\">\u{20D7}</mo></mover>"
        );
        assert_eq!(
            body("\\underline{x}"),
            "<munder accentunder=\"true\"><mi>x</mi><mo>\u{332}</mo></munder>"
        );

        assert_eq!(
            body("\\begin{matrix} a & b \\\\ c & d \\end{matrix}"),
            "<mtable><mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr>\
             <mtr><mtd><mi>c</mi></mtd><mtd><mi>d</mi></mtd></mtr></mtable>"
        );
        // A sign with nothing on one side has an empty group there.
        assert!(
            body("a &= b \\\\ &= c")
                .ends_with("<mtd><mrow><mrow/><mo>=</mo><mi>c</mi></mrow></mtd></mtr></mtable>")
        );
        assert_eq!(body("a +"), "<mi>a</mi><mo>+</mo><mrow/>");
        assert_eq!(body("-a"), "<mo>-</mo><mi>a</mi>");
    }
}
