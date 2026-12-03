//! Reading a formula: from the characters as they were typed to a tree of
//! parts, each made of smaller parts.
//!
//! `\frac{a+b}{2}` is read as a fraction whose top is the row `a`, `+`,
//! `b` and whose bottom is `2`. Nothing here knows how a part is drawn:
//! that is the work of `layout.rs`.
//!
//! The language is the part of LaTeX that people write formulas with. A
//! name after a backslash is a command (`\alpha`, `\frac`); braces group;
//! `^` and `_` raise and lower what follows; blanks mean nothing.

use unicode_width::UnicodeWidthChar;

use crate::symbols;

/// One part of a formula.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    /// Parts side by side.
    Row(Vec<Node>),
    /// One character.
    Symbol(char),
    /// Letters that go together: the name of a function, or plain words.
    Word { text: String, role: Role },
    /// Blank cells.
    Space(usize),
    /// One part over another, with a bar between them.
    Fraction { over: Box<Node>, under: Box<Node> },
    /// A root, with the small number that says which, if it has one.
    Root {
        index: Option<Box<Node>>,
        inside: Box<Node>,
    },
    /// A part with something written lower after it, higher, or both.
    Scripts {
        base: Box<Node>,
        below: Option<Box<Node>>,
        above: Option<Box<Node>>,
    },
    /// The sign of a sum, an integral and the like.
    Large(char),
    /// A part between brackets that grow to be as tall as it is.
    Fenced {
        open: Option<char>,
        close: Option<char>,
        inside: Box<Node>,
    },
    /// A part with a mark over it (or a line under it).
    Marked { mark: Mark, inside: Box<Node> },
    /// Parts in rows and columns: a matrix, cases, or lines of equations.
    Table {
        rows: Vec<Vec<Node>>,
        columns: Columns,
    },
}

/// What a word is, which decides the blanks around it and where what is
/// written with `_` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// Plain words, from `\text{...}`.
    Text,
    /// A function: `sin`, `log`.
    Function,
    /// A function that takes something under it: `lim`, `max`.
    Limit,
}

/// The marks that go over a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Hat,
    Tilde,
    Bar,
    Arrow,
    Dot,
    TwoDots,
    ThreeDots,
    /// The one that goes under: a line.
    Under,
}

/// How the columns of a table are set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Columns {
    /// Each in the middle of its column, with room between columns: a
    /// matrix.
    Centered,
    /// Each at the left of its column: the cases of a function.
    Left,
    /// In pairs that meet at the `&`: the first of each pair ends there
    /// and the second starts there. Lines of equations, one under another
    /// with their `=` in a column.
    Pairs,
}

/// Reads a formula. The error says, in words for the status bar, what
/// is wrong with it.
pub(crate) fn parse(source: &str) -> Result<Node, String> {
    let mut reader = Reader {
        characters: source.chars().collect(),
        at: 0,
    };
    let rows = reader.lines(None)?;
    // One line with no `&` is the usual case: a row and nothing more.
    match <[Vec<Node>; 1]>::try_from(rows) {
        Ok([cells]) if cells.len() == 1 => {
            Ok(cells.into_iter().next().unwrap_or(Node::Row(vec![])))
        }
        Ok([cells]) => Ok(Node::Table {
            rows: vec![cells],
            columns: Columns::Pairs,
        }),
        Err(rows) => Ok(Node::Table {
            rows,
            columns: Columns::Pairs,
        }),
    }
}

/// Where a row stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// At the end of everything.
    Text,
    /// Before a `}`, which is left for whoever opened the group.
    Brace,
    /// After the `]` that closes the small number of a root.
    Bracket,
    /// After a `&`: the next cell of a table.
    Cell,
    /// After a `\\`: the next line of a table.
    Line,
    /// After `\right`.
    Right,
    /// After `\end`.
    Environment,
}

