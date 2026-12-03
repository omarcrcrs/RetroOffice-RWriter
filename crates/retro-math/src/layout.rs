//! Drawing a formula: from the tree of its parts to rows of characters.
//!
//! Every part becomes a block: a rectangle of characters with one of its
//! rows marked as the baseline, the row the part "stands on". Blocks are
//! put together into larger blocks. Side by side, they line up on their
//! baselines, so that in
//!
//! ```text
//!      a
//! x + ───
//!      b
//! ```
//!
//! the `x`, the `+` and the bar of the fraction share a row. A fraction
//! is three blocks one over another whose baseline is the bar; something
//! raised sits on the rows above its base; and so on, one small rule for
//! each kind of part.
//!
//! The lines and corners are box-drawing characters, the ones terminals
//! draw themselves so that they join from cell to cell, whatever the font.
//!
//! A row of the page is tall: twice as tall as a cell is wide. So what can
//! stay on its row does. An exponent that Unicode has a small character
//! for is written with it, right after its base (`x²`, `ωₙ`), and so is a
//! mark over one letter (`ẋ`), which shares the cell of the letter. What
//! has no small character goes on the row above or below, full size;
//! but a lowered name, as the `d` of `K_d`, is written in small capitals
//! rather than leave its row: `Kᴅ`.

use std::fmt;

use crate::parse::{Columns, Mark, Node, Role};
use crate::symbols::{Class, Small, class_of, small, small_capital};

/// What is in one cell of a drawing: a character and, if it is a letter
/// with a mark over it, the mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    /// The mark, as the character of Unicode that is drawn over the one
    /// before it: the dot of `ẋ` is U+0307.
    pub mark: Option<char>,
}

impl Cell {
    pub(crate) const BLANK: Cell = Cell {
        character: ' ',
        mark: None,
    };
}

impl From<char> for Cell {
    fn from(character: char) -> Self {
        Self {
            character,
            mark: None,
        }
    }
}

/// As text: the character and then its mark, which is how a terminal is
/// told to draw one over the other.
impl fmt::Display for Cell {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.character)?;
        match self.mark {
            Some(mark) => write!(out, "{mark}"),
            None => Ok(()),
        }
    }
}

const BLANK: Cell = Cell::BLANK;

/// A rectangle of characters. All its rows are the same length, and it
/// has at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) rows: Vec<Vec<Cell>>,
    /// The row that lines up with what is beside the block.
    pub(crate) baseline: usize,
}

/// Where a narrow thing goes in a wider room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Middle,
    Right,
}

impl Block {
    /// Nothing but blanks.
    fn blank(width: usize, height: usize, baseline: usize) -> Self {
        Self {
            rows: vec![vec![BLANK; width]; height.max(1)],
            baseline,
        }
    }

    /// One row of text.
    fn text(text: &str) -> Self {
        Self::line(text.chars())
    }

    /// One row of characters.
    fn line(characters: impl IntoIterator<Item = char>) -> Self {
        Self {
            rows: vec![characters.into_iter().map(Cell::from).collect()],
            baseline: 0,
        }
    }

    /// One column of characters, top to bottom, standing on one of them.
    fn column(characters: impl IntoIterator<Item = char>, baseline: usize) -> Self {
        Self {
            rows: characters
                .into_iter()
                .map(|character| vec![Cell::from(character)])
                .collect(),
            baseline,
        }
    }