/// The characters of a formula, and how far they have been read.
struct Reader {
    characters: Vec<char>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.characters.get(self.at).copied()
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    /// The letters of a name starting at `from`, without moving.
    fn name_at(&self, from: usize) -> String {
        self.characters
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|character| character.is_ascii_alphabetic())
            .collect()
    }

    /// Reads parts side by side until something ends the row.
    fn row(&mut self, in_brackets: bool) -> Result<(Vec<Node>, End), String> {
        let mut items = Vec::new();
        loop {
            self.skip_blanks();
            let Some(next) = self.peek() else {
                return Ok((items, End::Text));
            };
            match next {
                // Dollar signs wrap a formula inside a LaTeX text: they
                // are not part of it.
                '$' => self.at += 1,
                '}' => return Ok((items, End::Brace)),
                ']' if in_brackets => {
                    self.at += 1;
                    return Ok((items, End::Bracket));
                }
                '&' => {
                    self.at += 1;
                    return Ok((items, End::Cell));
                }
                '^' | '_' => {
                    self.at += 1;
                    let script = self.argument()?;
                    attach(&mut items, script, next == '^')?;
                }
                '\\' => {
                    if self.characters.get(self.at + 1) == Some(&'\\') {
                        self.at += 2;
                        return Ok((items, End::Line));
                    }
                    let name = self.name_at(self.at + 1);
                    if name == "right" || name == "end" {
                        self.at += 1 + name.len();
                        let end = if name == "right" {
                            End::Right
                        } else {
                            End::Environment
                        };
                        return Ok((items, end));
                    }
                    // A command that draws nothing (`\\limits`, `\\!`) must
                    // not come between a part and its `^` or `_`.
                    let part = self.command()?;
                    if part != Node::Row(vec![]) {
                        items.push(part);
                    }
                }
                _ => items.push(self.argument()?),
            }
        }
    }

    /// Reads one thing: a group in braces, a command, or one character.
    /// It is what `^`, `_` and commands such as `\frac` take.
    fn argument(&mut self) -> Result<Node, String> {
        self.skip_blanks();
        match self.peek() {
            None => Err("something is missing at the end".to_string()),
            Some('{') => {
                self.at += 1;
                let (items, end) = self.row(false)?;
                match end {
                    End::Brace => {
                        self.at += 1;
                        Ok(single(items))
                    }
                    End::Text => Err("a { is never closed".to_string()),
                    End::Cell | End::Line => Err(OUTSIDE_A_TABLE.to_string()),
                    End::Right => Err(RIGHT_ALONE.to_string()),
                    End::Environment => Err(END_ALONE.to_string()),
                    End::Bracket => Err("a ] without its [".to_string()),
                }
            }
            Some('}') => Err("a } without its {".to_string()),
            Some('\\') => self.command(),
            Some(character @ ('^' | '_' | '&')) => {
                Err(format!("there is nothing for {character} to act on"))
            }
            Some(character) => {
                self.at += 1;
                Ok(Node::Symbol(checked(character)?))
            }
        }
    }

    /// Reads a command: the backslash, its name, and what it takes.
    fn command(&mut self) -> Result<Node, String> {
        // The backslash.
        self.at += 1;
        let name = self.name_at(self.at);
        if name.is_empty() {
            // A backslash before a sign: the sign itself, or a space.
            let Some(sign) = self.peek() else {
                return Err("a \\ with nothing after it".to_string());
            };
            self.at += 1;
            return match sign {
                ',' | ':' | ';' | ' ' => Ok(Node::Space(1)),
                '!' => Ok(Node::Row(vec![])),
                '{' | '}' | '%' | '&' | '#' | '_' | '$' => Ok(Node::Symbol(sign)),
                '|' => Ok(Node::Symbol('‖')),
                other => Err(format!("\\{other} is not known")),
            };
        }
        self.at += name.len();

        if let Some(character) = symbols::symbol(&name) {
            return Ok(Node::Symbol(character));
        }
        if let Some(takes_limits) = symbols::function(&name) {
            let role = if takes_limits {
                Role::Limit
            } else {
                Role::Function
            };
            return Ok(Node::Word { text: name, role });
        }
        if let Some(sign) = symbols::large(&name) {
            return Ok(Node::Large(sign));
        }
        let marked = |mark, inside| Node::Marked {
            mark,
            inside: Box::new(inside),
        };
        match name.as_str() {
            "frac" | "dfrac" | "tfrac" => Ok(Node::Fraction {
                over: Box::new(self.argument()?),
                under: Box::new(self.argument()?),
            }),
            // "n choose k": one over the other, in parentheses.
            "binom" => {
                let rows = vec![vec![self.argument()?], vec![self.argument()?]];
                Ok(Node::Fenced {
                    open: Some('('),
                    close: Some(')'),
                    inside: Box::new(Node::Table {
                        rows,
                        columns: Columns::Centered,
                    }),
                })
            }
            "sqrt" => {
                self.skip_blanks();
                let index = if self.peek() == Some('[') {
                    self.at += 1;
                    let (items, end) = self.row(true)?;
                    if end != End::Bracket {
                        return Err("the [ of \\sqrt is never closed".to_string());
                    }
                    Some(Box::new(single(items)))
                } else {
                    None
                };
                Ok(Node::Root {
                    index,
                    inside: Box::new(self.argument()?),
                })
            }
            "left" => {
                let open = self.delimiter()?;
                let (items, end) = self.row(false)?;
                match end {
                    End::Right => {}
                    End::Cell | End::Line => return Err(OUTSIDE_A_TABLE.to_string()),
                    _ => return Err("a \\left without its \\right".to_string()),
                }
                Ok(Node::Fenced {
                    open,
                    close: self.delimiter()?,
                    inside: Box::new(Node::Row(items)),
                })
            }
            "begin" => self.environment(),
            "text" | "textrm" | "mathrm" | "mbox" => Ok(Node::Word {
                text: self.words()?,
                role: Role::Text,
            }),
            "operatorname" => Ok(Node::Word {
                text: self.words()?,
                role: Role::Function,
            }),
            // Kinds of letters a terminal does not have: the letters
            // are kept as they are.
            "mathbf" | "mathit" | "mathcal" | "mathsf" | "mathtt" | "boldsymbol" | "bm" => {
                self.argument()
            }
            "mathbb" => match self.argument()? {
                Node::Symbol(letter) => symbols::blackboard(letter)
                    .map(Node::Symbol)
                    .ok_or_else(|| format!("there is no \\mathbb{{{letter}}} here")),
                _ => Err("\\mathbb takes one letter".to_string()),
            },
            "hat" | "widehat" => Ok(marked(Mark::Hat, self.argument()?)),
            "tilde" | "widetilde" => Ok(marked(Mark::Tilde, self.argument()?)),
            "bar" | "overline" => Ok(marked(Mark::Bar, self.argument()?)),
            "vec" | "overrightarrow" => Ok(marked(Mark::Arrow, self.argument()?)),
            "dot" => Ok(marked(Mark::Dot, self.argument()?)),
            "ddot" => Ok(marked(Mark::TwoDots, self.argument()?)),
            "dddot" => Ok(marked(Mark::ThreeDots, self.argument()?)),
            "underline" => Ok(marked(Mark::Under, self.argument()?)),
            "quad" => Ok(Node::Space(2)),
            "qquad" => Ok(Node::Space(4)),
            // Commands about sizes and styles, which a grid of cells
            // has one of: taken as said and done.
            "displaystyle" | "textstyle" | "limits" | "nolimits" | "big" | "Big" | "bigg"
            | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" | "Biggl"
            | "Biggr" => Ok(Node::Row(vec![])),
            _ => Err(format!("\\{name} is not known")),
        }
    }

    /// Reads the bracket after `\left` or `\right`. `None` for the dot,
    /// which means "no bracket on this side".
    fn delimiter(&mut self) -> Result<Option<char>, String> {
        self.skip_blanks();
        let unknown = || "\\left and \\right take a bracket: ( ) [ ] \\{ \\} | or .".to_string();
        let sign = self.peek().ok_or_else(unknown)?;
        self.at += 1;
        match sign {
            '.' => Ok(None),
            '(' | ')' | '[' | ']' | '|' | '/' => Ok(Some(sign)),
            '\\' => {
                let name = self.name_at(self.at);
                if name.is_empty() {
                    let escaped = self.peek().ok_or_else(unknown)?;
                    self.at += 1;
                    return match escaped {
                        '{' | '}' => Ok(Some(escaped)),
                        '|' => Ok(Some('‖')),
                        _ => Err(unknown()),
                    };
                }
                self.at += name.len();
                match symbols::symbol(&name) {
                    Some(
                        bracket @ ('⟨' | '⟩' | '⌊' | '⌋' | '⌈' | '⌉' | '{' | '}' | '[' | ']' | '|'
                        | '‖'),
                    ) => Ok(Some(bracket)),
                    _ => Err(unknown()),
                }
            }
            _ => Err(unknown()),
        }
    }

    /// Reads `{name}` after `\begin` or `\end`.
    fn environment_name(&mut self) -> Result<String, String> {
        self.skip_blanks();
        if self.peek() != Some('{') {
            return Err("\\begin and \\end take a name in braces".to_string());
        }
        self.at += 1;
        let name: String = self
            .characters
            .get(self.at..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&character| character != '}')
            .collect();
        self.at += name.chars().count();
        if self.peek() != Some('}') {
            return Err("a { is never closed".to_string());
        }
        self.at += 1;
        Ok(name.trim().to_string())
    }

    /// Reads from `\begin{name}` to `\end{name}`: a table, and for some
    /// names the brackets around it.
    fn environment(&mut self) -> Result<Node, String> {
        let name = self.environment_name()?;
        let (columns, open, close) = match name.as_str() {
            "matrix" | "array" | "gathered" | "gather" | "gather*" => {
                (Columns::Centered, None, None)
            }
            "pmatrix" => (Columns::Centered, Some('('), Some(')')),
            "bmatrix" => (Columns::Centered, Some('['), Some(']')),
            "Bmatrix" => (Columns::Centered, Some('{'), Some('}')),
            "vmatrix" => (Columns::Centered, Some('|'), Some('|')),
            "Vmatrix" => (Columns::Centered, Some('‖'), Some('‖')),
            "cases" => (Columns::Left, Some('{'), None),
            "aligned" | "align" | "align*" | "split" | "equation" | "equation*" => {
                (Columns::Pairs, None, None)
            }
            _ => return Err(format!("\\begin{{{name}}} is not known")),
        };
        if name == "array" {
            // `{ccc}`, which says how each column is set: all are
            // centered here.
            self.argument()?;
        }
        let rows = self.lines(Some(&name))?;
        let table = Node::Table { rows, columns };
        if open.is_none() && close.is_none() {
            return Ok(table);
        }
        Ok(Node::Fenced {
            open,
            close,
            inside: Box::new(table),
        })
    }

    /// Reads lines of cells: up to `\end{name}` inside an environment, or
    /// to the end of the formula outside of any.
    fn lines(&mut self, environment: Option<&str>) -> Result<Vec<Vec<Node>>, String> {
        let mut rows: Vec<Vec<Node>> = Vec::new();
        // The cells of the line being read.
        let mut cells = Vec::new();
        loop {
            let (items, end) = self.row(false)?;
            cells.push(single(items));
            match (end, environment) {
                (End::Cell, _) => {}
                (End::Line, _) => rows.push(std::mem::take(&mut cells)),
                (End::Environment, Some(name)) => {
                    let closed = self.environment_name()?;
                    if closed != name {
                        return Err(format!("\\begin{{{name}}} is closed by \\end{{{closed}}}"));
                    }
                    break;
                }
                (End::Text, None) => break,
                (End::Text, Some(name)) => {
                    return Err(format!("\\begin{{{name}}} without its \\end{{{name}}}"));
                }
                (End::Environment, None) => return Err(END_ALONE.to_string()),
                (End::Brace, _) => return Err("a } without its {".to_string()),
                (End::Right, _) => return Err(RIGHT_ALONE.to_string()),
                (End::Bracket, _) => return Err("a ] without its [".to_string()),
            }
        }
        rows.push(cells);
        // A `\\` after the last line starts a line with nothing on it.
        let is_empty = |cells: &Vec<Node>| cells.iter().all(|cell| *cell == Node::Row(vec![]));
        if rows.len() > 1 && rows.last().is_some_and(is_empty) {
            rows.pop();
        }
        Ok(rows)
    }

    /// Reads `{plain words}` as they are, blanks and all.
    fn words(&mut self) -> Result<String, String> {
        self.skip_blanks();
        if self.peek() != Some('{') {
            return Err("\\text takes its words in braces".to_string());
        }
        self.at += 1;
        let mut text = String::new();
        let mut depth = 0;
        loop {
            let Some(character) = self.peek() else {
                return Err("a { is never closed".to_string());
            };
            self.at += 1;
            match character {
                '}' if depth == 0 => return Ok(text),
                '}' => depth -= 1,
                '{' => depth += 1,
                // A line break typed inside the words is one blank.
                _ if character.is_whitespace() => text.push(' '),
                _ => text.push(checked(character)?),
            }
        }
    }
}

const OUTSIDE_A_TABLE: &str = "& and \\\\ cannot be inside braces or brackets";
const RIGHT_ALONE: &str = "a \\right without its \\left";
const END_ALONE: &str = "an \\end without its \\begin";

/// A group of one thing is that thing.
fn single(mut items: Vec<Node>) -> Node {
    if items.len() == 1 {
        items.remove(0)
    } else {
        Node::Row(items)
    }
}

/// Hangs what came after `^` or `_` on the part before it.
fn attach(items: &mut Vec<Node>, script: Node, is_above: bool) -> Result<(), String> {
    // With nothing before it, it is raised or lowered next to nothing.
    let base = items.pop().unwrap_or(Node::Row(vec![]));
    let (base, mut below, mut above) = match base {
        Node::Scripts { base, below, above } => (base, below, above),
        other => (Box::new(other), None, None),
    };
    let (place, sign) = if is_above {
        (&mut above, '^')
    } else {
        (&mut below, '_')
    };
    if place.is_some() {
        return Err(format!(
            "two {sign} in a row: braces say what goes with what, as in x{sign}{{a{sign}b}}"
        ));
    }
    *place = Some(Box::new(script));
    items.push(Node::Scripts { base, below, above });
    Ok(())
}

/// A formula is drawn one character to a cell, so it only takes the
/// characters that fill exactly one.
fn checked(character: char) -> Result<char, String> {
    if character.width() == Some(1) {
        Ok(character)
    } else {
        Err(format!("{character} cannot be written in a formula"))
    }
}