    pub(crate) fn width(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    fn height(&self) -> usize {
        self.rows.len()
    }

    /// How many rows it has under its baseline.
    fn depth(&self) -> usize {
        self.height() - self.baseline - 1
    }

    /// The same block in a room `width` cells across.
    fn widened(mut self, width: usize, side: Side) -> Self {
        let extra = width.saturating_sub(self.width());
        let before = match side {
            Side::Left => 0,
            Side::Middle => extra / 2,
            Side::Right => extra,
        };
        for row in &mut self.rows {
            let mut wide = vec![BLANK; before];
            wide.append(row);
            wide.resize(wide.len() + extra - before, BLANK);
            *row = wide;
        }
        self
    }

    /// Blocks side by side, on their baselines.
    fn beside(parts: Vec<Block>) -> Self {
        let above = parts.iter().map(|part| part.baseline).max().unwrap_or(0);
        let below = parts.iter().map(Block::depth).max().unwrap_or(0);
        let mut rows = vec![Vec::new(); above + below + 1];
        for part in parts {
            let top = above - part.baseline;
            let width = part.width();
            let height = part.height();
            let mut own = part.rows.into_iter();
            for (index, row) in rows.iter_mut().enumerate() {
                if (top..top + height).contains(&index) {
                    row.extend(own.next().unwrap_or_default());
                } else {
                    row.extend(std::iter::repeat_n(BLANK, width));
                }
            }
        }
        Self {
            rows,
            baseline: above,
        }
    }

    /// Blocks one over another, each set to a side of the widest. The
    /// baseline is the row given, counted from the top of them all.
    fn stacked(parts: Vec<Block>, side: Side, baseline: usize) -> Self {
        let width = parts.iter().map(Block::width).max().unwrap_or(0);
        let rows = parts
            .into_iter()
            .flat_map(|part| part.widened(width, side).rows)
            .collect();
        Self { rows, baseline }
    }

    /// Whether a column is all blanks.
    fn is_blank_at(&self, col: usize) -> bool {
        self.rows.iter().all(|row| row.get(col) == Some(&BLANK))
    }

    /// The same block without the blank columns at its sides.
    fn trimmed(mut self) -> Self {
        let width = self.width();
        let Some(first) = (0..width).find(|&col| !self.is_blank_at(col)) else {
            return self;
        };
        let last = (0..width)
            .rfind(|&col| !self.is_blank_at(col))
            .unwrap_or(first);
        for row in &mut self.rows {
            row.truncate(last + 1);
            row.drain(..first);
        }
        self
    }

    /// Whether the row it stands on starts with a blank.
    fn starts_blank(&self) -> bool {
        let row = self.rows.get(self.baseline);
        row.and_then(|row| row.first()) == Some(&BLANK)
    }

    /// Whether the row it stands on ends with a blank.
    fn ends_blank(&self) -> bool {
        let row = self.rows.get(self.baseline);
        row.and_then(|row| row.last()) == Some(&BLANK)
    }

    /// Whether this block and one put right after it would have, on some
    /// row, a character of each side by side.
    fn touches(&self, next: &Block) -> bool {
        let (above, below) = (
            self.baseline.min(next.baseline),
            self.depth().min(next.depth()),
        );
        (0..=above + below).any(|row| {
            let mine = self.rows.get(self.baseline + row - above);
            let theirs = next.rows.get(next.baseline + row - above);
            let end = mine.and_then(|row| row.last());
            let start = theirs.and_then(|row| row.first());
            matches!((end, start), (Some(end), Some(start)) if *end != BLANK && *start != BLANK)
        })
    }

    /// Writes another block over this one, with its top left corner at
    /// a row and a column. Blanks cover nothing.
    fn overlay(&mut self, other: &Block, top: usize, left: usize) {
        for (down, row) in other.rows.iter().enumerate() {
            for (across, &character) in row.iter().enumerate() {
                let cell = self
                    .rows
                    .get_mut(top + down)
                    .and_then(|row| row.get_mut(left + across));
                if let Some(cell) = cell
                    && character != BLANK
                {
                    *cell = character;
                }
            }
        }
    }
}

/// The block of a part. `in_script` is whether the part is something
/// raised or lowered, which is drawn tighter: `k=1` and not `k = 1`.
pub(crate) fn block(node: &Node, in_script: bool) -> Block {
    match node {
        Node::Row(items) => row(items, in_script),
        Node::Symbol(character) => Block::text(&character.to_string()),
        Node::Large(sign) => large(*sign, None, None),
        Node::Word { text, .. } => Block::text(text),
        Node::Space(cells) => Block::blank(*cells, 1, 0),
        Node::Fraction { over, under } => fraction(block(over, in_script), block(under, in_script)),
        Node::Root { index, inside } => root(
            index.as_deref().map(|index| block(index, true)),
            block(inside, in_script),
        ),
        Node::Scripts { base, below, above } => {
            let drawn = |script: &Option<Box<Node>>| {
                let script = script.as_deref().map(|script| block(script, true));
                script.filter(|script| script.width() > 0)
            };
            match &**base {
                Node::Large(sign) => large(*sign, drawn(below), drawn(above)),
                _ if takes_limits(base) => {
                    limits(block(base, in_script), drawn(below), drawn(above))
                }
                _ => {
                    let base = block(base, in_script);
                    // In small characters if all of it has them; on the
                    // rows above and below, full size, if not.
                    let in_small = |script: &Option<Box<Node>>, place| match script.as_deref() {
                        Some(script) => in_small(script, place).map(Some),
                        None => Some(None),
                    };
                    let lower = in_small(below, Small::Lowered);
                    let higher = in_small(above, Small::Raised);
                    // A name that has no small lowered letters is written
                    // in small capitals, `Kᴅ`; and one that has none of
                    // those either, as people type it: `x_α`.
                    let name = below.as_deref().and_then(plain_name);
                    match (lower, higher, name) {
                        (Some(lower), Some(higher), _) => small_scripts(base, lower, higher),
                        (None, Some(higher), Some(name)) if base.height() == 1 => {
                            let capitals: Option<String> =
                                name.chars().map(small_capital).collect();
                            let name = capitals.unwrap_or_else(|| format!("_{name}"));
                            small_scripts(
                                Block::beside(vec![base, Block::text(&name)]),
                                None,
                                higher,
                            )
                        }
                        _ => scripts(base, drawn(below), drawn(above)),
                    }
                }
            }
        }
        Node::Fenced {
            open,
            close,
            inside,
        } => fenced(*open, *close, block(inside, in_script)),
        Node::Marked { mark, inside } => marked(*mark, block(inside, in_script)),
        Node::Table { rows, columns } => table(rows, *columns),
    }
}

/// Whether what is written with `_` and `^` after a part goes under and
/// over it, instead of lower and higher at its right.
fn takes_limits(base: &Node) -> bool {
    matches!(
        base,
        Node::Large(_)
            | Node::Word {
                role: Role::Limit,
                ..
            }
    )
}

/// The class of a part: how it behaves among its neighbors.
fn class(node: &Node) -> Class {
    match node {
        Node::Symbol(character) => class_of(*character),
        Node::Large(_)
        | Node::Word {
            role: Role::Function | Role::Limit,
            ..
        } => Class::Operator,
        Node::Space(_) => Class::Space,
        Node::Scripts { base, .. } => class(base),
        _ => Class::Ordinary,
    }
}

/// Parts side by side, with the blanks that their classes ask for.
fn row(items: &[Node], in_script: bool) -> Block {
    // Commands that draw nothing leave an empty row behind.
    let items: Vec<&Node> = items
        .iter()
        .filter(|item| !matches!(item, Node::Row(inside) if inside.is_empty()))
        .collect();
    let raw: Vec<Class> = items.iter().map(|item| class(item)).collect();

    // A sign such as `-` is only "between two things" when it has one on
    // each side. In `-b` or `(+1)` it belongs to what follows it, and
    // nothing comes between the two.
    let mut classes = Vec::with_capacity(raw.len());
    let mut previous: Option<Class> = None;
    for (index, &own) in raw.iter().enumerate() {
        let mut own = own;
        if own == Class::Binary {
            let next = raw[index + 1..].iter().find(|&&next| next != Class::Space);
            let nothing_before = matches!(
                previous,
                None | Some(
                    Class::Binary
                        | Class::Sign
                        | Class::Relation
                        | Class::Open
                        | Class::Punctuation
                        | Class::Operator
                )
            );
            let nothing_after = matches!(
                next,
                None | Some(Class::Relation | Class::Close | Class::Punctuation)
            );
            if nothing_before {
                own = Class::Sign;
            } else if nothing_after {
                own = Class::Ordinary;
            }
        }
        if own != Class::Space {
            previous = Some(own);
        }
        classes.push(own);
    }

    let mut parts: Vec<Block> = Vec::with_capacity(items.len() * 2);
    for (index, item) in items.iter().enumerate() {
        let drawn = block(item, in_script);
        if index > 0 {
            let mut blanks = blanks_between(classes[index - 1], classes[index], in_script);
            // After a name, a letter would read as one more letter of
            // the name: `Iᴄ R` and not `IᴄR`.
            if ends_with_name(items[index - 1]) && classes[index] == Class::Ordinary {
                blanks = blanks.max(1);
            }
            // One blank is enough: a fraction brings a blank cell of its
            // own on each side, and so does an exponent, whose base has
            // nothing after it on its own row. But not where that would
            // make two things touch on another row, as the limits of
            // `lim` and of a sum next to it would.
            let has_one = parts.last().is_some_and(|last| {
                (last.ends_blank() || drawn.starts_blank()) && !last.touches(&drawn)
            });
            if blanks > 0 && !has_one {
                parts.push(Block::blank(blanks, 1, 0));
            }
        }
        parts.push(drawn);
    }
    if parts.is_empty() {
        return Block::blank(0, 1, 0);
    }
    Block::beside(parts)
}

/// How many blank cells go between two neighbors.
fn blanks_between(before: Class, after: Class, in_script: bool) -> usize {
    use Class::{Binary, Close, Operator, Ordinary, Punctuation, Relation, Sign, Space};
    let is_one = |class| before == class || after == class;
    // Nothing next to a space that was asked for, and nothing after the
    // sign of `-b`.
    if is_one(Space) || before == Sign {
        return 0;
    }
    if !in_script && (is_one(Binary) || is_one(Relation) || before == Punctuation) {
        return 1;
    }
    // `sin x` and `2 sin x`, but `sin(x)`.
    let after_operator = before == Operator && matches!(after, Ordinary | Operator | Sign);
    let before_operator = after == Operator && matches!(before, Ordinary | Close);
    usize::from(after_operator || before_operator)
}

/// One block over another with a bar between them. A blank column on
/// each side keeps the bar from touching what is next to it.
fn fraction(over: Block, under: Block) -> Block {
    // The bar is as long as what is written, not as the blanks that a
    // fraction inside brings at its sides.
    let (over, under) = (over.trimmed(), under.trimmed());
    let width = over.width().max(under.width()).max(1);
    let baseline = over.height();
    let bar = Block::line(std::iter::repeat_n('─', width));
    let stacked = Block::stacked(vec![over, bar, under], Side::Middle, baseline);
    Block::beside(vec![Block::blank(1, 1, 0), stacked, Block::blank(1, 1, 0)])
}

/// A root: a slanted stroke as tall as what it covers, with a short one
/// at its foot, and a line above.
///
/// ```text
///   ▁▁▁▁▁        ▁▁▁
/// ╲╱x + 1       ╱ a
///             ╲╱  ─
///                 b
/// ```
///
/// The line is `▁`, which sits at the bottom of its cell: right on top
/// of the row below, where the stroke ends. (There is a character for the
/// sign, `√`, but a font draws it the size of a letter, and nothing joins
/// it to the line.)
fn root(index: Option<Block>, inside: Block) -> Block {
    let inside = if inside.width() == 0 {
        Block::blank(1, 1, 0)
    } else {
        inside
    };
    let (width, height) = (inside.width(), inside.height());
    // How many columns the sign takes, and the row its foot is on.
    let (sign_width, sign_row) = (height + 1, height);
    let mut rows = Vec::with_capacity(height + 1);
    let mut line = vec![BLANK; sign_width];
    line.extend(std::iter::repeat_n(Cell::from('▁'), width));
    rows.push(line);
    for (down, content) in inside.rows.into_iter().enumerate() {
        let mut row = vec![BLANK; sign_width];
        row[height - down] = Cell::from('╱');
        if down == height - 1 {
            row[0] = Cell::from('╲');
        }
        row.extend(content);
        rows.push(row);
    }
    let mut drawn = Block {
        rows,
        baseline: inside.baseline + 1,
    };

    // The small number goes above the foot of the sign, at its left.
    if let Some(index) = index.filter(|index| index.width() > 0) {
        let push_right = index.width() - 1;
        let push_down = index.height().saturating_sub(sign_row);
        if push_right > 0 {
            let wide = drawn.width() + push_right;
            drawn = drawn.widened(wide, Side::Right);
        }
        if push_down > 0 {
            let mut taller = vec![vec![BLANK; drawn.width()]; push_down];
            taller.append(&mut drawn.rows);
            drawn.rows = taller;
            drawn.baseline += push_down;
        }
        let top = sign_row + push_down - index.height();
        drawn.overlay(&index, top, 0);
    }
    drawn
}

/// What is written lower or higher, in the small characters Unicode has
/// for that, if every character of it has one. `None` if not: one
/// character without a small form and all of it goes full size.
fn in_small(script: &Node, place: Small) -> Option<String> {
    match script {
        Node::Symbol(character) => small(*character, place).map(String::from),
        Node::Word { text, .. } => text.chars().map(|letter| small(letter, place)).collect(),
        Node::Row(items) => items.iter().map(|item| in_small(item, place)).collect(),
        Node::Space(_) => Some(String::new()),
        _ => None,
    }
}

/// Whether a part is drawn ending in a name: something with a name lower
/// after it that has no small lowered letters, and nothing higher.
fn ends_with_name(node: &Node) -> bool {
    let Node::Scripts { base, below, above } = node else {
        return false;
    };
    let below = below.as_deref();
    !takes_limits(base)
        && above.is_none()
        && below.is_some_and(|below| in_small(below, Small::Lowered).is_none())
        && below.and_then(plain_name).is_some()
}

/// What is written lower, if it is a name: letters and digits and nothing
/// else.
fn plain_name(script: &Node) -> Option<String> {
    match script {
        Node::Symbol(character) if character.is_alphanumeric() => Some(character.to_string()),
        Node::Word { text, .. } if text.chars().all(char::is_alphanumeric) => Some(text.clone()),
        Node::Row(items) if !items.is_empty() => items.iter().map(plain_name).collect(),
        _ => None,
    }
}

/// A base with what goes lower and higher after it in small characters.
/// After a base of one row they are on its row, first the lower one:
/// `ωₙ²`. After a tall base, the higher one is on its top row and the
/// lower one on its bottom row.
fn small_scripts(base: Block, lower: Option<String>, higher: Option<String>) -> Block {
    let text = |script: Option<String>| script.map(|script| Block::text(&script));
    if base.height() > 1 {
        return scripts(base, text(lower), text(higher));
    }
    let parts = [Some(base), text(lower), text(higher)];
    Block::beside(parts.into_iter().flatten().collect())
}

/// A base with something lower after it, higher, or both, at its right.
/// Next to a base of one row they go on the rows over and under it; next
/// to a tall one, they start at its top row and at its bottom row.
///
/// ```text
///  2         ╭ a ╮2
/// x          │ ─ │
///  i         ╰ b ╯
/// ```
fn scripts(base: Block, below: Option<Block>, above: Option<Block>) -> Block {
    let above = above.filter(|above| above.width() > 0);
    let below = below.filter(|below| below.width() > 0);
    // How many rows each adds over the top of the base and under its
    // bottom: all of its own, less the one it shares with a tall base.
    let over_rows = above
        .as_ref()
        .map_or(0, |above| above.height() - usize::from(base.baseline > 0));
    let under_rows = below
        .as_ref()
        .map_or(0, |below| below.height() - usize::from(base.depth() > 0));
    let side = [&above, &below]
        .into_iter()
        .flatten()
        .map(Block::width)
        .max()
        .unwrap_or(0);
    let (base_width, base_height) = (base.width(), base.height());
    let mut drawn = Block::blank(
        base_width + side,
        over_rows + base_height + under_rows,
        over_rows + base.baseline,
    );
    drawn.overlay(&base, over_rows, 0);
    if let Some(above) = above {
        drawn.overlay(&above, 0, base_width);
    }
    if let Some(below) = below {
        let top = over_rows + base_height + under_rows - below.height();
        drawn.overlay(&below, top, base_width);
    }
    drawn
}

/// A sign with something under it, over it, or both, each in the middle:
/// the limits of a sum.
///
/// ```text
///  n
///  ∑
/// k=1
/// ```
fn limits(base: Block, below: Option<Block>, above: Option<Block>) -> Block {
    let above = above.filter(|above| above.width() > 0);
    let below = below.filter(|below| below.width() > 0);
    let baseline = above.as_ref().map_or(0, Block::height) + base.baseline;
    let parts = above.into_iter().chain([base]).chain(below).collect();
    Block::stacked(parts, Side::Middle, baseline)
}

/// The sign of a sum, a product or an integral, with what it has under
/// and over it.
fn large(sign: char, below: Option<Block>, above: Option<Block>) -> Block {
    match sign {
        '∫' | '∬' | '∭' | '∮' => integral(sign, below, above),
        // The capital letters: every font has them, and at the size of
        // a letter. (The signs made for sums come from whatever other
        // font has them, and small.)
        '∑' => limits(Block::text("Σ"), below, above),
        '∏' => limits(Block::text("Π"), below, above),
        other => limits(Block::text(&other.to_string()), below, above),
    }
}

/// An integral: a stroke three rows tall with a hook at each end, and
/// its limits beside the hooks.
///
/// ```text
/// ╭ ∞
/// │   f(t) dt
/// ╯ 0
/// ```
///
/// Two or three of them are as many strokes side by side, and the one
/// around a closed path has a ring in the middle: the letter `Φ`.
fn integral(sign: char, below: Option<Block>, above: Option<Block>) -> Block {
    let count = match sign {
        '∬' => 2,
        '∭' => 3,
        _ => 1,
    };
    let middle = if sign == '∮' { 'Φ' } else { '│' };
    let strokes = |piece: char| Block::line(std::iter::repeat_n(piece, count));
    let end = |piece: char, limit: Option<Block>| match limit {
        Some(limit) => Block::beside(vec![strokes(piece), limit]),
        None => strokes(piece),
    };
    let (top, bottom) = (end('╭', above), end('╯', below));
    // The rows of the two hooks, and the row between them that the
    // integral stands on.
    let first = top.baseline;
    let baseline = top.height();
    let last = baseline + 1 + bottom.baseline;
    let mut drawn = Block::stacked(vec![top, strokes(middle), bottom], Side::Left, baseline);
    // A limit of several rows leaves a gap in the stroke: it is filled.
    for row in first + 1..last {
        for cell in drawn.rows[row].iter_mut().take(count) {
            if *cell == BLANK {
                *cell = Cell::from('│');
            }
        }
    }
    drawn
}

/// A block between brackets as tall as it is. Around one row they are
/// the ordinary characters; around more, they are drawn with lines and
/// corners, one cell to each row.
fn fenced(open: Option<char>, close: Option<char>, inside: Block) -> Block {
    let height = inside.height();
    let baseline = inside.baseline;
    let column = |bracket: char| Block::column(pieces(bracket, height), baseline);
    let mut parts = Vec::with_capacity(5);
    // Tall brackets get a blank column between them and what they
    // hold, unless what they hold already brings one.
    let needs_room = |at: usize| height > 1 && !inside.is_blank_at(at);
    let last = inside.width().saturating_sub(1);
    let (room_before, room_after) = (needs_room(0), needs_room(last));
    if let Some(open) = open {
        parts.push(column(open));
        if room_before {
            parts.push(Block::blank(1, 1, 0));
        }
    }
    parts.push(inside);
    if let Some(close) = close {
        if room_after {
            parts.push(Block::blank(1, 1, 0));
        }
        parts.push(column(close));
    }
    Block::beside(parts)
}

/// The characters that draw a bracket `height` rows tall, top to bottom.
fn pieces(bracket: char, height: usize) -> Vec<char> {
    if height <= 1 {
        return vec![bracket];
    }
    // The top, the rows between, and the bottom.
    let (top, between, bottom) = match bracket {
        '(' | '{' => ('╭', '│', '╰'),
        ')' | '}' => ('╮', '│', '╯'),
        '[' => ('┌', '│', '└'),
        ']' => ('┐', '│', '┘'),
        '⌊' => ('│', '│', '└'),
        '⌋' => ('│', '│', '┘'),
        '⌈' => ('┌', '│', '│'),
        '⌉' => ('┐', '│', '│'),
        '‖' => ('║', '║', '║'),
        '⟨' | '⟩' | '/' => {
            // Slanted strokes: one way in the top half, the other in
            // the bottom half.
            let (first, second) = match bracket {
                '⟨' => ('╱', '╲'),
                '⟩' => ('╲', '╱'),
                _ => ('╱', '╱'),
            };
            return (0..height)
                .map(|row| {
                    if row < height.div_ceil(2) {
                        first
                    } else {
                        second
                    }
                })
                .collect();
        }
        _ => ('│', '│', '│'),
    };
    let mut drawn = vec![between; height];
    drawn[0] = top;
    drawn[height - 1] = bottom;
    // A brace has a point in the middle, when it is tall enough to.
    if height >= 3 {
        match bracket {
            '{' => drawn[height / 2] = '┤',
            '}' => drawn[height / 2] = '├',
            _ => {}
        }
    }
    drawn
}

/// A block with a mark over it (or, for the line that goes under, under
/// it). Over one character, the mark shares its cell: `ẋ`. Over more, it
/// is on a row of its own.
fn marked(mark: Mark, inside: Block) -> Block {
    let mut inside = if inside.width() == 0 {
        Block::blank(1, 1, 0)
    } else {
        inside
    };
    // One character that has no mark yet takes this one.
    if let [row] = &mut inside.rows[..]
        && let [cell] = &mut row[..]
        && cell.mark.is_none()
        && *cell != BLANK
    {
        cell.mark = Some(match mark {
            Mark::Hat => '\u{302}',
            Mark::Tilde => '\u{303}',
            Mark::Bar => '\u{304}',
            Mark::Dot => '\u{307}',
            Mark::TwoDots => '\u{308}',
            Mark::ThreeDots => '\u{20DB}',
            Mark::Arrow => '\u{20D7}',
            Mark::Under => '\u{332}',
        });
        return inside;
    }
    let width = inside.width();
    let one = |sign: char| Block::text(&sign.to_string());
    let all = |sign: char| Block::line(std::iter::repeat_n(sign, width));
    let sign = match mark {
        Mark::Hat => one('^'),
        Mark::Tilde => one('~'),
        // One dot and two, as accents that stand alone: every font
        // has them, and at the same height.
        Mark::Dot => one('˙'),
        Mark::TwoDots => one('¨'),
        Mark::ThreeDots => one('…'),
        Mark::Bar => all('▁'),
        Mark::Under => all('▔'),
        Mark::Arrow => {
            let shaft = std::iter::repeat_n('─', width - 1);
            Block::line(shaft.chain(['→']))
        }
    };
    if mark == Mark::Under {
        let baseline = inside.baseline;
        Block::stacked(vec![inside, sign], Side::Middle, baseline)
    } else {
        let baseline = inside.baseline + 1;
        Block::stacked(vec![sign, inside], Side::Middle, baseline)
    }
}

/// Blocks in rows and columns. In a row they line up on their baselines;
/// in a column, by what `columns` says.
fn table(rows: &[Vec<Node>], columns: Columns) -> Block {
    let cells: Vec<Vec<Block>> = rows
        .iter()
        .map(|row| row.iter().map(|cell| block(cell, false)).collect())
        .collect();
    let count = cells.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..count)
        .map(|col| {
            let in_column = cells.iter().filter_map(|row| row.get(col));
            in_column.map(Block::width).max().unwrap_or(0)
        })
        .collect();
    let side = |col: usize| match columns {
        Columns::Centered => Side::Middle,
        Columns::Left => Side::Left,
        Columns::Pairs if col.is_multiple_of(2) => Side::Right,
        Columns::Pairs => Side::Left,
    };
    // The blanks before a column.
    let room = |col: usize| match columns {
        _ if col == 0 => 0,
        Columns::Centered | Columns::Left => 2,
        // Inside a pair, the one blank that goes before an `=`;
        // between pairs, a wide gap.
        Columns::Pairs if col.is_multiple_of(2) => 4,
        Columns::Pairs => 1,
    };

    let mut lines: Vec<Block> = Vec::with_capacity(cells.len());
    for row in cells {
        let mut parts = Vec::with_capacity(count * 2);
        let mut row = row.into_iter();
        for (col, &width) in widths.iter().enumerate() {
            if room(col) > 0 {
                parts.push(Block::blank(room(col), 1, 0));
            }
            let cell = row.next().unwrap_or_else(|| Block::blank(0, 1, 0));
            parts.push(cell.widened(width, side(col)));
        }
        lines.push(Block::beside(parts));
    }

    // Lines go one under another. Where one reaches down under the row
    // it stands on, or the next reaches up over its own, a blank row
    // goes between them to tell them apart.
    // The two cases of a function get one too: a brace needs a row in
    // the middle for its point, and with two rows there is none.
    let is_pair_of_cases = columns == Columns::Left && lines.len() == 2;
    let mut stacked: Vec<Block> = Vec::with_capacity(lines.len() * 2);
    let mut single_baseline = 0;
    for line in lines {
        if let Some(last) = stacked.last()
            && (last.depth() > 0 || line.baseline > 0 || is_pair_of_cases)
        {
            stacked.push(Block::blank(line.width(), 1, 0));
        }
        single_baseline = line.baseline;
        stacked.push(line);
    }
    let is_single = stacked.len() == 1;
    let height: usize = stacked.iter().map(Block::height).sum();
    // One row stands on its own baseline; several, on their middle row.
    let baseline = if is_single {
        single_baseline
    } else {
        height.saturating_sub(1) / 2
    };
    if stacked.is_empty() {
        return Block::blank(0, 1, 0);
    }
    Block::stacked(stacked, Side::Left, baseline)
}
