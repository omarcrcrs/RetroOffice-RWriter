//! The document: a list of paragraphs, each one a row of characters.
//!
//! In the typewriter model every character takes exactly one cell on paper.
//! A paragraph is therefore stored as a plain `Vec<char>`, where the index of
//! a character is also the number of cells before it. Editing is inserting
//! into and removing from that vector.
//!
//! How each character looks (bold, italic, underlined) is kept in a second
//! vector of the same length, one `Format` per character. Bold and italic
//! letters of a typewriter font are as wide as plain ones, so formatting
//! never moves the text.
//!
//! Characters that would take zero or two cells (combining accents, emoji,
//! East Asian characters, tabs) are not accepted yet. Accented letters typed
//! as a single character, such as `á` and `ñ`, take one cell and work.
//!
//! A table is not a separate kind of thing: each of its cells is a
//! paragraph that carries a mark saying which cell of its row it is (see
//! `Cell`). Typing in a cell, formatting it and undoing are then what they
//! are everywhere else. What is different is kept in a few places: a row
//! is never left with a cell missing (see `Document::removal`).
//!
//! A picture is not a separate kind of thing either: it is part of the
//! style of a paragraph, whose text is its caption (see `Picture`). In the
//! text the picture comes right before the first character of that
//! paragraph, and that one idea says what every edit does with it:
//!
//! - Cutting the paragraph in two leaves the picture with the first part.
//! - A stretch of text that is taken away or copied has the picture in it
//!   when it goes over the start of the paragraph: from the paragraph
//!   before to anywhere after the first character of this one.
//! - Whole paragraphs taken away or copied have their pictures with them.
//! - Backspace at the start of the caption, and Delete at the end of the
//!   text before, take the picture away and nothing else.
//!
//! The pictures themselves, the bytes of their files, are kept by the
//! document on the side, each under a name worked out from its bytes.

use std::ops::Range;
use std::sync::Arc;

use unicode_width::UnicodeWidthChar;

use crate::page::PageSetup;
use crate::picture::{Picture, PictureData, PictureId};

/// Whether a character can be stored in a document: it must be exactly one
/// cell wide.
pub fn fits_one_cell(character: char) -> bool {
    character.width() == Some(1)
}

/// A position in the text: the gap just before a character, or the end of a
/// paragraph.
///
/// Positions compare in reading order: `a < b` when `a` comes first in the
/// text. (The comparison goes field by field, so the order of the fields
/// below matters.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TextPosition {
    /// Index of the paragraph in the document.
    pub paragraph: usize,
    /// How many characters of that paragraph come before the position.
    pub offset: usize,
}

impl TextPosition {
    pub fn new(paragraph: usize, offset: usize) -> Self {
        Self { paragraph, offset }
    }
}

/// One of the ways a character can be made to stand out. Each can be
/// switched on and off on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribute {
    Bold,
    Italic,
    Underline,
}

impl Attribute {
    /// All of them, in the order they are shown and written.
    pub const ALL: [Attribute; 3] = [Attribute::Bold, Attribute::Italic, Attribute::Underline];
}

/// How one character looks: which attributes it has. The default is plain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Format {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Format {
    /// Whether the format has an attribute.
    pub fn has(self, attribute: Attribute) -> bool {
        match attribute {
            Attribute::Bold => self.bold,
            Attribute::Italic => self.italic,
            Attribute::Underline => self.underline,
        }
    }

    /// The same format with one attribute switched on or off.
    pub fn with(mut self, attribute: Attribute, on: bool) -> Format {
        match attribute {
            Attribute::Bold => self.bold = on,
            Attribute::Italic => self.italic = on,
            Attribute::Underline => self.underline = on,
        }
        self
    }

    /// Whether no attribute is on.
    pub fn is_plain(self) -> bool {
        self == Format::default()
    }
}

/// How the lines of a paragraph sit between the margins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    /// Every line starts at the left margin. This is how text starts out.
    #[default]
    Left,
    /// Every line has the same room on both sides.
    Center,
    /// Every line ends at the right margin.
    Right,
    /// Every line but the last of the paragraph runs from margin to margin:
    /// the spaces between its words are stretched to fill it.
    Justified,
}

/// The kinds of list a paragraph can be an item of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// Every item starts with a bullet.
    Bullets,
    /// Every item starts with its number: 1, 2, 3 and so on. The numbers
    /// are not stored; they follow from the order of the items.
    Numbers,
}

/// The place of a paragraph in a table: it is one cell of a row.
///
/// A row is `columns` paragraphs one after another, with `column` going
/// from 0 up. Rows that follow each other with the same widths are one
/// table. Nothing else is stored: the table is its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// Which cell of its row this is, counted from 0.
    pub column: u8,
    /// How many cells the row has.
    pub columns: u8,
    /// How many characters fit across the cell.
    pub width: u8,
}

/// The narrowest a cell can be, in characters.
pub const MIN_CELL_WIDTH: u8 = 1;

/// The cells around the text of every table cell that are not for text: a
/// blank one on each side of it, and the rule that closes the cell on the
/// right. The table starts with one more rule, on its left.
pub const CELL_FRAME: u16 = 3;

/// Widths that make `columns` cells of the same size fill a row `room`
/// cells across, rules and blanks included. When the room cannot be
/// shared evenly, the first cells get the cells left over. `None` when
/// that many columns do not fit.
pub fn even_widths(columns: usize, room: u16) -> Option<Vec<u8>> {
    let count = u8::try_from(columns).ok().filter(|&count| count > 0)?;
    let count = u16::from(count);
    let for_text = room.checked_sub(1 + CELL_FRAME * count)?;
    let (share, left_over) = (for_text / count, for_text % count);
    if share < u16::from(MIN_CELL_WIDTH) {
        return None;
    }
    (0..count)
        .map(|column| u8::try_from(share + u16::from(column < left_over)).ok())
        .collect()
}

/// Takes the cell mark away from every style that is not part of a whole
/// row: `columns` styles in a row, numbered from 0. Used on text that is
/// about to be put into a document, so that it never brings half a row.
fn strip_stray_cells(styles: &mut [ParagraphStyle]) {
    let mut index = 0;
    while index < styles.len() {
        let whole = styles[index].cell.and_then(|first| {
            let columns = usize::from(first.columns);
            let row = styles.get(index..index + columns)?;
            let is_whole = row.iter().enumerate().all(|(column, style)| {
                style.cell.is_some_and(|cell| {
                    usize::from(cell.column) == column && cell.columns == first.columns
                })
            });
            (columns > 0 && is_whole).then_some(columns)
        });
        match whole {
            Some(columns) => index += columns,
            None => {
                styles[index].cell = None;
                index += 1;
            }
        }
    }
}

/// What a paragraph has as a whole, apart from its text: how it is aligned,
/// whether it is an item of a list, whether it is a cell of a table, and
/// the picture it has above its text, if any.
///
/// A paragraph with a picture is neither an item of a list nor a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParagraphStyle {
    pub alignment: Alignment,
    pub list: Option<List>,
    pub cell: Option<Cell>,
    pub picture: Option<Picture>,
}

impl ParagraphStyle {
    /// The same style for a paragraph that is not a cell of a table.
    pub fn outside_tables(self) -> Self {
        Self { cell: None, ..self }
    }

    /// The same style with no picture: what text has when it is cut away
    /// from the start of its paragraph, where the picture stays.
    pub fn without_picture(self) -> Self {
        Self {
            picture: None,
            ..self
        }
    }
}

/// A table, as found in a document: the rows that follow each other with
/// the same widths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Number of the paragraph that is its first cell.
    pub first: usize,
    /// How many rows it has.
    pub rows: usize,
    /// How many characters fit across each column.
    pub widths: Vec<u8>,
}

impl Table {
    pub fn columns(&self) -> usize {
        self.widths.len()
    }

    /// The numbers of the paragraphs that are its cells.
    pub fn paragraphs(&self) -> Range<usize> {
        self.first..self.first + self.rows * self.columns()
    }

    /// The row and the column of the cell that is paragraph `index`,
    /// which must be one of the table's.
    pub fn place_of(&self, index: usize) -> (usize, usize) {
        let offset = index.saturating_sub(self.first);
        (offset / self.columns(), offset % self.columns())
    }

    /// The number of the paragraph that is the cell at a row and a column.
    pub fn cell(&self, row: usize, column: usize) -> usize {
        self.first + row * self.columns() + column
    }
}

/// One edit of a document, small enough to be undone exactly.
///
/// Everything the editor does to the text is one of these six, or several
/// in a row. Each has an opposite, which is what makes undo possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Put `character` at `at`; what was there moves to the right.
    Insert {
        at: TextPosition,
        character: char,
        format: Format,
    },
    /// Take away `character`, which sits right after `at`. Its format is
    /// kept here so that undoing brings it back the way it looked.
    Remove {
        at: TextPosition,
        character: char,
        format: Format,
    },
    /// Change how the character right after `at` looks.
    Reformat {
        at: TextPosition,
        from: Format,
        to: Format,
    },
    /// Change the style (alignment, list) of paragraph number `paragraph`.
    Restyle {
        paragraph: usize,
        from: ParagraphStyle,
        to: ParagraphStyle,
    },
    /// Cut a paragraph in two at `at`. The first part keeps its style and
    /// the second gets `second`.
    Split {
        at: TextPosition,
        second: ParagraphStyle,
    },
    /// Glue the paragraph that ends at `at` to the one after it. The result
    /// keeps the style of the first. `second` is the style the other one
    /// had, kept here so that undoing gives it back.
    Join {
        at: TextPosition,
        second: ParagraphStyle,
    },
}

impl Change {
    /// The change that undoes this one.
    pub fn inverse(self) -> Change {
        match self {
            Change::Insert {
                at,
                character,
                format,
            } => Change::Remove {
                at,
                character,
                format,
            },
            Change::Remove {
                at,
                character,
                format,
            } => Change::Insert {
                at,
                character,
                format,
            },
            Change::Reformat { at, from, to } => Change::Reformat {
                at,
                from: to,
                to: from,
            },
            Change::Restyle {
                paragraph,
                from,
                to,
            } => Change::Restyle {
                paragraph,
                from: to,
                to: from,
            },
            Change::Split { at, second } => Change::Join { at, second },
            Change::Join { at, second } => Change::Split { at, second },
        }
    }
}

/// What a removal does with the table rows that are whole in its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
    /// They go, like any paragraph: taking whole paragraphs away.
    Go,
    /// They go only if the range leaves their table; if it starts and
    /// ends inside it, they are emptied. Removing a stretch of text.
    GoWhenLeft,
}

/// Which style the one paragraph left by a removal has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    /// That of the first paragraph of the range.
    First,
    /// That of the last, because the range starts at the very beginning
    /// of the first and leaves nothing of its text. The picture of the
    /// first comes before that beginning, though: if it has one, the
    /// picture stays and so does its style.
    Last,
    /// That of the last, which is the paragraph after the ones taken away
    /// whole, pictures and all.
    Below,
}

/// What `Document::insertion` works out for a piece of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insertion {
    /// The changes that put the text in, in the order to make them.
    pub changes: Vec<Change>,
    /// The position just after the text once it is in.
    pub end: TextPosition,
}

/// One paragraph: the text between two presses of Enter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paragraph {
    chars: Vec<char>,
    /// How each character looks. Always as long as `chars`.
    formats: Vec<Format>,
    style: ParagraphStyle,
}

impl Paragraph {
    /// Builds a plain paragraph from text, dropping characters that cannot
    /// be stored.
    pub fn from_text(text: &str) -> Self {
        let mut paragraph = Self::default();
        for character in text.chars() {
            paragraph.push(character, Format::default());
        }
        paragraph
    }

    /// Adds a character at the end. Returns `false`, adding nothing, if the
    /// character cannot be stored.
    pub fn push(&mut self, character: char, format: Format) -> bool {
        let fits = fits_one_cell(character);
        if fits {
            self.chars.push(character);
            self.formats.push(format);
        }
        fits
    }

    /// The characters of the paragraph, one per cell.
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// How each character looks: `formats()[i]` goes with `chars()[i]`.
    pub fn formats(&self) -> &[Format] {
        &self.formats
    }

    /// How the lines of the paragraph sit between the margins.
    pub fn alignment(&self) -> Alignment {
        self.style.alignment
    }

    /// The kind of list the paragraph is an item of, if it is one.
    pub fn list(&self) -> Option<List> {
        self.style.list
    }

    /// Which cell of a table row the paragraph is, if it is one.
    pub fn cell(&self) -> Option<Cell> {
        self.style.cell
    }

    /// The picture the paragraph has above its text, if it has one.
    pub fn picture(&self) -> Option<Picture> {
        self.style.picture
    }

    /// Alignment, list, cell and picture together.
    pub fn style(&self) -> ParagraphStyle {
        self.style
    }

    /// Sets the style of a paragraph that is not in a document yet. Inside
    /// a document, style changes go through `Document::aligning` and
    /// `Document::listing` so that they can be undone.
    pub fn set_style(&mut self, style: ParagraphStyle) {
        self.style = style;
    }

    /// Number of characters, which is also the number of cells.
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The paragraph as an ordinary string.
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }
}

/// A piece of text with its formats, outside any document. This is what the
/// clipboard holds between a copy and a paste.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fragment {
    /// The pieces between paragraph breaks: two paragraphs here mean one
    /// break. No paragraphs at all means no text.
    paragraphs: Vec<Paragraph>,
    /// Whether the paragraphs carry styles worth keeping. Text cut from a
    /// document does; text that came from outside has none of its own.
    keeps_styles: bool,
}

impl Fragment {
    /// Builds a fragment from plain text, all of it in one format. Also
    /// returns how many characters had to be left out because they cannot
    /// be stored.
    ///
    /// Every line break becomes a paragraph break, and a tab becomes a space
    /// so that the words around it stay apart.
    pub fn from_text(text: &str, format: Format) -> (Self, usize) {
        let mut paragraphs = vec![Paragraph::default()];
        let mut skipped = 0;

        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            match character {
                // Windows ends lines with "\r\n" and terminals paste a bare
                // "\r" for each line break: all three mean one break.
                '\r' | '\n' => {
                    if character == '\r' && characters.peek() == Some(&'\n') {
                        characters.next();
                    }
                    paragraphs.push(Paragraph::default());
                }
                _ => {
                    let character = if character == '\t' { ' ' } else { character };
                    // `paragraphs` starts with one and only grows.
                    let last = paragraphs.len() - 1;
                    if !paragraphs[last].push(character, format) {
                        skipped += 1;
                    }
                }
            }
        }
        let fragment = Self {
            paragraphs,
            keeps_styles: false,
        };
        (fragment, skipped)
    }

    /// The text without its formats, with a line break at every paragraph break.
    pub fn text(&self) -> String {
        let paragraphs: Vec<String> = self.paragraphs.iter().map(Paragraph::text).collect();
        paragraphs.join("\n")
    }

    /// The same text with every paragraph in the given style, to be kept
    /// when pasted. For text from outside, which has no styles of its own,
    /// when it is to arrive as paragraphs like the one it lands next to.
    pub fn in_style(&self, style: ParagraphStyle) -> Fragment {
        let mut fragment = self.clone();
        for paragraph in &mut fragment.paragraphs {
            // Like it in everything but its picture, which is its own.
            paragraph.style = style.without_picture();
        }
        fragment.keeps_styles = true;
        fragment
    }

    /// The same text ending in one more paragraph break. Pasted inside a
    /// paragraph, whole paragraphs then stay whole, and what was after the
    /// cursor starts a paragraph of its own.
    pub fn followed_by_break(&self) -> Fragment {
        let mut fragment = self.clone();
        fragment.paragraphs.push(Paragraph::default());
        fragment
    }

    /// Whether any of its paragraphs is a cell of a table.
    pub fn has_cells(&self) -> bool {
        self.keeps_styles
            && self
                .paragraphs
                .iter()
                .any(|paragraph| paragraph.style.cell.is_some())
    }

    /// The pictures its paragraphs have, in order. Empty for text that
    /// came from outside.
    pub fn pictures(&self) -> Vec<PictureId> {
        let pictures = self.paragraphs.iter().filter_map(Paragraph::picture);
        pictures
            .filter(|_| self.keeps_styles)
            .map(|picture| picture.id)
            .collect()
    }

    /// How many paragraphs the fragment is made of. A fragment copied by
    /// whole paragraphs can be one empty paragraph: no characters, and
    /// still something to paste.
    pub fn paragraph_count(&self) -> usize {
        self.paragraphs.len()
    }

    /// Number of characters, counting every paragraph break as one.
    pub fn len(&self) -> usize {
        let characters: usize = self.paragraphs.iter().map(Paragraph::len).sum();
        characters + self.paragraphs.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A whole document: its page setup, its paragraphs and its pictures.
///
/// A document always has at least one paragraph, even if it is empty, so the
/// cursor always has somewhere to be.
#[derive(Debug, Clone)]
pub struct Document {
    pub page: PageSetup,
    paragraphs: Vec<Paragraph>,
    /// The pictures that paragraphs can show. A picture stays here once it
    /// is in, even if no paragraph shows it any more: undoing can bring
    /// back one that does. The ones in use are what a file gets.
    pictures: Vec<Arc<PictureData>>,
}

/// Two documents are the same when they have the same page, the same
/// paragraphs, and the same pictures in them. Pictures that are kept but
/// not shown do not count: they are not part of what the document says.
impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        self.page == other.page
            && self.paragraphs == other.paragraphs
            && self
                .pictures_in_use()
                .into_iter()
                .all(|id| self.picture_data(id) == other.picture_data(id))
    }
}

impl Document {
    /// An empty document: one paragraph with no text.
    pub fn new(page: PageSetup) -> Self {
        Self::from_paragraphs(page, Vec::new())
    }

    /// A document with the given text. Every line break starts a new paragraph.
    pub fn from_text(page: PageSetup, text: &str) -> Self {
        // `split` always yields at least one piece, so there is always a paragraph.
        Self::from_paragraphs(page, text.split('\n').map(Paragraph::from_text).collect())
    }

    /// A document made of the given paragraphs. With none, it gets an empty one.
    pub fn from_paragraphs(page: PageSetup, mut paragraphs: Vec<Paragraph>) -> Self {
        if paragraphs.is_empty() {
            paragraphs.push(Paragraph::default());
        }
        Self {
            page,
            paragraphs,
            pictures: Vec::new(),
        }
    }

    pub fn paragraphs(&self) -> &[Paragraph] {
        &self.paragraphs
    }

    // ----- Pictures -----

    /// Gives the document a picture to keep, and returns the name by which
    /// paragraphs can show it. A picture it already has is not kept twice.
    ///
    /// This is not an edit: nothing of what the document says changes
    /// until a paragraph shows the picture (see `picture_insertion`).
    pub fn add_picture(&mut self, data: Arc<PictureData>) -> PictureId {
        let id = data.id();
        if self.picture_data(id).is_none() {
            self.pictures.push(data);
        }
        id
    }

    /// The picture kept under a name, if the document has it.
    pub fn picture_data(&self, id: PictureId) -> Option<&Arc<PictureData>> {
        self.pictures.iter().find(|data| data.id() == id)
    }

    /// The names of the pictures that paragraphs show, each one once, in
    /// the order they first appear.
    pub fn pictures_in_use(&self) -> Vec<PictureId> {
        let mut names = Vec::new();
        for picture in self.paragraphs.iter().filter_map(Paragraph::picture) {
            if !names.contains(&picture.id) {
                names.push(picture.id);
            }
        }
        names
    }

    /// The whole text, with a line break between paragraphs.
    pub fn text(&self) -> String {
        let paragraphs: Vec<String> = self.paragraphs.iter().map(Paragraph::text).collect();
        paragraphs.join("\n")
    }

    /// The position after the last character of the document.
    pub fn end(&self) -> TextPosition {
        let last = self.paragraphs.len() - 1;
        TextPosition::new(last, self.paragraphs[last].len())
    }

    /// The valid position nearest to `position`.
    pub fn clamp(&self, position: TextPosition) -> TextPosition {
        let paragraph = position.paragraph.min(self.paragraphs.len() - 1);
        let offset = position.offset.min(self.paragraphs[paragraph].len());
        TextPosition::new(paragraph, offset)
    }

    /// The position one character to the left, crossing into the previous
    /// paragraph if needed. At the start of the document it stays put.
    pub fn position_before(&self, position: TextPosition) -> TextPosition {
        let position = self.clamp(position);
        if position.offset > 0 {
            TextPosition::new(position.paragraph, position.offset - 1)
        } else if position.paragraph > 0 {
            let previous = position.paragraph - 1;
            TextPosition::new(previous, self.paragraphs[previous].len())
        } else {
            position
        }
    }

    /// The position one character to the right, crossing into the next
    /// paragraph if needed. At the end of the document it stays put.
    pub fn position_after(&self, position: TextPosition) -> TextPosition {
        let position = self.clamp(position);
        if position.offset < self.paragraphs[position.paragraph].len() {
            TextPosition::new(position.paragraph, position.offset + 1)
        } else if position.paragraph + 1 < self.paragraphs.len() {
            TextPosition::new(position.paragraph + 1, 0)
        } else {
            position
        }
    }

    /// The start of the next word (what `w` does). A word is a run of
    /// characters with no spaces in it. From the last word of a paragraph it
    /// moves to the start of the next paragraph.
    pub fn next_word_start(&self, position: TextPosition) -> TextPosition {
        let position = self.clamp(position);
        let chars = self.paragraphs[position.paragraph].chars();
        let mut offset = position.offset;
        // Leave the current word, then the spaces after it.
        while offset < chars.len() && chars[offset] != ' ' {
            offset += 1;
        }
        while offset < chars.len() && chars[offset] == ' ' {
            offset += 1;
        }

        let is_last_paragraph = position.paragraph + 1 == self.paragraphs.len();
        if offset < chars.len() || is_last_paragraph {
            TextPosition::new(position.paragraph, offset)
        } else {
            TextPosition::new(position.paragraph + 1, 0)
        }
    }

    /// The start of the current word, or of the previous one when already
    /// there (what `b` does). From the start of a paragraph it moves to the
    /// last word of the previous paragraph.
    pub fn previous_word_start(&self, position: TextPosition) -> TextPosition {
        let mut position = self.clamp(position);
        if position.offset == 0 {
            if position.paragraph == 0 {
                return position;
            }
            let previous = position.paragraph - 1;
            position = TextPosition::new(previous, self.paragraphs[previous].len());
        }

        let chars = self.paragraphs[position.paragraph].chars();
        let mut offset = position.offset;
        // Step back over spaces, then over the word before them.
        while offset > 0 && chars[offset - 1] == ' ' {
            offset -= 1;
        }
        while offset > 0 && chars[offset - 1] != ' ' {
            offset -= 1;
        }
        TextPosition::new(position.paragraph, offset)
    }

    /// The last character of the current word, or of the next word when
    /// already there (what `e` does). After the last word of the document it
    /// stays put.
    pub fn word_end(&self, position: TextPosition) -> TextPosition {
        let start = self.clamp(position);
        let mut paragraph = start.paragraph;
        let mut offset = start.offset + 1;

        loop {
            let chars = self.paragraphs[paragraph].chars();
            while offset < chars.len() && chars[offset] == ' ' {
                offset += 1;
            }
            if offset < chars.len() {
                // On a word: walk to its last character.
                while offset + 1 < chars.len() && chars[offset + 1] != ' ' {
                    offset += 1;
                }
                return TextPosition::new(paragraph, offset);
            }
            // No more words in this paragraph: try the next one.
            if paragraph + 1 == self.paragraphs.len() {
                return start;
            }
            paragraph += 1;
            offset = 0;
        }
    }

    /// The stretch of text around `position` that a double click selects:
    /// the word there, or the run of spaces if it falls between words. At
    /// the end of a paragraph it is the last word. Returns its start and the
    /// position just after it; the two are equal in an empty paragraph.
    pub fn word_at(&self, position: TextPosition) -> (TextPosition, TextPosition) {
        let position = self.clamp(position);
        let chars = self.paragraphs[position.paragraph].chars();
        if chars.is_empty() {
            return (position, position);
        }
        let on = position.offset.min(chars.len() - 1);
        let is_space = chars[on] == ' ';
        let same_kind = |&character: &char| (character == ' ') == is_space;

        let before = chars[..on]
            .iter()
            .rev()
            .take_while(|c| same_kind(c))
            .count();
        let after = chars[on..].iter().take_while(|c| same_kind(c)).count();
        (
            TextPosition::new(position.paragraph, on - before),
            TextPosition::new(position.paragraph, on + after),
        )
    }

    // ----- Tables -----

    /// The paragraphs that make up the table row that paragraph `index` is
    /// a cell of. `None` when the paragraph is not a cell, or when its row
    /// is not whole (which no edit made through this type leaves behind).
    pub fn row_of(&self, index: usize) -> Option<Range<usize>> {
        let cell = self.paragraphs.get(index)?.style.cell?;
        let first = index.checked_sub(usize::from(cell.column))?;
        let row = first..first + usize::from(cell.columns);
        let cells = self.paragraphs.get(row.clone())?;
        let is_whole = cells.iter().enumerate().all(|(column, paragraph)| {
            paragraph.style.cell.is_some_and(|other| {
                usize::from(other.column) == column && other.columns == cell.columns
            })
        });
        is_whole.then_some(row)
    }

    /// How many characters fit across each cell of a row.
    fn widths_of(&self, row: Range<usize>) -> Vec<u8> {
        self.paragraphs[row]
            .iter()
            .map(|paragraph| paragraph.style.cell.map_or(0, |cell| cell.width))
            .collect()
    }

    /// The table that paragraph `index` is a cell of: its row, and the
    /// rows right above and below it that have the same widths.
    pub fn table_of(&self, index: usize) -> Option<Table> {
        let row = self.row_of(index)?;
        let widths = self.widths_of(row.clone());
        let columns = widths.len();
        let is_same = |first: usize| {
            self.row_of(first)
                .is_some_and(|other| other.start == first && self.widths_of(other) == widths)
        };
        let mut first = row.start;
        while first >= columns && is_same(first - columns) {
            first -= columns;
        }
        let mut end = row.end;
        while is_same(end) {
            end += columns;
        }
        Some(Table {
            first,
            rows: (end - first) / columns,
            widths,
        })
    }

    /// Whether every cell is part of a whole row, and no cell and no
    /// paragraph with a picture is an item of a list or both things at
    /// once. Always true for a document that was only changed through the
    /// changes this type works out; the tests lean on it.
    pub fn is_well_formed(&self) -> bool {
        self.paragraphs
            .iter()
            .enumerate()
            .all(|(index, paragraph)| {
                let style = paragraph.style;
                let is_plain = style.list.is_none();
                match (style.cell, style.picture) {
                    (None, None) => true,
                    (Some(_), None) => is_plain && self.row_of(index).is_some(),
                    (None, Some(_)) => is_plain,
                    (Some(_), Some(_)) => false,
                }
            })
    }

    /// The changes that put an empty table in at `at`, with `rows` rows and
    /// a column for each of `widths`. The paragraph is cut in two there:
    /// what was before the cursor stays above the table, and what was
    /// after it goes below. A table therefore always has a paragraph after
    /// it. Nothing is made inside another table.
    ///
    /// `end` is the start of the first cell.
    pub fn table_insertion(&self, at: TextPosition, widths: &[u8], rows: usize) -> Insertion {
        let at = self.clamp(at);
        let here = self.paragraphs[at.paragraph].style;
        let columns = u8::try_from(widths.len()).unwrap_or(0);
        if here.cell.is_some() || columns == 0 || rows == 0 {
            return Insertion {
                changes: Vec::new(),
                end: at,
            };
        }
        let mut changes = Vec::new();
        // With text before the cursor, the table goes after that text,
        // and after the picture of the paragraph if it has one: only
        // the text after the cursor goes below the table.
        let (first, here) = if at.offset > 0 {
            let below = here.without_picture();
            changes.push(Change::Split { at, second: below });
            (at.paragraph + 1, below)
        } else {
            (at.paragraph, here)
        };
        let cells = (0..rows).flat_map(|_| (0..columns).zip(widths));
        for (number, (column, &width)) in cells.enumerate() {
            // An empty paragraph in front of what is below the table,
            // which then becomes the next cell.
            changes.push(Change::Split {
                at: TextPosition::new(first + number, 0),
                second: here,
            });
            changes.push(Change::Restyle {
                paragraph: first + number,
                from: here,
                to: ParagraphStyle {
                    cell: Some(Cell {
                        column,
                        columns,
                        width,
                    }),
                    ..ParagraphStyle::default()
                },
            });
        }
        Insertion {
            changes,
            end: TextPosition::new(first, 0),
        }
    }

    /// The changes that add an empty row to a table, below the row that
    /// paragraph `index` is a cell of, or above it. Each new cell is like
    /// the one next to it in that row: as wide, and aligned the same way.
    /// Nothing if the paragraph is not a cell.
    ///
    /// `end` is the start of the first cell of the new row.
    pub fn row_insertion(&self, index: usize, below: bool) -> Insertion {
        let Some(row) = self.row_of(index) else {
            return Insertion {
                changes: Vec::new(),
                end: self.clamp(TextPosition::new(index, 0)),
            };
        };
        let cells = self.paragraphs[row.clone()]
            .iter()
            .map(|cell| Paragraph {
                style: cell.style,
                ..Paragraph::default()
            })
            .collect();
        let fragment = Fragment {
            paragraphs: cells,
            keeps_styles: true,
        };
        let place = if below { row.end } else { row.start };
        Insertion {
            changes: self.paragraphs_insertion(place, &fragment).changes,
            end: TextPosition::new(place, 0),
        }
    }

    /// The changes that add an empty column to a table, right after the
    /// column of the cell that is paragraph `index`, or right before it.
    /// The columns then share the width of the page again, all the same.
    /// Each new cell is aligned like the one it was made next to.
    ///
    /// Nothing if the paragraph is not a cell, or if the page has no room
    /// for one more column. `end` is the start of the new cell in the row
    /// of paragraph `index`.
    pub fn column_insertion(&self, index: usize, after: bool) -> Insertion {
        let nothing = Insertion {
            changes: Vec::new(),
            end: self.clamp(TextPosition::new(index, 0)),
        };
        let Some(table) = self.table_of(index) else {
            return nothing;
        };
        let columns = table.columns();
        let room = self.page.text_area().cols;
        let (Some(widths), Ok(count)) = (even_widths(columns + 1, room), u8::try_from(columns + 1))
        else {
            return nothing;
        };
        let (row, column) = table.place_of(index);
        // Which cell of every row the new one is.
        let place = column + usize::from(after);

        let mut changes = Vec::new();
        // From the last row up, so that the rows still to do stay where
        // they are.
        for first in (0..table.rows).rev().map(|row| table.cell(row, 0)) {
            let style = |cell: usize| self.paragraphs[first + cell].style;
            // An empty paragraph where the new cell goes: in front of the
            // cell that is there now, or after the last one.
            let split = if place < columns {
                Change::Split {
                    at: TextPosition::new(first + place, 0),
                    second: style(place),
                }
            } else {
                Change::Split {
                    at: self.end_of(first + columns - 1),
                    second: style(columns - 1),
                }
            };
            changes.push(split);
            // Every cell of the row gets its new number and its new width.
            for (cell, &width) in widths.iter().enumerate() {
                // The style it has right now, and the alignment to keep.
                let (now, alignment) = match cell.cmp(&place) {
                    std::cmp::Ordering::Less => (style(cell), style(cell).alignment),
                    std::cmp::Ordering::Equal => {
                        (style(place.min(columns - 1)), style(column).alignment)
                    }
                    std::cmp::Ordering::Greater => (style(cell - 1), style(cell - 1).alignment),
                };
                let to = ParagraphStyle {
                    alignment,
                    // In range: there are `count` widths, and `count` is a `u8`.
                    cell: Some(Cell {
                        column: cell as u8,
                        columns: count,
                        width,
                    }),
                    ..ParagraphStyle::default()
                };
                if to != now {
                    changes.push(Change::Restyle {
                        paragraph: first + cell,
                        from: now,
                        to,
                    });
                }
            }
        }
        Insertion {
            changes,
            end: TextPosition::new(table.first + row * (columns + 1) + place, 0),
        }
    }

    /// The changes that take away the column of the cell that is
    /// paragraph `index`, text and all, from every row of its table. The
    /// columns that are left share the width of the page, all the same.
    /// The only column of a table takes the table with it.
    ///
    /// Nothing if the paragraph is not a cell. `end` is where the cursor
    /// belongs afterwards: the cell that took the place of the one it was
    /// in.
    pub fn column_removal(&self, index: usize) -> Insertion {
        let nothing = Insertion {
            changes: Vec::new(),
            end: self.clamp(TextPosition::new(index, 0)),
        };
        let Some(table) = self.table_of(index) else {
            return nothing;
        };
        let columns = table.columns();
        let cells = table.paragraphs();
        if columns == 1 {
            return Insertion {
                changes: self.paragraphs_removal(cells.start, cells.end - 1),
                end: TextPosition::new(cells.start, 0),
            };
        }
        let room = self.page.text_area().cols;
        let (Some(widths), Ok(count)) = (even_widths(columns - 1, room), u8::try_from(columns - 1))
        else {
            return nothing;
        };
        let (row, column) = table.place_of(index);

        let mut changes = Vec::new();
        for first in (0..table.rows).rev().map(|row| table.cell(row, 0)) {
            let style = |cell: usize| self.paragraphs[first + cell].style;
            let gone = first + column;
            // First the text of the cell, from its end.
            for offset in (0..self.paragraphs[gone].len()).rev() {
                changes.push(self.removal_of(TextPosition::new(gone, offset)));
            }
            // Then the empty paragraph: glued to the cell before it, or
            // for the first of the row, to the one after.
            changes.push(if column > 0 {
                Change::Join {
                    at: self.end_of(gone - 1),
                    second: style(column),
                }
            } else {
                Change::Join {
                    at: TextPosition::new(gone, 0),
                    second: style(1),
                }
            });
            // The cells that are left get their new numbers and widths.
            for (cell, &width) in widths.iter().enumerate() {
                // The cell whose text this one holds, as it was numbered.
                let held = cell + usize::from(cell >= column);
                // Glued to the one after it, the first kept its own style.
                let now = if column == 0 && cell == 0 {
                    style(0)
                } else {
                    style(held)
                };
                let to = ParagraphStyle {
                    alignment: style(held).alignment,
                    // In range: there are `count` widths, and `count` is a `u8`.
                    cell: Some(Cell {
                        column: cell as u8,
                        columns: count,
                        width,
                    }),
                    ..ParagraphStyle::default()
                };
                if to != now {
                    changes.push(Change::Restyle {
                        paragraph: first + cell,
                        from: now,
                        to,
                    });
                }
            }
        }
        Insertion {
            changes,
            end: TextPosition::new(
                table.first + row * (columns - 1) + column.min(columns - 2),
                0,
            ),
        }
    }

    // ----- Pictures in the text -----

    /// The changes that put a picture in at `at`, in a paragraph of its
    /// own whose text, empty to begin with, is its caption. The picture
    /// must be one the document has been given (see `add_picture`).
    ///
    /// An empty paragraph takes the picture itself. Any other is cut at
    /// `at`: the text before stays above the picture, and the text after
    /// goes below it, in a paragraph of its own. The picture is aligned
    /// like the text it is put in. Nothing is put inside a table.
    ///
    /// `end` is the start of the caption.
    pub fn picture_insertion(&self, at: TextPosition, picture: Picture) -> Insertion {
        let at = self.clamp(at);
        let paragraph = &self.paragraphs[at.paragraph];
        let here = paragraph.style;
        if here.cell.is_some() {
            return Insertion {
                changes: Vec::new(),
                end: at,
            };
        }
        let with_picture = ParagraphStyle {
            alignment: here.alignment,
            list: None,
            cell: None,
            picture: Some(picture),
        };
        let mut changes = Vec::new();
        let place = if here.picture.is_none() && at.offset == 0 {
            // At the start of a paragraph: an empty one in front of its
            // text, or the paragraph itself when it has none.
            if !paragraph.is_empty() {
                changes.push(Change::Split { at, second: here });
            }
            changes.push(Change::Restyle {
                paragraph: at.paragraph,
                from: here,
                to: with_picture,
            });
            at.paragraph
        } else {
            // After the text before `at`, and after the picture of the
            // paragraph if it has one of its own.
            let text = here.without_picture();
            let place = at.paragraph + 1;
            changes.push(Change::Split { at, second: text });
            if at.offset < paragraph.len() {
                changes.push(Change::Split {
                    at: TextPosition::new(place, 0),
                    second: text,
                });
            }
            changes.push(Change::Restyle {
                paragraph: place,
                from: text,
                to: with_picture,
            });
            place
        };
        Insertion {
            changes,
            end: TextPosition::new(place, 0),
        }
    }

    /// The change that takes the picture of paragraph `index` away and
    /// leaves its text, an ordinary paragraph from then on. `None` if the
    /// paragraph has no picture.
    pub fn picture_removal(&self, index: usize) -> Option<Change> {
        let style = self.paragraphs.get(index)?.style;
        style.picture.map(|_| Change::Restyle {
            paragraph: index,
            from: style,
            to: style.without_picture(),
        })
    }

    /// The change that gives the picture of paragraph `index` another
    /// size on paper. `None` if the paragraph has no picture, or if that
    /// is the size it has.
    pub fn picture_resizing(&self, index: usize, cols: u8, rows: u8) -> Option<Change> {
        let picture = self.paragraphs.get(index)?.style.picture?;
        let resized = Picture {
            cols,
            rows,
            ..picture
        };
        self.picture_replacement(index, resized)
    }

    /// The change that puts another picture where paragraph `index` has
    /// one: a formula written again, for example. `None` if the paragraph
    /// has no picture, or if it is that very one at that size.
    pub fn picture_replacement(&self, index: usize, picture: Picture) -> Option<Change> {
        let style = self.paragraphs.get(index)?.style;
        (style.picture.is_some() && style.picture != Some(picture)).then_some(Change::Restyle {
            paragraph: index,
            from: style,
            to: ParagraphStyle {
                picture: Some(picture),
                ..style
            },
        })
    }

    /// The text from `start` up to, not including, `end`, with a line break
    /// for every paragraph break in between. Empty unless `start < end`.
    pub fn text_between(&self, start: TextPosition, end: TextPosition) -> String {
        self.fragment_between(start, end).text()
    }

    /// A copy of the text from `start` up to, not including, `end`, with its
    /// formats. Empty unless `start < end`.
    ///
    /// The pictures of the paragraphs that start inside the range are in
    /// the copy. That of the first paragraph is not: it comes before the
    /// first character, and so before any `start`.
    pub fn fragment_between(&self, start: TextPosition, end: TextPosition) -> Fragment {
        let (start, end) = (self.clamp(start), self.clamp(end));
        let mut fragment = Fragment {
            paragraphs: Vec::new(),
            keeps_styles: true,
        };
        if start >= end {
            return fragment;
        }
        for index in start.paragraph..=end.paragraph {
            let paragraph = &self.paragraphs[index];
            let (from, to) = self.part_in_range(index, start, end);
            let style = if index == start.paragraph {
                paragraph.style.without_picture()
            } else {
                paragraph.style
            };
            fragment.paragraphs.push(Paragraph {
                chars: paragraph.chars[from..to].to_vec(),
                formats: paragraph.formats[from..to].to_vec(),
                style,
            });
        }
        fragment
    }

    /// Which characters of paragraph `index` lie between `start` and `end`,
    /// as a range of offsets. The paragraph must be one the range touches.
    fn part_in_range(
        &self,
        index: usize,
        start: TextPosition,
        end: TextPosition,
    ) -> (usize, usize) {
        let from = if index == start.paragraph {
            start.offset
        } else {
            0
        };
        let to = if index == end.paragraph {
            end.offset
        } else {
            self.paragraphs[index].len()
        };
        (from, to)
    }

    /// How the character right after `position` looks. `None` at the end of
    /// a paragraph, where there is no character.
    pub fn format_at(&self, position: TextPosition) -> Option<Format> {
        self.paragraphs
            .get(position.paragraph)?
            .formats
            .get(position.offset)
            .copied()
    }

    /// Whether every character from `start` up to `end` has an attribute.
    /// `false` when there are no characters in between.
    pub fn has_attribute(
        &self,
        start: TextPosition,
        end: TextPosition,
        attribute: Attribute,
    ) -> bool {
        let (start, end) = (self.clamp(start), self.clamp(end));
        if start >= end {
            return false;
        }
        let mut formats = (start.paragraph..=end.paragraph).flat_map(|index| {
            let (from, to) = self.part_in_range(index, start, end);
            &self.paragraphs[index].formats[from..to]
        });
        let mut any = false;
        let all = formats.all(|format| {
            any = true;
            format.has(attribute)
        });
        any && all
    }

    // ----- Editing -----
    //
    // Editing happens in two steps. First a function looks at the document
    // and says which `Change` a key would make, without touching anything.
    // Then `apply` makes that change. Keeping the change as a value is what
    // lets the history remember it and undo it later.

    /// The change that typing `character` at `at` makes, or `None` if the
    /// character cannot be stored. `format` is how it will look.
    pub fn typing(&self, at: TextPosition, character: char, format: Format) -> Option<Change> {
        let at = self.clamp(at);
        fits_one_cell(character).then_some(Change::Insert {
            at,
            character,
            format,
        })
    }

    /// The change that Enter makes at `at`: splitting the paragraph there.
    /// The new paragraph has the style of the one it comes from: the same
    /// alignment, and if that one is an item of a list, it is the next item.
    /// A picture is not carried over: it stays above, with the first part.
    pub fn paragraph_break(&self, at: TextPosition) -> Change {
        let at = self.clamp(at);
        Change::Split {
            at,
            second: self.paragraphs[at.paragraph].style.without_picture(),
        }
    }

    /// The changes that open an empty paragraph above paragraph `index`,
    /// like it in everything but its picture, which stays below with its
    /// text: what `O` does.
    pub fn opening_above(&self, index: usize) -> Vec<Change> {
        let index = index.min(self.paragraphs.len() - 1);
        let style = self.paragraphs[index].style;
        // Cut at its very start, the paragraph leaves an empty one in its
        // place, and that one keeps what the paragraph had.
        let mut changes = vec![Change::Split {
            at: TextPosition::new(index, 0),
            second: style,
        }];
        if style.picture.is_some() {
            changes.push(Change::Restyle {
                paragraph: index,
                from: style,
                to: style.without_picture(),
            });
        }
        changes
    }

    /// The change that glues paragraph `index` to the one after it, which
    /// must exist.
    fn joining(&self, index: usize) -> Change {
        Change::Join {
            at: TextPosition::new(index, self.paragraphs[index].len()),
            second: self.paragraphs[index + 1].style,
        }
    }

    /// The changes that Backspace makes at `at`: removing the character
    /// before it, or joining the paragraph to the previous one. None at the
    /// start of the document.
    ///
    /// At the start of a paragraph with a picture, what is before `at` is
    /// the picture: that is what goes, and the paragraphs stay two.
    pub fn backspace(&self, at: TextPosition) -> Vec<Change> {
        let at = self.clamp(at);
        if at.offset == 0
            && let Some(change) = self.picture_removal(at.paragraph)
        {
            return vec![change];
        }
        self.removal(self.position_before(at), at)
    }

    /// The changes that Delete makes at `at`: removing the character after
    /// it, or joining the next paragraph to this one. None at the end of
    /// the document.
    ///
    /// At the end of a paragraph, when the next one has a picture, that is
    /// what comes after `at` and what goes; the paragraphs stay two. The
    /// exception is an empty paragraph with no picture of its own: that
    /// one goes, and the picture below moves up with its text.
    pub fn delete(&self, at: TextPosition) -> Vec<Change> {
        let at = self.clamp(at);
        let paragraph = &self.paragraphs[at.paragraph];
        let stays = !paragraph.is_empty() || paragraph.style.picture.is_some();
        if at.offset == paragraph.len()
            && stays
            && let Some(change) = self.picture_removal(at.paragraph + 1)
        {
            return vec![change];
        }
        self.removal(at, self.position_after(at))
    }

    /// The change that takes away the character right after `at`, which
    /// must exist.
    fn removal_of(&self, at: TextPosition) -> Change {
        let paragraph = &self.paragraphs[at.paragraph];
        Change::Remove {
            at,
            character: paragraph.chars[at.offset],
            format: paragraph.formats[at.offset],
        }
    }

    /// The changes that remove everything from `start` up to, not
    /// including, `end`, in the order to make them. Empty unless
    /// `start < end`.
    ///
    /// The text is taken away from its end towards its start. That way no
    /// removal moves the characters still waiting to be removed, and every
    /// change can be written with the positions the document has right now.
    ///
    /// When paragraphs are joined, the one left takes the style of the first
    /// of them. The exception is a range that starts at the very beginning
    /// of a paragraph: nothing of that paragraph is left, so what remains
    /// keeps the style of the last one. Deleting an empty line, or a whole
    /// title, does not change how the text below it is aligned or whether
    /// it is an item of a list. LibreOffice follows the same rule.
    ///
    /// A table keeps its shape: its cells lose the text that is in the
    /// range and stay, and nothing is ever joined to a cell that stays.
    /// Rows go away only with a range that leaves the table: one that
    /// takes them whole, one after another, up to a paragraph outside it.
    /// Selecting everything from the text above a table to the text below
    /// it and removing it takes the table; selecting inside the table
    /// only empties cells.
    ///
    /// A picture comes before the first character of its paragraph. The
    /// range has it, and it goes, when the range runs over that place:
    /// from a paragraph before to anywhere past the first character. The
    /// picture of the paragraph the range starts in always stays, and so
    /// does that of a paragraph the range stops right at the start of,
    /// when nothing is left of the text before it.
    pub fn removal(&self, start: TextPosition, end: TextPosition) -> Vec<Change> {
        let left = if self.clamp(start).offset == 0 {
            Left::Last
        } else {
            Left::First
        };
        self.removal_keeping(start, end, left, Rows::GoWhenLeft)
    }

    /// `removal`, with the choice of which style is left made by the
    /// caller.
    fn removal_keeping(
        &self,
        start: TextPosition,
        end: TextPosition,
        left: Left,
        rows: Rows,
    ) -> Vec<Change> {
        let (start, end) = (self.clamp(start), self.clamp(end));
        if start >= end {
            return Vec::new();
        }
        let touches_a_table = self.paragraphs[start.paragraph..=end.paragraph]
            .iter()
            .any(|paragraph| paragraph.style.cell.is_some());
        if touches_a_table {
            self.removal_around_cells(start, end, left, rows)
        } else {
            self.merging_removal(start, end, left)
        }
    }

    /// The style of the last paragraph of a range as the range leaves it.
    /// Its picture comes before its text: it is past the range, and
    /// stays, only when the range ends at the very start of the paragraph.
    fn last_left(&self, end: TextPosition) -> ParagraphStyle {
        let last = self.paragraphs[end.paragraph].style;
        if end.offset == 0 {
            last
        } else {
            last.without_picture()
        }
    }

    /// The style of what is left when the first and the last paragraph of
    /// a range end up as one.
    fn style_left(&self, start: TextPosition, end: TextPosition, left: Left) -> ParagraphStyle {
        let first = self.paragraphs[start.paragraph].style;
        if end.paragraph == start.paragraph {
            return first;
        }
        match left {
            Left::First => first,
            Left::Last if first.picture.is_some() => first,
            Left::Last | Left::Below => self.last_left(end),
        }
    }

    /// The removal of a range in which every paragraph break goes, so that
    /// one paragraph is left. `start < end`, both inside the document.
    fn merging_removal(&self, start: TextPosition, end: TextPosition, left: Left) -> Vec<Change> {
        let mut changes = Vec::new();
        for index in (start.paragraph..=end.paragraph).rev() {
            // A paragraph break inside the range: glue the two paragraphs.
            // By now everything selected after the break is already gone.
            if index < end.paragraph {
                changes.push(self.joining(index));
            }
            let (from, to) = self.part_in_range(index, start, end);
            for offset in (from..to).rev() {
                changes.push(self.removal_of(TextPosition::new(index, offset)));
            }
        }
        // Every join above kept the style of its first paragraph, so by now
        // the one that is left has the style of the first of all.
        let first = self.paragraphs[start.paragraph].style;
        let wanted = self.style_left(start, end, left);
        if wanted != first {
            changes.push(Change::Restyle {
                paragraph: start.paragraph,
                from: first,
                to: wanted,
            });
        }
        changes
    }

    /// The removal of a range that touches a table. `start < end`, both
    /// inside the document.
    ///
    /// The cells of rows that stay are walls: the break next to one is
    /// kept, so the cell is still one paragraph when the text is gone.
    /// Between two walls, the paragraphs of the range that are not walls
    /// (ordinary ones, and the cells of rows that go) become one, as they
    /// would with no table near; and if nothing of them is to be left, that
    /// one is taken in by a wall next to it.
    fn removal_around_cells(
        &self,
        start: TextPosition,
        end: TextPosition,
        left: Left,
        rows: Rows,
    ) -> Vec<Change> {
        let (first, last) = (start.paragraph, end.paragraph);
        let style = |index: usize| self.paragraphs[index].style;
        // Whether all of a row is in the range.
        let has_all = |row: &Range<usize>| {
            start <= TextPosition::new(row.start, 0) && end >= self.end_of(row.end - 1)
        };
        // Whether, going from a row through the rows next to it that are
        // whole in the range, a paragraph of the range is reached that is
        // not a cell: the range leaves the table on that side.
        let leaves_table = |row: &Range<usize>| {
            let mut above = row.start;
            while let Some(other) = above.checked_sub(1).and_then(|index| self.row_of(index))
                && other.start >= first
                && has_all(&other)
            {
                above = other.start;
            }
            let mut below = row.end;
            while let Some(other) = self.row_of(below)
                && other.end <= last + 1
                && has_all(&other)
            {
                below = other.end;
            }
            let is_outside = |index: usize| style(index).cell.is_none();
            (above > first && is_outside(above - 1)) || (below <= last && is_outside(below))
        };
        // A cell is a wall unless its row goes. For that all of the row
        // must be in the range, together with a break next to it: without
        // that break, taking the row away would leave one empty cell.
        let is_wall = |index: usize| {
            self.row_of(index).is_some_and(|row| {
                let goes = has_all(&row)
                    && match rows {
                        Rows::Go => first < row.start || last >= row.end,
                        Rows::GoWhenLeft => leaves_table(&row),
                    };
                !goes
            })
        };
        // The stretches between walls, as (first, last) paragraph numbers.
        let mut stretches: Vec<(usize, usize)> = Vec::new();
        for index in first..=last {
            match stretches.last_mut() {
                Some(stretch) if !is_wall(index) && !is_wall(stretch.1) => stretch.1 = index,
                _ => stretches.push((index, index)),
            }
        }
        // Whether the break after each paragraph of the range goes.
        let mut goes = vec![false; last - first];
        for &(from, to) in &stretches {
            if is_wall(from) {
                continue;
            }
            for index in from..to {
                goes[index - first] = true;
            }
            let (has_start, has_end) = (from == first, to == last);
            // Nothing is left of a stretch that neither end of the range
            // is in, of one that the range covers from the very start, or
            // of one that ends in the last cell of a row that goes.
            // (Covered from its start, a paragraph still has its picture
            // left, unless it is being taken away whole.)
            let keeps_picture = left != Left::Below && style(first).picture.is_some();
            if has_start && !has_end && start.offset == 0 && !keeps_picture {
                // The wall after it takes it in.
                goes[to - first] = true;
            } else if !has_start && (!has_end || style(last).cell.is_some()) {
                // The wall before it takes it in.
                goes[from - 1 - first] = true;
            }
        }

        let mut changes = Vec::new();
        for index in (first..=last).rev() {
            if index < last && goes[index - first] {
                changes.push(self.joining(index));
            }
            let (from, to) = self.part_in_range(index, start, end);
            for offset in (from..to).rev() {
                changes.push(self.removal_of(TextPosition::new(index, offset)));
            }
        }

        // Each paragraph that is left has, so far, the style of the first
        // of those it was made from. Give it the one it should have.
        let mut number = first;
        let mut from = first;
        for index in first..=last {
            if index < last && goes[index - first] {
                continue;
            }
            // `from..=index` became paragraph number `number`.
            let wall = (from..=index).find(|&part| is_wall(part));
            let wanted = match wall {
                Some(wall) => style(wall),
                None if from == first && index == last => {
                    self.style_left(start, end, left).outside_tables()
                }
                None if from == first => style(first).outside_tables(),
                None => self.last_left(end).outside_tables(),
            };
            if wanted != style(from) {
                changes.push(Change::Restyle {
                    paragraph: number,
                    from: style(from),
                    to: wanted,
                });
            }
            number += 1;
            from = index + 1;
        }
        changes
    }

    /// The changes that put a fragment in at `at`: what pasting does.
    ///
    /// The text around `at` keeps its style (its alignment, its place in a
    /// list). A paragraph of the fragment keeps its own only when it arrives
    /// whole: it was copied together
    /// with its paragraph break, and it does not get glued to text that was
    /// already there.
    ///
    /// Rows of a table arrive as rows only when they are whole. And inside
    /// a cell everything goes into that cell, which is one paragraph: the
    /// paragraph breaks of the fragment become spaces.
    ///
    /// A picture of the fragment arrives with its paragraph, even with the
    /// last one: a picture is always at the start of a paragraph, so the
    /// text after `at` then goes on as its caption. The picture of the
    /// paragraph at `at` stays above, with the text before `at`.
    pub fn insertion(&self, at: TextPosition, fragment: &Fragment) -> Insertion {
        let mut end = self.clamp(at);
        let here = self.paragraphs[end.paragraph].style;
        // What a break leaves below it: the text after `at`, cut away
        // from the picture of its paragraph.
        let below = here.without_picture();
        let last = fragment.paragraphs.len().saturating_sub(1);
        let mut changes = Vec::new();
        if here.cell.is_some() {
            for (index, paragraph) in fragment.paragraphs.iter().enumerate() {
                let space = (index > 0).then_some((' ', Format::default()));
                let characters = paragraph.chars.iter().copied();
                let characters = characters.zip(paragraph.formats.iter().copied());
                for (character, format) in space.into_iter().chain(characters) {
                    changes.push(Change::Insert {
                        at: end,
                        character,
                        format,
                    });
                    end.offset += 1;
                }
            }
            return Insertion { changes, end };
        }

        // The styles of the pieces that arrive as whole paragraphs: all
        // but the last, whose paragraph break was not copied, and the
        // first only at the start of a paragraph, and of one without a
        // picture: after a picture it is the start of its caption, and
        // the first piece is glued to it as to any text. Half a row is
        // not a row. A last piece with a picture counts as whole.
        let first_is_glued = end.offset > 0 || here.picture.is_some();
        let first_whole = usize::from(first_is_glued).min(last);
        let last_has_picture = last > 0 && fragment.paragraphs[last].style.picture.is_some();
        let after_whole = last + usize::from(last_has_picture);
        let mut styles: Vec<ParagraphStyle> = fragment.paragraphs[first_whole..after_whole]
            .iter()
            .map(|paragraph| paragraph.style)
            .collect();
        strip_stray_cells(&mut styles);
        // The style a piece of the fragment brings with it, if any, to
        // a paragraph that has the style `now`.
        let brought = |index: usize, now: ParagraphStyle| {
            let style = *styles.get(index.checked_sub(first_whole)?)?;
            (fragment.keeps_styles && style != now).then_some(style)
        };

        for (index, paragraph) in fragment.paragraphs.iter().enumerate() {
            if index == 0 {
                // The first piece continues the text before `at`. Only at
                // the start of a paragraph, where there is none, is it a
                // paragraph of its own; and not even there if a picture
                // comes before `at`, which stays with what it has.
                if end.offset == 0
                    && here.picture.is_none()
                    && let Some(style) = brought(0, here)
                {
                    changes.push(Change::Restyle {
                        paragraph: end.paragraph,
                        from: here,
                        to: style,
                    });
                }
            } else {
                // Between two pieces of the fragment there is a break. What
                // was after `at` moves down with the style it had.
                changes.push(Change::Split {
                    at: end,
                    second: below,
                });
                end = TextPosition::new(end.paragraph + 1, 0);
                if let Some(style) = brought(index, below) {
                    changes.push(Change::Restyle {
                        paragraph: end.paragraph,
                        from: below,
                        to: style,
                    });
                }
            }
            for (&character, &format) in paragraph.chars.iter().zip(&paragraph.formats) {
                changes.push(Change::Insert {
                    at: end,
                    character,
                    format,
                });
                end.offset += 1;
            }
        }
        Insertion { changes, end }
    }

    // ----- Whole paragraphs -----
    //
    // What vim calls working by lines: `yy`, `dd`, `V`, and `p` after
    // them. A line of vim is a paragraph here, however many rows it takes
    // on the sheet.

    /// The paragraphs `first..=last`, in order and inside the document.
    fn paragraph_span(&self, first: usize, last: usize) -> (usize, usize) {
        let limit = self.paragraphs.len() - 1;
        let (first, last) = (first.min(last), first.max(last));
        (first.min(limit), last.min(limit))
    }

    /// The position after the last character of a paragraph.
    fn end_of(&self, paragraph: usize) -> TextPosition {
        TextPosition::new(paragraph, self.paragraphs[paragraph].len())
    }

    /// A copy of the whole paragraphs `first..=last`, with their formats
    /// and styles: what `yy` copies.
    pub fn paragraphs_fragment(&self, first: usize, last: usize) -> Fragment {
        let (first, last) = self.paragraph_span(first, last);
        Fragment {
            paragraphs: self.paragraphs[first..=last].to_vec(),
            keeps_styles: true,
        }
    }

    /// The changes that take the whole paragraphs `first..=last` away,
    /// breaks, pictures and all: what `dd` does. The paragraphs around are
    /// left just as they were. If these were all the document had, one
    /// empty, ordinary paragraph is left, because a document always has
    /// one.
    pub fn paragraphs_removal(&self, first: usize, last: usize) -> Vec<Change> {
        let (first, last) = self.paragraph_span(first, last);
        let start = TextPosition::new(first, 0);
        if last + 1 < self.paragraphs.len() {
            // With the break after them: the next paragraph moves up.
            let next = TextPosition::new(last + 1, 0);
            self.removal_keeping(start, next, Left::Below, Rows::Go)
        } else if first > 0 {
            // The last of the document: with the break before them.
            let before = self.end_of(first - 1);
            self.removal_keeping(before, self.end_of(last), Left::First, Rows::Go)
        } else {
            // Everything goes, tables and all.
            let end = self.end_of(last);
            let mut changes = if start < end {
                self.merging_removal(start, end, Left::First)
            } else {
                Vec::new()
            };
            let style = self.paragraphs[0].style;
            if style != ParagraphStyle::default() {
                changes.push(Change::Restyle {
                    paragraph: 0,
                    from: style,
                    to: ParagraphStyle::default(),
                });
            }
            changes
        }
    }

    /// The changes that empty the paragraphs `first..=last`, leaving in
    /// their place one empty paragraph with the style of the first: what
    /// `c` does to paragraphs selected whole, ready to be written again.
    /// The picture of the first stays, for a new caption; the others go.
    pub fn paragraphs_emptying(&self, first: usize, last: usize) -> Vec<Change> {
        let (first, last) = self.paragraph_span(first, last);
        let start = TextPosition::new(first, 0);
        self.removal_keeping(start, self.end_of(last), Left::First, Rows::GoWhenLeft)
    }

    /// The changes that put the paragraphs of a fragment in as paragraphs
    /// of their own, before paragraph `index`, or after the last one when
    /// `index` is the number of paragraphs. What `p` and `P` do with text
    /// that was copied by whole paragraphs: each arrives with its style,
    /// and nothing that was there is touched.
    ///
    /// Between two cells of a table row nothing can be put: there, the
    /// paragraphs go below the row. Rows arrive as rows when they are
    /// whole; put between the rows of a table they are more rows of it,
    /// and ordinary paragraphs put there cut the table in two.
    ///
    /// `end` is the end of the last paragraph put in.
    pub fn paragraphs_insertion(&self, index: usize, fragment: &Fragment) -> Insertion {
        let count = self.paragraphs.len();
        let index = match self.row_of(index.min(count)) {
            Some(row) if row.start < index => row.end,
            _ => index.min(count),
        };
        // The paragraph the new ones are put next to: the one that moves
        // down to make room, or the last one of the document.
        let neighbor = index.min(count - 1);
        let here = self.paragraphs[neighbor].style;
        let mut styles: Vec<ParagraphStyle> = fragment
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.style)
            .collect();
        strip_stray_cells(&mut styles);

        let mut changes = Vec::new();
        let mut end = if index < count {
            TextPosition::new(index, 0)
        } else {
            self.end_of(neighbor)
        };
        for (number, paragraph) in fragment.paragraphs.iter().enumerate() {
            let target = index + number;
            // Text from outside is like its neighbor, but never a cell,
            // and without its picture.
            let style = if fragment.keeps_styles {
                styles[number]
            } else {
                here.outside_tables().without_picture()
            };
            if index < count {
                // A break at the very start of the paragraph that was at
                // `index` leaves an empty one in front of it. Both halves
                // have its style; the empty one then takes the new one's.
                changes.push(Change::Split {
                    at: TextPosition::new(target, 0),
                    second: here,
                });
                if style != here {
                    changes.push(Change::Restyle {
                        paragraph: target,
                        from: here,
                        to: style,
                    });
                }
            } else {
                // After the end of the document: a break at the end of
                // what is now its last paragraph.
                changes.push(Change::Split {
                    at: end,
                    second: style,
                });
            }
            end = TextPosition::new(target, 0);
            for (&character, &format) in paragraph.chars.iter().zip(&paragraph.formats) {
                changes.push(Change::Insert {
                    at: end,
                    character,
                    format,
                });
                end.offset += 1;
            }
        }
        Insertion { changes, end }
    }

    /// The changes that switch an attribute on or off for every character
    /// from `start` up to, not including, `end`. Characters that already
    /// look that way need no change.
    pub fn formatting(
        &self,
        start: TextPosition,
        end: TextPosition,
        attribute: Attribute,
        on: bool,
    ) -> Vec<Change> {
        let (start, end) = (self.clamp(start), self.clamp(end));
        let mut changes = Vec::new();
        if start >= end {
            return changes;
        }
        for index in start.paragraph..=end.paragraph {
            let (from, to) = self.part_in_range(index, start, end);
            for offset in from..to {
                let format = self.paragraphs[index].formats[offset];
                if format.has(attribute) != on {
                    changes.push(Change::Reformat {
                        at: TextPosition::new(index, offset),
                        from: format,
                        to: format.with(attribute, on),
                    });
                }
            }
        }
        changes
    }

    /// Whether every paragraph from number `first` to number `last` has an
    /// alignment.
    pub fn all_aligned(&self, first: usize, last: usize, alignment: Alignment) -> bool {
        let last = last.min(self.paragraphs.len() - 1);
        (first..=last).all(|index| self.paragraphs[index].style.alignment == alignment)
    }

    /// The changes that give an alignment to every paragraph from number
    /// `first` to number `last`. Paragraphs that already have it need none.
    pub fn aligning(&self, first: usize, last: usize, alignment: Alignment) -> Vec<Change> {
        self.restyling(first, last, |style| ParagraphStyle { alignment, ..style })
    }

    /// Whether every paragraph from number `first` to number `last` is an
    /// item of a list of the given kind (or of no list, for `None`).
    ///
    /// The cells of tables and the paragraphs with a picture are passed
    /// over, since they cannot be items of a list; but they alone are not
    /// a list of any kind.
    pub fn all_listed(&self, first: usize, last: usize, list: Option<List>) -> bool {
        let last = last.min(self.paragraphs.len() - 1);
        let mut styles = (first..=last)
            .map(|index| self.paragraphs[index].style)
            .filter(|style| style.cell.is_none() && style.picture.is_none())
            .peekable();
        (list.is_none() || styles.peek().is_some()) && styles.all(|style| style.list == list)
    }

    /// The changes that make every paragraph from number `first` to number
    /// `last` an item of a list of the given kind, or of no list. The cells
    /// of tables and the paragraphs with a picture are left as they are.
    pub fn listing(&self, first: usize, last: usize, list: Option<List>) -> Vec<Change> {
        self.restyling(first, last, |style| {
            if style.cell.is_some() || style.picture.is_some() {
                style
            } else {
                ParagraphStyle { list, ..style }
            }
        })
    }

    /// The changes that give every paragraph from number `first` to number
    /// `last` the style that `change` makes of its own. Paragraphs whose
    /// style stays the same need none.
    fn restyling(
        &self,
        first: usize,
        last: usize,
        change: impl Fn(ParagraphStyle) -> ParagraphStyle,
    ) -> Vec<Change> {
        let last = last.min(self.paragraphs.len() - 1);
        (first..=last)
            .map(|index| (index, self.paragraphs[index].style))
            .filter(|&(_, style)| change(style) != style)
            .map(|(index, style)| Change::Restyle {
                paragraph: index,
                from: style,
                to: change(style),
            })
            .collect()
    }

    /// Makes a change and returns where the cursor belongs afterwards.
    ///
    /// A change that does not fit the document (a position that no longer
    /// exists) is ignored rather than causing a crash.
    pub fn apply(&mut self, change: Change) -> TextPosition {
        match change {
            Change::Insert {
                at,
                character,
                format,
            } => {
                let at = self.clamp(at);
                let paragraph = &mut self.paragraphs[at.paragraph];
                paragraph.chars.insert(at.offset, character);
                paragraph.formats.insert(at.offset, format);
                TextPosition::new(at.paragraph, at.offset + 1)
            }
            Change::Remove { at, .. } => {
                let at = self.clamp(at);
                let paragraph = &mut self.paragraphs[at.paragraph];
                if at.offset < paragraph.chars.len() {
                    paragraph.chars.remove(at.offset);
                    paragraph.formats.remove(at.offset);
                }
                at
            }
            Change::Reformat { at, to, .. } => {
                let at = self.clamp(at);
                if let Some(format) = self.paragraphs[at.paragraph].formats.get_mut(at.offset) {
                    *format = to;
                }
                // The cursor is not moved by formatting; the caller keeps it.
                at
            }
            Change::Restyle { paragraph, to, .. } => {
                if let Some(paragraph) = self.paragraphs.get_mut(paragraph) {
                    paragraph.style = to;
                }
                // Restyling does not move the cursor; the caller keeps it.
                self.clamp(TextPosition::new(paragraph, 0))
            }
            Change::Split { at, second } => {
                let at = self.clamp(at);
                let paragraph = &mut self.paragraphs[at.paragraph];
                let tail = Paragraph {
                    chars: paragraph.chars.split_off(at.offset),
                    formats: paragraph.formats.split_off(at.offset),
                    style: second,
                };
                self.paragraphs.insert(at.paragraph + 1, tail);
                TextPosition::new(at.paragraph + 1, 0)
            }
            Change::Join { at, .. } => {
                let at = self.clamp(at);
                if at.paragraph + 1 < self.paragraphs.len() {
                    self.join_with_next(at.paragraph);
                }
                at
            }
        }
    }

    /// Inserts a plain character at `at` and returns the position just after
    /// it. A character that cannot be stored is ignored.
    pub fn insert_char(&mut self, at: TextPosition, character: char) -> TextPosition {
        match self.typing(at, character, Format::default()) {
            Some(change) => self.apply(change),
            None => self.clamp(at),
        }
    }

    /// Splits a paragraph in two at `at` (what Enter does) and returns the
    /// start of the new paragraph.
    pub fn split_paragraph(&mut self, at: TextPosition) -> TextPosition {
        let change = self.paragraph_break(at);
        self.apply(change)
    }

    /// Deletes the character before `at` (what Backspace does) and returns
    /// the new position. At the start of a paragraph it joins the paragraph
    /// to the previous one.
    pub fn delete_before(&mut self, at: TextPosition) -> TextPosition {
        match self.backspace(at).first().copied() {
            Some(change) => self.apply(change),
            None => self.clamp(at),
        }
    }

    /// Deletes the character after `at` (what Delete does). At the end of a
    /// paragraph it joins the next paragraph to this one. The position does
    /// not move.
    pub fn delete_at(&mut self, at: TextPosition) -> TextPosition {
        match self.delete(at).first().copied() {
            Some(change) => self.apply(change),
            None => self.clamp(at),
        }
    }

    /// Appends paragraph `index + 1` to paragraph `index`.
    fn join_with_next(&mut self, index: usize) {
        let next = self.paragraphs.remove(index + 1);
        self.paragraphs[index].chars.extend(next.chars);
        self.paragraphs[index].formats.extend(next.formats);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Document {
        Document::from_text(PageSetup::letter(), text)
    }

    const BOLD: Format = Format {
        bold: true,
        italic: false,
        underline: false,
    };

    /// A plain fragment made from text.
    fn plain(text: &str) -> Fragment {
        Fragment::from_text(text, Format::default()).0
    }

    #[test]
    fn a_new_document_has_one_empty_paragraph() {
        let doc = Document::new(PageSetup::letter());
        assert_eq!(doc.paragraphs().len(), 1);
        assert_eq!(doc.text(), "");
        assert_eq!(doc.end(), TextPosition::new(0, 0));
    }

    #[test]
    fn text_round_trips_through_paragraphs() {
        let doc = document("uno\n\ntres");
        assert_eq!(doc.paragraphs().len(), 3);
        assert!(doc.paragraphs()[1].is_empty());
        assert_eq!(doc.text(), "uno\n\ntres");
        assert_eq!(doc.end(), TextPosition::new(2, 4));
    }

    #[test]
    fn typing_inserts_at_the_position_and_moves_past_it() {
        let mut doc = document("hla");
        let after = doc.insert_char(TextPosition::new(0, 1), 'o');
        assert_eq!(doc.text(), "hola");
        assert_eq!(after, TextPosition::new(0, 2));
    }

    #[test]
    fn spanish_letters_take_one_cell() {
        let mut doc = document("");
        let mut at = TextPosition::default();
        for character in "¿Qué pingüino añadió ñu?".chars() {
            at = doc.insert_char(at, character);
        }
        assert_eq!(doc.text(), "¿Qué pingüino añadió ñu?");
        assert_eq!(at.offset, 24);
    }

    #[test]
    fn characters_that_are_not_one_cell_wide_are_ignored() {
        let mut doc = document("ab");
        let at = TextPosition::new(0, 1);
        // A tab, a wide character, an emoji and a combining accent.
        for character in ['\t', '漢', '🙂', '\u{301}'] {
            assert_eq!(doc.insert_char(at, character), at);
        }
        assert_eq!(doc.text(), "ab");
        assert_eq!(Paragraph::from_text("a\t漢b").text(), "ab");
    }

    #[test]
    fn enter_splits_the_paragraph() {
        let mut doc = document("holamundo");
        let after = doc.split_paragraph(TextPosition::new(0, 4));
        assert_eq!(doc.text(), "hola\nmundo");
        assert_eq!(after, TextPosition::new(1, 0));
    }

    #[test]
    fn backspace_deletes_the_previous_character() {
        let mut doc = document("hoola");
        let after = doc.delete_before(TextPosition::new(0, 3));
        assert_eq!(doc.text(), "hola");
        assert_eq!(after, TextPosition::new(0, 2));
    }

    #[test]
    fn backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one() {
        let mut doc = document("hola\nmundo");
        let after = doc.delete_before(TextPosition::new(1, 0));
        assert_eq!(doc.text(), "holamundo");
        assert_eq!(after, TextPosition::new(0, 4));
    }

    #[test]
    fn backspace_at_the_start_of_the_document_does_nothing() {
        let mut doc = document("hola");
        assert_eq!(
            doc.delete_before(TextPosition::new(0, 0)),
            TextPosition::new(0, 0)
        );
        assert_eq!(doc.text(), "hola");
    }

    #[test]
    fn delete_removes_the_next_character_or_joins_the_next_paragraph() {
        let mut doc = document("hola\nmundo");
        doc.delete_at(TextPosition::new(0, 0));
        assert_eq!(doc.text(), "ola\nmundo");
        doc.delete_at(TextPosition::new(0, 3));
        assert_eq!(doc.text(), "olamundo");
        doc.delete_at(doc.end());
        assert_eq!(doc.text(), "olamundo");
    }

    #[test]
    fn moving_left_and_right_crosses_paragraphs() {
        let doc = document("ab\ncd");
        assert_eq!(
            doc.position_after(TextPosition::new(0, 2)),
            TextPosition::new(1, 0)
        );
        assert_eq!(
            doc.position_before(TextPosition::new(1, 0)),
            TextPosition::new(0, 2)
        );
        assert_eq!(
            doc.position_before(TextPosition::new(0, 0)),
            TextPosition::new(0, 0)
        );
        assert_eq!(doc.position_after(doc.end()), doc.end());
    }

    #[test]
    fn every_change_is_undone_by_its_inverse() {
        let original = document("hola mundo\n\nadiós");
        let positions = [(0, 0), (0, 4), (0, 10), (1, 0), (2, 0), (2, 5)];

        for (paragraph, offset) in positions {
            let at = TextPosition::new(paragraph, offset);
            let changes = [
                original.typing(at, 'x', Format::default()),
                Some(original.paragraph_break(at)),
                original.backspace(at).first().copied(),
                original.delete(at).first().copied(),
            ];
            for change in changes.into_iter().flatten() {
                let mut doc = original.clone();
                doc.apply(change);
                assert_ne!(doc, original, "{change:?} changed nothing");
                doc.apply(change.inverse());
                assert_eq!(doc, original, "{change:?} was not undone");
            }
        }
    }

    #[test]
    fn keys_that_do_nothing_make_no_change() {
        let doc = document("ab");
        assert!(doc.backspace(TextPosition::new(0, 0)).is_empty());
        assert!(doc.delete(doc.end()).is_empty());
        assert_eq!(
            doc.typing(TextPosition::new(0, 1), '\t', Format::default()),
            None
        );
    }

    #[test]
    fn a_change_that_no_longer_fits_is_ignored() {
        let mut doc = document("ab");
        let far = TextPosition::new(7, 7);
        doc.apply(Change::Remove {
            at: far,
            character: 'z',
            format: Format::default(),
        });
        doc.apply(Change::Reformat {
            at: far,
            from: Format::default(),
            to: BOLD,
        });
        doc.apply(Change::Join {
            at: far,
            second: ParagraphStyle::default(),
        });
        doc.apply(Change::Restyle {
            paragraph: 9,
            from: ParagraphStyle::default(),
            to: ParagraphStyle {
                alignment: Alignment::Center,
                list: Some(List::Bullets),
                ..ParagraphStyle::default()
            },
        });
        assert_eq!(doc.text(), "ab");
    }

    #[test]
    fn w_moves_to_the_start_of_the_next_word() {
        let doc = document("uno  dos tres\n\ncuatro");
        let w = |paragraph, offset| {
            let next = doc.next_word_start(TextPosition::new(paragraph, offset));
            (next.paragraph, next.offset)
        };
        assert_eq!(w(0, 0), (0, 5));
        assert_eq!(w(0, 1), (0, 5));
        assert_eq!(w(0, 3), (0, 5));
        assert_eq!(w(0, 5), (0, 9));
        // From the last word of a paragraph: the start of the next paragraph,
        // even an empty one.
        assert_eq!(w(0, 9), (1, 0));
        assert_eq!(w(1, 0), (2, 0));
        // From the last word of the document: its end.
        assert_eq!(w(2, 0), (2, 6));
        assert_eq!(w(2, 6), (2, 6));
    }

    #[test]
    fn b_moves_to_the_start_of_the_word_before() {
        let doc = document("uno  dos tres\n\ncuatro");
        let b = |paragraph, offset| {
            let previous = doc.previous_word_start(TextPosition::new(paragraph, offset));
            (previous.paragraph, previous.offset)
        };
        assert_eq!(b(0, 13), (0, 9));
        assert_eq!(b(0, 9), (0, 5));
        assert_eq!(b(0, 7), (0, 5));
        assert_eq!(b(0, 5), (0, 0));
        assert_eq!(b(0, 0), (0, 0));
        // From the start of a paragraph: the last word of the one before.
        assert_eq!(b(2, 0), (1, 0));
        assert_eq!(b(1, 0), (0, 9));
    }

    #[test]
    fn e_moves_to_the_last_character_of_a_word() {
        let doc = document("uno  dos tres\n\ncuatro");
        let e = |paragraph, offset| {
            let end = doc.word_end(TextPosition::new(paragraph, offset));
            (end.paragraph, end.offset)
        };
        assert_eq!(e(0, 0), (0, 2));
        assert_eq!(e(0, 2), (0, 7));
        assert_eq!(e(0, 3), (0, 7));
        assert_eq!(e(0, 7), (0, 12));
        // Across an empty paragraph to the next word.
        assert_eq!(e(0, 12), (2, 5));
        // After the last word of the document it stays put.
        assert_eq!(e(2, 5), (2, 5));
        assert_eq!(e(2, 6), (2, 6));
    }

    #[test]
    fn word_movements_work_on_empty_and_blank_text() {
        let empty = document("");
        let origin = TextPosition::default();
        assert_eq!(empty.next_word_start(origin), origin);
        assert_eq!(empty.previous_word_start(origin), origin);
        assert_eq!(empty.word_end(origin), origin);

        let blank = document("   ");
        assert_eq!(blank.next_word_start(origin), TextPosition::new(0, 3));
        assert_eq!(blank.previous_word_start(TextPosition::new(0, 3)), origin);
        assert_eq!(blank.word_end(origin), origin);
    }

    #[test]
    fn positions_outside_the_text_are_clamped() {
        let mut doc = document("ab\ncd");
        assert_eq!(doc.clamp(TextPosition::new(9, 9)), TextPosition::new(1, 2));
        assert_eq!(doc.clamp(TextPosition::new(0, 9)), TextPosition::new(0, 2));
        // Editing with a wild position edits the nearest valid one.
        doc.insert_char(TextPosition::new(9, 9), '!');
        assert_eq!(doc.text(), "ab\ncd!");
    }

    // ----- Ranges: what selecting, cutting and pasting need -----

    #[test]
    fn positions_compare_in_reading_order() {
        assert!(TextPosition::new(0, 9) < TextPosition::new(1, 0));
        assert!(TextPosition::new(2, 3) < TextPosition::new(2, 4));
        assert!(TextPosition::new(3, 0) > TextPosition::new(2, 50));
    }

    #[test]
    fn text_between_two_positions_keeps_paragraph_breaks() {
        let sample = document("uno dos\n\ntres");
        let text = |from: (usize, usize), to: (usize, usize)| {
            sample.text_between(
                TextPosition::new(from.0, from.1),
                TextPosition::new(to.0, to.1),
            )
        };
        assert_eq!(text((0, 4), (0, 7)), "dos");
        assert_eq!(text((0, 4), (1, 0)), "dos\n");
        assert_eq!(text((0, 4), (2, 2)), "dos\n\ntr");
        assert_eq!(text((0, 0), (2, 4)), "uno dos\n\ntres");
        // Nothing when the ends are equal or the wrong way round.
        assert_eq!(text((0, 4), (0, 4)), "");
        assert_eq!(text((2, 0), (0, 0)), "");
    }

    /// Makes the changes one after another, as the editor does.
    fn apply_all(document: &mut Document, changes: &[Change]) {
        for &change in changes {
            document.apply(change);
        }
    }

    #[test]
    fn removing_a_range_takes_exactly_that_text() {
        let cases = [
            ((0, 4), (0, 7), "uno \n\ntres cuatro"),
            ((0, 3), (2, 4), "uno cuatro"),
            ((0, 7), (1, 0), "uno dos\ntres cuatro"),
            ((0, 0), (2, 11), ""),
            ((1, 0), (2, 0), "uno dos\ntres cuatro"),
        ];
        for (from, to, expected) in cases {
            let mut edited = document("uno dos\n\ntres cuatro");
            let original = edited.clone();
            let start = TextPosition::new(from.0, from.1);
            let end = TextPosition::new(to.0, to.1);
            let changes = edited.removal(start, end);

            // One change for every character and every break taken away.
            let taken = original.text_between(start, end);
            assert_eq!(changes.len(), taken.chars().count());
            apply_all(&mut edited, &changes);
            assert_eq!(edited.text(), expected, "removing {from:?}..{to:?}");

            // Undone in reverse, it gives back the original exactly.
            let undo: Vec<Change> = changes
                .iter()
                .rev()
                .map(|change| change.inverse())
                .collect();
            apply_all(&mut edited, &undo);
            assert_eq!(edited, original);
        }
    }

    #[test]
    fn removing_an_empty_or_backwards_range_changes_nothing() {
        let sample = document("uno dos");
        let at = TextPosition::new(0, 3);
        assert!(sample.removal(at, at).is_empty());
        assert!(sample.removal(at, TextPosition::new(0, 1)).is_empty());
    }

    #[test]
    fn inserting_text_makes_paragraphs_at_line_breaks() {
        let mut edited = document("uno cuatro");
        let insertion = edited.insertion(TextPosition::new(0, 4), &plain("dos\n\ntres "));
        assert_eq!(insertion.end, TextPosition::new(2, 5));
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited.text(), "uno dos\n\ntres cuatro");
    }

    #[test]
    fn inserting_puts_back_what_removing_took() {
        let original = document("uno dos\n\ntres cuatro");
        let (start, end) = (TextPosition::new(0, 2), TextPosition::new(2, 6));
        let fragment = original.fragment_between(start, end);

        let mut document = original.clone();
        let removal = document.removal(start, end);
        apply_all(&mut document, &removal);
        let insertion = document.insertion(start, &fragment);
        apply_all(&mut document, &insertion.changes);
        assert_eq!(document, original);
        assert_eq!(insertion.end, end);
    }

    #[test]
    fn inserting_understands_every_kind_of_line_break_and_tabs() {
        let mut edited = document("");
        let (fragment, skipped) = Fragment::from_text("a\r\nb\rc\nd\te", Format::default());
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited.text(), "a\nb\nc\nd e");
        assert_eq!((skipped, fragment.len()), (0, 9));
    }

    #[test]
    fn inserting_leaves_out_and_counts_what_cannot_be_stored() {
        let mut edited = document("");
        let (fragment, skipped) = Fragment::from_text("año 😀 日本 ok", Format::default());
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited.text(), "año   ok");
        assert_eq!(skipped, 3);
        assert_eq!(insertion.end, TextPosition::new(0, 8));
    }

    #[test]
    fn word_at_finds_the_word_or_the_spaces_under_a_position() {
        let sample = document("uno  dos, tres\n");
        let word = |offset: usize| {
            let (start, end) = sample.word_at(TextPosition::new(0, offset));
            (start.offset, end.offset)
        };
        assert_eq!(word(0), (0, 3));
        assert_eq!(word(2), (0, 3));
        // Between words: the run of spaces.
        assert_eq!(word(3), (3, 5));
        assert_eq!(word(4), (3, 5));
        // Punctuation is part of the word, as it is for `w` and `b`.
        assert_eq!(word(6), (5, 9));
        // At the end of the paragraph: the last word.
        assert_eq!(word(14), (10, 14));
        // An empty paragraph has no word.
        let empty = TextPosition::new(1, 0);
        assert_eq!(sample.word_at(empty), (empty, empty));
    }

    // ----- Formats -----

    /// The formats of a paragraph as letters, one per character: `B` bold,
    /// `I` italic, `U` underlined, `.` plain. Mixtures show the first that applies.
    fn formats(document: &Document, paragraph: usize) -> String {
        document.paragraphs()[paragraph]
            .formats()
            .iter()
            .map(
                |format| match (format.bold, format.italic, format.underline) {
                    (true, ..) => 'B',
                    (_, true, _) => 'I',
                    (_, _, true) => 'U',
                    _ => '.',
                },
            )
            .collect()
    }

    fn format_range(
        document: &mut Document,
        from: (usize, usize),
        to: (usize, usize),
        attribute: Attribute,
        on: bool,
    ) {
        let start = TextPosition::new(from.0, from.1);
        let end = TextPosition::new(to.0, to.1);
        let changes = document.formatting(start, end, attribute, on);
        apply_all(document, &changes);
    }

    #[test]
    fn a_format_switches_attributes_one_by_one() {
        let format = Format::default().with(Attribute::Bold, true);
        assert!(format.has(Attribute::Bold) && !format.has(Attribute::Italic));
        assert!(!format.is_plain());
        let both = format.with(Attribute::Underline, true);
        assert_eq!(
            both.with(Attribute::Bold, false)
                .with(Attribute::Underline, false),
            Format::default()
        );
    }

    #[test]
    fn formatting_a_range_changes_only_the_characters_that_need_it() {
        let mut edited = document("uno dos\ntres");
        format_range(&mut edited, (0, 4), (1, 2), Attribute::Bold, true);
        assert_eq!(formats(&edited, 0), "....BBB");
        assert_eq!(formats(&edited, 1), "BB..");
        assert_eq!(edited.text(), "uno dos\ntres");

        // Already bold characters are left alone: one change per new one.
        let all = edited.formatting(TextPosition::new(0, 0), edited.end(), Attribute::Bold, true);
        assert_eq!(all.len(), 6);
        // Switching off touches only the bold ones.
        let off = edited.formatting(
            TextPosition::new(0, 0),
            edited.end(),
            Attribute::Bold,
            false,
        );
        assert_eq!(off.len(), 5);
    }

    #[test]
    fn formatting_is_undone_by_its_inverse_and_keeps_other_attributes() {
        let mut edited = document("uno dos");
        format_range(&mut edited, (0, 0), (0, 3), Attribute::Italic, true);
        let before = edited.clone();

        let changes = edited.formatting(
            TextPosition::new(0, 2),
            TextPosition::new(0, 6),
            Attribute::Bold,
            true,
        );
        apply_all(&mut edited, &changes);
        // The italic "o" is now bold as well.
        let o = edited.format_at(TextPosition::new(0, 2)).unwrap();
        assert!(o.bold && o.italic);

        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, before);
    }

    #[test]
    fn has_attribute_is_true_only_when_every_character_has_it() {
        let mut edited = document("uno dos\n\ntres");
        format_range(&mut edited, (0, 4), (2, 2), Attribute::Bold, true);
        let has = |from: (usize, usize), to: (usize, usize)| {
            edited.has_attribute(
                TextPosition::new(from.0, from.1),
                TextPosition::new(to.0, to.1),
                Attribute::Bold,
            )
        };
        assert!(has((0, 4), (0, 7)));
        // Across paragraph breaks and an empty paragraph.
        assert!(has((0, 5), (2, 2)));
        assert!(!has((0, 3), (0, 7)));
        assert!(!has((0, 4), (2, 3)));
        // No characters, no attribute.
        assert!(!has((0, 7), (1, 0)));
        assert!(!has((0, 5), (0, 5)));
    }

    #[test]
    fn formats_travel_with_their_characters() {
        let mut edited = document("uno dos tres");
        format_range(&mut edited, (0, 4), (0, 7), Attribute::Bold, true);

        // Typing before moves them; the new character has the format given.
        let typing = edited.typing(TextPosition::new(0, 0), 'X', BOLD).unwrap();
        edited.apply(typing);
        assert_eq!(formats(&edited, 0), "B....BBB.....");

        // Splitting and joining keep them.
        let split = edited.paragraph_break(TextPosition::new(0, 6));
        edited.apply(split);
        assert_eq!(
            (formats(&edited, 0), formats(&edited, 1)),
            ("B....B".to_string(), "BB.....".to_string())
        );
        edited.apply(split.inverse());
        assert_eq!(formats(&edited, 0), "B....BBB.....");

        // Removing a character and undoing brings its format back.
        let removal = edited.delete(TextPosition::new(0, 5))[0];
        edited.apply(removal);
        assert_eq!(formats(&edited, 0), "B....BB.....");
        edited.apply(removal.inverse());
        assert_eq!(formats(&edited, 0), "B....BBB.....");
    }

    #[test]
    fn a_fragment_keeps_formats_and_puts_them_back() {
        let mut original = document("uno dos\ntres");
        format_range(&mut original, (0, 4), (1, 2), Attribute::Bold, true);
        let (start, end) = (TextPosition::new(0, 2), TextPosition::new(1, 3));
        let fragment = original.fragment_between(start, end);
        assert_eq!(fragment.text(), "o dos\ntre");
        assert_eq!(fragment.len(), 9);

        // Cut and pasted back, the document is the same, formats included.
        let mut edited = original.clone();
        let removal = edited.removal(start, end);
        apply_all(&mut edited, &removal);
        assert_eq!(edited.text(), "uns");
        let insertion = edited.insertion(start, &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited, original);

        // Pasted somewhere else it brings its formats along.
        let insertion = edited.insertion(TextPosition::new(1, 4), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(formats(&edited, 1), "BB....BBB");
        assert_eq!(formats(&edited, 2), "BB.");
    }

    #[test]
    fn a_fragment_made_from_text_has_one_format_throughout() {
        let (fragment, skipped) = Fragment::from_text("ab\ncd", BOLD);
        assert_eq!(skipped, 0);
        let mut edited = document("");
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(
            (formats(&edited, 0), formats(&edited, 1)),
            ("BB".to_string(), "BB".to_string())
        );
        // Nothing in, nothing out.
        assert!(Fragment::default().is_empty());
        assert!(Fragment::from_text("", BOLD).0.is_empty());
        assert!(!Fragment::from_text("\n", BOLD).0.is_empty());
    }

    // ----- Alignment -----

    use Alignment::{Center, Justified, Left, Right};

    /// The alignment of every paragraph, as letters: `L`, `C`, `R`, `J`.
    fn alignments(document: &Document) -> String {
        document
            .paragraphs()
            .iter()
            .map(|paragraph| match paragraph.alignment() {
                Left => 'L',
                Center => 'C',
                Right => 'R',
                Justified => 'J',
            })
            .collect()
    }

    /// A document whose paragraphs have the given text and alignments.
    fn aligned(text: &str, letters: &str) -> Document {
        let mut edited = document(text);
        for (index, letter) in letters.chars().enumerate() {
            let alignment = match letter {
                'C' => Center,
                'R' => Right,
                'J' => Justified,
                _ => Left,
            };
            let changes = edited.aligning(index, index, alignment);
            apply_all(&mut edited, &changes);
        }
        edited
    }

    #[test]
    fn aligning_changes_the_paragraphs_that_need_it_and_can_be_undone() {
        let mut edited = aligned("uno\ndos\ntres", "LCL");
        let before = edited.clone();
        assert!(!edited.all_aligned(0, 2, Center));
        assert!(edited.all_aligned(1, 1, Center));

        let changes = edited.aligning(0, 2, Center);
        assert_eq!(changes.len(), 2);
        apply_all(&mut edited, &changes);
        assert_eq!(alignments(&edited), "CCC");
        assert!(edited.all_aligned(0, 2, Center));
        assert_eq!(edited.text(), "uno\ndos\ntres");

        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, before);
        // A paragraph number past the end is taken as the last one.
        assert_eq!(edited.aligning(2, 99, Right).len(), 1);
    }

    #[test]
    fn a_new_paragraph_is_aligned_like_the_one_it_comes_from() {
        let mut edited = aligned("uno dos", "C");
        let split = edited.paragraph_break(TextPosition::new(0, 3));
        edited.apply(split);
        assert_eq!(alignments(&edited), "CC");
        edited.apply(split.inverse());
        assert_eq!(edited, aligned("uno dos", "C"));
    }

    #[test]
    fn joining_keeps_the_alignment_of_the_first_and_undo_restores_the_second() {
        let original = aligned("uno\ndos\ntres", "CRJ");
        // With Backspace at the start of the second, and with Delete at the
        // end of the first: the same change.
        let backspace = original.backspace(TextPosition::new(1, 0));
        assert_eq!(backspace, original.delete(TextPosition::new(0, 3)));
        assert_eq!(backspace.len(), 1);

        let mut edited = original.clone();
        apply_all(&mut edited, &backspace);
        assert_eq!(
            (edited.text().as_str(), alignments(&edited).as_str()),
            ("unodos\ntres", "CJ")
        );
        edited.apply(backspace[0].inverse());
        assert_eq!(edited, original);
    }

    #[test]
    fn removing_an_empty_paragraph_leaves_the_next_one_aligned_as_it_was() {
        // An empty centered line above a right-aligned paragraph.
        let original = aligned("uno\n\ndos", "LCR");
        // Delete on the empty line, or Backspace at the start of "dos".
        for changes in [
            original.delete(TextPosition::new(1, 0)),
            original.backspace(TextPosition::new(2, 0)),
        ] {
            let mut edited = original.clone();
            apply_all(&mut edited, &changes);
            assert_eq!(
                (edited.text().as_str(), alignments(&edited).as_str()),
                ("uno\ndos", "LR")
            );

            let undo: Vec<Change> = changes
                .iter()
                .rev()
                .map(|change| change.inverse())
                .collect();
            apply_all(&mut edited, &undo);
            assert_eq!(edited, original);
        }
    }

    #[test]
    fn removing_from_the_start_of_a_paragraph_keeps_the_alignment_of_what_is_left() {
        let original = aligned("Titulo\ncuerpo\nfin", "CLR");
        // The whole title with its break; then the title and half the body.
        for (end, text, letters) in [
            ((1, 0), "cuerpo\nfin", "LR"),
            ((1, 3), "rpo\nfin", "LR"),
            ((2, 1), "in", "R"),
        ] {
            let mut edited = original.clone();
            let changes = edited.removal(TextPosition::new(0, 0), TextPosition::new(end.0, end.1));
            apply_all(&mut edited, &changes);
            assert_eq!(
                (edited.text().as_str(), alignments(&edited).as_str()),
                (text, letters)
            );

            let undo: Vec<Change> = changes
                .iter()
                .rev()
                .map(|change| change.inverse())
                .collect();
            apply_all(&mut edited, &undo);
            assert_eq!(edited, original);
        }
    }

    #[test]
    fn removing_across_paragraphs_keeps_the_first_alignment_and_is_undone_exactly() {
        let original = aligned("uno\ndos\ntres", "CRJ");
        let mut edited = original.clone();
        let changes = edited.removal(TextPosition::new(0, 1), TextPosition::new(2, 2));
        apply_all(&mut edited, &changes);
        assert_eq!(
            (edited.text().as_str(), alignments(&edited).as_str()),
            ("ues", "C")
        );

        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, original);
    }

    #[test]
    fn whole_paragraphs_keep_their_alignment_when_pasted() {
        let source = aligned("Titulo\nderecha\nresto", "CRJ");
        // "Titulo", "derecha" and their breaks, and the start of "resto".
        let fragment = source.fragment_between(TextPosition::new(0, 0), TextPosition::new(2, 2));

        // At the start of a paragraph: both arrive whole, and the text that
        // was there keeps its own alignment.
        let mut edited = aligned("abajo", "L");
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited.text(), "Titulo\nderecha\nreabajo");
        assert_eq!(alignments(&edited), "CRL");
        assert_eq!(insertion.end, TextPosition::new(2, 2));

        // In the middle of a paragraph the first piece continues that
        // paragraph; the whole one in between keeps its alignment.
        let mut edited = aligned("antes despues", "J");
        let before = edited.clone();
        let insertion = edited.insertion(TextPosition::new(0, 6), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(edited.text(), "antes Titulo\nderecha\nredespues");
        assert_eq!(alignments(&edited), "JRJ");

        // And all of it is undone exactly.
        let undo: Vec<Change> = insertion
            .changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, before);
    }

    #[test]
    fn text_from_outside_takes_the_alignment_of_the_place_it_lands_in() {
        let (fragment, _) = Fragment::from_text("uno\ndos\ntres", Format::default());
        let mut edited = aligned("", "C");
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(alignments(&edited), "CCC");
    }

    #[test]
    fn a_piece_copied_without_its_break_brings_no_alignment() {
        let source = aligned("centrado", "C");
        let fragment = source.fragment_between(TextPosition::new(0, 0), TextPosition::new(0, 8));
        let mut edited = aligned("", "L");
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(
            (edited.text().as_str(), alignments(&edited).as_str()),
            ("centrado", "L")
        );
    }

    // ----- Lists -----

    /// Whether each paragraph is an item of a list, as letters: `b` for
    /// bullets, `n` for numbers, `-` for none.
    fn lists(document: &Document) -> String {
        document
            .paragraphs()
            .iter()
            .map(|paragraph| match paragraph.list() {
                Some(List::Bullets) => 'b',
                Some(List::Numbers) => 'n',
                None => '-',
            })
            .collect()
    }

    /// A document whose paragraphs are items of the lists the letters say.
    fn listed(text: &str, letters: &str) -> Document {
        let mut edited = document(text);
        for (index, letter) in letters.chars().enumerate() {
            let list = match letter {
                'b' => Some(List::Bullets),
                'n' => Some(List::Numbers),
                _ => None,
            };
            let changes = edited.listing(index, index, list);
            apply_all(&mut edited, &changes);
        }
        edited
    }

    #[test]
    fn listing_changes_the_paragraphs_that_need_it_and_can_be_undone() {
        let mut edited = listed("uno\ndos\ntres", "-b-");
        let before = edited.clone();
        assert!(!edited.all_listed(0, 2, Some(List::Bullets)));
        assert!(edited.all_listed(1, 1, Some(List::Bullets)));

        let changes = edited.listing(0, 2, Some(List::Bullets));
        assert_eq!(changes.len(), 2);
        apply_all(&mut edited, &changes);
        assert_eq!(lists(&edited), "bbb");
        // From bullets to numbers, and off again.
        let changes = edited.listing(0, 1, Some(List::Numbers));
        apply_all(&mut edited, &changes);
        assert_eq!(lists(&edited), "nnb");
        assert!(edited.all_listed(0, 1, Some(List::Numbers)));
        let off = edited.listing(0, 2, None);
        apply_all(&mut edited, &off);
        assert_eq!(lists(&edited), "---");

        let mut undone = listed("uno\ndos\ntres", "-b-");
        let changes = undone.listing(0, 2, Some(List::Numbers));
        apply_all(&mut undone, &changes);
        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut undone, &undo);
        assert_eq!(undone, before);
    }

    #[test]
    fn making_a_list_keeps_the_alignment_and_aligning_keeps_the_list() {
        let mut edited = aligned("uno", "C");
        let changes = edited.listing(0, 0, Some(List::Bullets));
        apply_all(&mut edited, &changes);
        assert_eq!(
            (alignments(&edited).as_str(), lists(&edited).as_str()),
            ("C", "b")
        );
        let changes = edited.aligning(0, 0, Right);
        apply_all(&mut edited, &changes);
        assert_eq!(
            (alignments(&edited).as_str(), lists(&edited).as_str()),
            ("R", "b")
        );
    }

    #[test]
    fn a_paragraph_break_in_a_list_item_makes_the_next_item() {
        let mut edited = listed("uno dos\nfuera", "n-");
        let split = edited.paragraph_break(TextPosition::new(0, 3));
        edited.apply(split);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("uno\n dos\nfuera", "nn-")
        );
        edited.apply(split.inverse());
        assert_eq!(edited, listed("uno dos\nfuera", "n-"));
    }

    // ----- Whole paragraphs -----

    /// Makes the changes, checks the result, and checks that undoing them
    /// all gives the original back.
    fn check(original: &Document, changes: &[Change], text: &str, styles: &str) {
        let mut edited = original.clone();
        apply_all(&mut edited, changes);
        assert_eq!(edited.text(), text);
        assert_eq!(alignments(&edited), styles, "{text:?}");
        for change in changes.iter().rev() {
            edited.apply(change.inverse());
        }
        assert_eq!(&edited, original, "undoing {text:?}");
    }

    #[test]
    fn whole_paragraphs_go_with_their_break_and_the_rest_stays_as_it_was() {
        let doc = aligned("uno\ndos\ntres\ncuatro", "LCRJ");
        check(&doc, &doc.paragraphs_removal(1, 2), "uno\ncuatro", "LJ");
        check(
            &doc,
            &doc.paragraphs_removal(0, 0),
            "dos\ntres\ncuatro",
            "CRJ",
        );
        // The last one goes with the break before it.
        check(&doc, &doc.paragraphs_removal(3, 3), "uno\ndos\ntres", "LCR");
        check(&doc, &doc.paragraphs_removal(2, 9), "uno\ndos", "LC");
        // In either order.
        assert_eq!(doc.paragraphs_removal(2, 1), doc.paragraphs_removal(1, 2));
        // All of them: one empty, ordinary paragraph is left.
        check(&doc, &doc.paragraphs_removal(0, 3), "", "L");
        let one = aligned("solo", "C");
        check(&one, &one.paragraphs_removal(0, 0), "", "L");

        // An empty paragraph before the ones removed keeps its own style,
        // and one that is removed takes nothing with it but itself.
        let doc = aligned("\ndos", "CR");
        check(&doc, &doc.paragraphs_removal(1, 1), "", "C");
        let doc = aligned("uno\n\ntres", "LCR");
        check(&doc, &doc.paragraphs_removal(1, 1), "uno\ntres", "LR");
    }

    #[test]
    fn emptying_paragraphs_leaves_one_with_the_style_of_the_first() {
        let doc = aligned("uno\ndos\ntres\ncuatro", "LCRJ");
        check(&doc, &doc.paragraphs_emptying(1, 2), "uno\n\ncuatro", "LCJ");
        check(
            &doc,
            &doc.paragraphs_emptying(3, 3),
            "uno\ndos\ntres\n",
            "LCRJ",
        );
        check(&doc, &doc.paragraphs_emptying(0, 3), "", "L");
        // Nothing to do for a paragraph that is empty already.
        let doc = aligned("uno\n", "LC");
        assert!(doc.paragraphs_emptying(1, 1).is_empty());
    }

    #[test]
    fn whole_paragraphs_are_copied_with_their_formats_and_styles() {
        let mut doc = aligned("uno\ndos\n\ncuatro", "LCRJ");
        format_range(&mut doc, (1, 0), (1, 2), Attribute::Bold, true);
        let copy = doc.paragraphs_fragment(1, 2);
        assert_eq!(copy.paragraph_count(), 2);
        assert_eq!(copy.text(), "dos\n");
        assert_eq!(copy.paragraphs[0], doc.paragraphs()[1]);
        assert_eq!(copy.paragraphs[1], doc.paragraphs()[2]);
        // One empty paragraph is something to paste, with no characters.
        let empty = doc.paragraphs_fragment(2, 2);
        assert_eq!((empty.paragraph_count(), empty.len()), (1, 0));
        assert_eq!(empty.paragraphs[0].alignment(), Right);
        // The range is taken in either order, and stops at the document.
        assert_eq!(doc.paragraphs_fragment(2, 1), copy);
        assert_eq!(doc.paragraphs_fragment(3, 8).text(), "cuatro");
    }

    #[test]
    fn whole_paragraphs_arrive_between_others_without_touching_them() {
        let mut source = aligned("a\nbe", "CJ");
        format_range(&mut source, (1, 0), (1, 1), Attribute::Bold, true);
        let copy = source.paragraphs_fragment(0, 1);

        let doc = aligned("uno\ndos", "LR");
        let end = |index: usize| doc.paragraphs_insertion(index, &copy).end;
        let changes = |index: usize| doc.paragraphs_insertion(index, &copy).changes;
        check(&doc, &changes(0), "a\nbe\nuno\ndos", "CJLR");
        assert_eq!(end(0), TextPosition::new(1, 2));
        check(&doc, &changes(1), "uno\na\nbe\ndos", "LCJR");
        assert_eq!(end(1), TextPosition::new(2, 2));
        // After the last paragraph, and for any number past it.
        check(&doc, &changes(2), "uno\ndos\na\nbe", "LRCJ");
        assert_eq!(end(2), TextPosition::new(3, 2));
        assert_eq!(changes(7), changes(2));

        // Formats come along.
        let mut edited = doc.clone();
        apply_all(&mut edited, &changes(1));
        assert_eq!(formats(&edited, 2), "B.");
        assert_eq!(formats(&edited, 3), "...");

        // An empty paragraph is put in as an empty paragraph.
        let blank = aligned("", "C").paragraphs_fragment(0, 0);
        check(
            &doc,
            &doc.paragraphs_insertion(1, &blank).changes,
            "uno\n\ndos",
            "LCR",
        );
        check(
            &doc,
            &doc.paragraphs_insertion(2, &blank).changes,
            "uno\ndos\n",
            "LRC",
        );
        // Into an empty document: next to its one empty paragraph.
        let empty = document("");
        check(
            &empty,
            &empty.paragraphs_insertion(0, &copy).changes,
            "a\nbe\n",
            "CJL",
        );
        check(
            &empty,
            &empty.paragraphs_insertion(1, &copy).changes,
            "\na\nbe",
            "LCJ",
        );
        // Nothing to put in: nothing to do.
        assert!(
            doc.paragraphs_insertion(1, &Fragment::default())
                .changes
                .is_empty()
        );
    }

    #[test]
    fn text_from_outside_put_in_as_paragraphs_takes_the_style_around_it() {
        let doc = aligned("uno\ndos", "CR");
        let outside = plain("a\nb");
        check(
            &doc,
            &doc.paragraphs_insertion(1, &outside).changes,
            "uno\na\nb\ndos",
            "CRRR",
        );
        check(
            &doc,
            &doc.paragraphs_insertion(2, &outside).changes,
            "uno\ndos\na\nb",
            "CRRR",
        );
    }

    #[test]
    fn a_fragment_can_be_given_a_style_and_a_final_break() {
        let outside = plain("a\nb");
        // As it comes, text from outside takes the style around it...
        let doc = aligned("uno", "C");
        let styled = outside.in_style(doc.paragraphs()[0].style());
        // ...and given one, it brings it along like text copied here.
        let plain_doc = document("x");
        check(
            &plain_doc,
            &plain_doc.paragraphs_insertion(1, &styled).changes,
            "x\na\nb",
            "LCC",
        );
        assert_eq!(styled.text(), "a\nb");

        // With a break after it, what follows starts a new paragraph.
        let broken = outside.followed_by_break();
        assert_eq!(
            (broken.paragraph_count(), broken.text().as_str()),
            (3, "a\nb\n")
        );
        let doc = document("unodos");
        let changes = doc.insertion(TextPosition::new(0, 3), &broken).changes;
        check(&doc, &changes, "unoa\nb\ndos", "LLL");
    }

    #[test]
    fn items_of_a_list_keep_being_items_when_moved_whole() {
        let doc = listed("uno\ndos\ntres\ncuatro", "-bn-");
        let cut = doc.paragraphs_fragment(1, 2);
        let mut edited = doc.clone();
        let removal = edited.paragraphs_removal(1, 2);
        apply_all(&mut edited, &removal);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("uno\ncuatro", "--")
        );
        // Back where they were: the same document again.
        let back = edited.paragraphs_insertion(1, &cut).changes;
        apply_all(&mut edited, &back);
        assert_eq!(edited, doc);
        // And at the end.
        let moved = edited.paragraphs_insertion(4, &cut).changes;
        apply_all(&mut edited, &moved);
        assert_eq!(lists(&edited), "-bn-bn");
    }

    #[test]
    fn joining_and_removing_follow_the_same_rules_for_lists_as_for_alignment() {
        // Backspace at the start of a plain paragraph after an item: the
        // text joins the item.
        let original = listed("uno\ndos\ntres", "b-n");
        let mut edited = original.clone();
        let changes = edited.backspace(TextPosition::new(1, 0));
        apply_all(&mut edited, &changes);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("unodos\ntres", "bn")
        );
        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, original);

        // A whole item removed with its break: what is below stays as it was.
        let mut edited = original.clone();
        let changes = edited.removal(TextPosition::new(0, 0), TextPosition::new(1, 0));
        apply_all(&mut edited, &changes);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("dos\ntres", "-n")
        );
        let undo: Vec<Change> = changes
            .iter()
            .rev()
            .map(|change| change.inverse())
            .collect();
        apply_all(&mut edited, &undo);
        assert_eq!(edited, original);
    }

    #[test]
    fn whole_items_are_still_items_when_pasted() {
        let source = listed("uno\ndos\ntres", "bbn");
        // The two bullets with their breaks.
        let fragment = source.fragment_between(TextPosition::new(0, 0), TextPosition::new(2, 0));
        let mut edited = listed("texto", "-");
        let insertion = edited.insertion(TextPosition::new(0, 0), &fragment);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("uno\ndos\ntexto", "bb-")
        );

        // A piece of an item pasted into plain text is plain text.
        let piece = source.fragment_between(TextPosition::new(0, 1), TextPosition::new(0, 3));
        let mut edited = listed("texto", "-");
        let insertion = edited.insertion(TextPosition::new(0, 5), &piece);
        apply_all(&mut edited, &insertion.changes);
        assert_eq!(
            (edited.text().as_str(), lists(&edited).as_str()),
            ("textono", "-")
        );
    }

    // ----- Tables -----

    /// A document as text, with each table row on a line of its own,
    /// `[a|b|c]`, and each picture before the text of its paragraph,
    /// `{1}caption`.
    fn shape(document: &Document) -> String {
        let mut lines = Vec::new();
        let mut index = 0;
        while index < document.paragraphs().len() {
            match document.row_of(index) {
                Some(row) if row.start == index => {
                    let cells: Vec<String> = document.paragraphs()[row.clone()]
                        .iter()
                        .map(Paragraph::text)
                        .collect();
                    lines.push(format!("[{}]", cells.join("|")));
                    index = row.end;
                }
                _ => {
                    let paragraph = &document.paragraphs()[index];
                    // A cell out of its row would show here with a mark.
                    let stray = if paragraph.cell().is_some() { "?" } else { "" };
                    // A picture shows as its name before the text: `{1}`.
                    let picture = paragraph
                        .picture()
                        .map_or(String::new(), |picture| format!("{{{}}}", picture.id.0));
                    lines.push(format!("{stray}{picture}{}", paragraph.text()));
                    index += 1;
                }
            }
        }
        lines.join("\n")
    }

    /// "antes", a table of `columns` by `rows` whose cells hold the
    /// letters a, b, c... in reading order, and "después".
    fn with_table(columns: usize, rows: usize) -> Document {
        let mut doc = document("antes\ndespués");
        let widths = even_widths(columns, 65).unwrap();
        let insertion = doc.table_insertion(TextPosition::new(1, 0), &widths, rows);
        apply_all(&mut doc, &insertion.changes);
        for (cell, letter) in (0..columns * rows).zip('a'..) {
            doc.insert_char(TextPosition::new(1 + cell, 0), letter);
        }
        assert!(doc.is_well_formed());
        doc
    }

    /// Makes the changes, checks the result and that it is well formed,
    /// and checks that undoing them gives the original back.
    fn check_shape(original: &Document, changes: &[Change], expected: &str) {
        let mut edited = original.clone();
        apply_all(&mut edited, changes);
        assert_eq!(shape(&edited), expected);
        assert!(edited.is_well_formed(), "{expected:?}");
        for change in changes.iter().rev() {
            edited.apply(change.inverse());
        }
        assert_eq!(&edited, original, "undoing {expected:?}");
    }

    fn at(paragraph: usize, offset: usize) -> TextPosition {
        TextPosition::new(paragraph, offset)
    }

    #[test]
    fn columns_share_the_width_of_the_page() {
        // 65 cells: a rule, and for each column two blanks, its text and
        // a rule.
        assert_eq!(even_widths(3, 65), Some(vec![19, 18, 18]));
        assert_eq!(even_widths(1, 65), Some(vec![61]));
        assert_eq!(even_widths(4, 65), Some(vec![13, 13, 13, 13]));
        // As many columns as fit with one character each, and no more.
        assert_eq!(even_widths(16, 65), Some(vec![1; 16]));
        assert_eq!(even_widths(17, 65), None);
        assert_eq!(even_widths(0, 65), None);
        assert_eq!(even_widths(2, 3), None);
        assert_eq!(even_widths(300, 2000), None);
    }

    #[test]
    fn a_table_is_put_in_where_the_cursor_is() {
        let widths = even_widths(2, 65).unwrap();
        // In an empty paragraph: the table, and the paragraph after it.
        let doc = document("uno\n\ndos");
        let insertion = doc.table_insertion(at(1, 0), &widths, 2);
        check_shape(&doc, &insertion.changes, "uno\n[|]\n[|]\n\ndos");
        assert_eq!(insertion.end, at(1, 0));
        // In the middle of a paragraph: it is cut in two around the table.
        let doc = document("unodos");
        let insertion = doc.table_insertion(at(0, 3), &widths, 1);
        check_shape(&doc, &insertion.changes, "uno\n[|]\ndos");
        assert_eq!(insertion.end, at(1, 0));
        // At its end: an empty paragraph is left after the table.
        let insertion = doc.table_insertion(at(0, 6), &widths, 1);
        check_shape(&doc, &insertion.changes, "unodos\n[|]\n");
        // At its start: the table goes first.
        let insertion = doc.table_insertion(at(0, 0), &widths, 1);
        check_shape(&doc, &insertion.changes, "[|]\nunodos");
        assert_eq!(insertion.end, at(0, 0));

        // The cells know their place and their width.
        let table = with_table(3, 2);
        let cell = table.paragraphs()[5].cell().unwrap();
        assert_eq!((cell.column, cell.columns, cell.width), (1, 3, 18));
        assert_eq!(table.paragraphs()[0].cell(), None);
        // What is around keeps its style, and the cells start plain.
        let mut doc = aligned("uno", "C");
        let insertion = doc.table_insertion(at(0, 1), &widths, 1);
        apply_all(&mut doc, &insertion.changes);
        assert_eq!(alignments(&doc), "CLLC");

        // No table inside a table, and none of no size.
        let table = with_table(2, 1);
        assert!(
            table
                .table_insertion(at(1, 0), &widths, 1)
                .changes
                .is_empty()
        );
        assert!(doc.table_insertion(at(0, 0), &[], 1).changes.is_empty());
        assert!(doc.table_insertion(at(0, 0), &widths, 0).changes.is_empty());
    }

    #[test]
    fn rows_and_tables_are_found_from_any_of_their_cells() {
        let doc = with_table(3, 2);
        assert_eq!(shape(&doc), "antes\n[a|b|c]\n[d|e|f]\ndespués");
        assert_eq!(doc.row_of(0), None);
        assert_eq!(doc.row_of(1), Some(1..4));
        assert_eq!(doc.row_of(3), Some(1..4));
        assert_eq!(doc.row_of(4), Some(4..7));
        assert_eq!(doc.row_of(7), None);
        assert_eq!(doc.row_of(99), None);

        let table = doc.table_of(5).unwrap();
        assert_eq!((table.first, table.rows, table.columns()), (1, 2, 3));
        assert_eq!(table.widths, [19, 18, 18]);
        assert_eq!(table.paragraphs(), 1..7);
        assert_eq!(table.place_of(5), (1, 1));
        assert_eq!(table.cell(1, 2), 6);
        assert_eq!(doc.table_of(1), Some(table));
        assert_eq!(doc.table_of(0), None);

        // Rows of another shape right below are another table.
        let mut doc = with_table(2, 1);
        let widths = even_widths(3, 65).unwrap();
        let insertion = doc.table_insertion(at(3, 0), &widths, 1);
        apply_all(&mut doc, &insertion.changes);
        assert_eq!(shape(&doc), "antes\n[a|b]\n[||]\ndespués");
        assert_eq!(doc.table_of(1).unwrap().rows, 1);
        assert_eq!(doc.table_of(4).unwrap().first, 3);
    }

    #[test]
    fn a_row_is_added_above_or_below_another() {
        let mut doc = with_table(2, 2);
        // The second column is aligned to the right, as for numbers.
        for cell in [2, 4] {
            let change = doc.aligning(cell, cell, Alignment::Right);
            apply_all(&mut doc, &change);
        }
        let below = doc.row_insertion(2, true);
        check_shape(&doc, &below.changes, "antes\n[a|b]\n[|]\n[c|d]\ndespués");
        assert_eq!(below.end, at(3, 0));
        let above = doc.row_insertion(1, false);
        check_shape(&doc, &above.changes, "antes\n[|]\n[a|b]\n[c|d]\ndespués");
        assert_eq!(above.end, at(1, 0));
        // The new cells are like those of the row they were made next to.
        let mut longer = doc.clone();
        apply_all(&mut longer, &below.changes);
        assert_eq!(alignments(&longer), "LLRLRLRL");
        assert_eq!(longer.table_of(1).unwrap().rows, 3);

        // After the last row of a table that ends the document.
        let mut doc = document("");
        let widths = even_widths(2, 65).unwrap();
        let table = doc.table_insertion(at(0, 0), &widths, 1);
        apply_all(&mut doc, &table.changes);
        let end = doc.paragraphs_removal(2, 2);
        assert!(end.is_empty(), "the paragraph after a table stays");
        let last = doc.row_insertion(1, true);
        check_shape(&doc, &last.changes, "[|]\n[|]\n");
        // Not a cell: nothing to add a row to.
        assert!(doc.row_insertion(2, true).changes.is_empty());
    }

    #[test]
    fn a_column_is_added_next_to_another_and_the_widths_are_shared_again() {
        let mut doc = with_table(2, 2);
        // The second column is aligned to the right, as for numbers.
        for cell in [2, 4] {
            let change = doc.aligning(cell, cell, Alignment::Right);
            apply_all(&mut doc, &change);
        }
        assert_eq!(doc.table_of(1).unwrap().widths, [29, 29]);
        // After the column of the cursor, from any of its rows.
        for cell in [1, 3] {
            let after = doc.column_insertion(cell, true);
            check_shape(&doc, &after.changes, "antes\n[a||b]\n[c||d]\ndespués");
            assert_eq!(after.end, at(if cell == 1 { 2 } else { 5 }, 0));
        }
        // Before it, and after the last one.
        let before = doc.column_insertion(3, false);
        check_shape(&doc, &before.changes, "antes\n[|a|b]\n[|c|d]\ndespués");
        assert_eq!(before.end, at(4, 0));
        let last = doc.column_insertion(2, true);
        check_shape(&doc, &last.changes, "antes\n[a|b|]\n[c|d|]\ndespués");
        assert_eq!(last.end, at(3, 0));
        // Three columns share the page: 19, 18 and 18 characters.
        let mut wider = doc.clone();
        apply_all(&mut wider, &last.changes);
        let table = wider.table_of(1).unwrap();
        assert_eq!(
            (table.rows, table.widths.as_slice()),
            (2, &[19, 18, 18][..])
        );
        // Each new cell is aligned like the one it was made next to; the
        // others keep their own.
        assert_eq!(alignments(&wider), "LLRRLRRL");

        // As many columns as the page holds, and no more.
        let mut full = document("");
        let widths = even_widths(15, 65).unwrap();
        let table = full.table_insertion(at(0, 0), &widths, 1);
        apply_all(&mut full, &table.changes);
        let one_more = full.column_insertion(0, true);
        apply_all(&mut full, &one_more.changes);
        assert_eq!(full.table_of(0).unwrap().widths, [1; 16]);
        assert!(full.is_well_formed());
        assert!(full.column_insertion(0, true).changes.is_empty());
        // Outside a table there is nothing to add a column to.
        assert!(doc.column_insertion(0, true).changes.is_empty());
    }

    #[test]
    fn a_column_is_taken_away_with_its_text() {
        let mut doc = with_table(3, 2);
        let centered = doc.aligning(2, 2, Alignment::Center);
        apply_all(&mut doc, &centered);
        assert_eq!(shape(&doc), "antes\n[a|b|c]\n[d|e|f]\ndespués");
        // The first, the middle one and the last, from either row.
        let first = doc.column_removal(4);
        check_shape(&doc, &first.changes, "antes\n[b|c]\n[e|f]\ndespués");
        assert_eq!(first.end, at(3, 0));
        let middle = doc.column_removal(2);
        check_shape(&doc, &middle.changes, "antes\n[a|c]\n[d|f]\ndespués");
        assert_eq!(middle.end, at(2, 0));
        let last = doc.column_removal(6);
        check_shape(&doc, &last.changes, "antes\n[a|b]\n[d|e]\ndespués");
        assert_eq!(last.end, at(4, 0));
        // The two that are left share the page, and each cell keeps the
        // alignment it had.
        let mut narrower = doc.clone();
        apply_all(&mut narrower, &first.changes);
        assert_eq!(narrower.table_of(1).unwrap().widths, [29, 29]);
        assert_eq!(alignments(&narrower), "LCLLLL");
        let mut narrower = doc.clone();
        apply_all(&mut narrower, &last.changes);
        assert_eq!(alignments(&narrower), "LLCLLL");

        // The only column of a table takes the table with it.
        let single = with_table(1, 2);
        let all = single.column_removal(2);
        check_shape(&single, &all.changes, "antes\ndespués");
        assert_eq!(all.end, at(1, 0));
        // Not a cell: nothing to take.
        assert!(doc.column_removal(0).changes.is_empty());
    }

    #[test]
    fn backspace_and_delete_never_join_a_cell_to_anything() {
        let doc = with_table(2, 2);
        // At the start and at the end of cells, and around the table.
        for position in [at(1, 0), at(2, 0), at(3, 0), at(5, 0)] {
            assert!(doc.backspace(position).is_empty(), "{position:?}");
        }
        for position in [at(0, 5), at(1, 1), at(2, 1), at(4, 1)] {
            assert!(doc.delete(position).is_empty(), "{position:?}");
        }
        // Inside a cell they remove a character, as anywhere.
        check_shape(
            &doc,
            &doc.backspace(at(1, 1)),
            "antes\n[|b]\n[c|d]\ndespués",
        );
        check_shape(&doc, &doc.delete(at(4, 0)), "antes\n[a|b]\n[c|]\ndespués");

        // An empty paragraph right above a table is the one thing that
        // goes: the table moves up.
        let mut doc = document("uno\n\ndos");
        let widths = even_widths(2, 65).unwrap();
        let table = doc.table_insertion(at(2, 0), &widths, 1);
        apply_all(&mut doc, &table.changes);
        assert_eq!(shape(&doc), "uno\n\n[|]\ndos");
        check_shape(&doc, &doc.backspace(at(2, 0)), "uno\n[|]\ndos");
        check_shape(&doc, &doc.delete(at(1, 0)), "uno\n[|]\ndos");
        // The paragraph below a table stays even when it is empty.
        let doc = with_table(1, 1);
        let emptied = doc.removal(at(2, 0), at(2, 7));
        let mut doc = doc.clone();
        apply_all(&mut doc, &emptied);
        assert!(doc.backspace(at(2, 0)).is_empty());
        assert!(doc.delete(at(1, 1)).is_empty());
    }

    #[test]
    fn removing_a_stretch_of_text_empties_cells_and_keeps_the_rows() {
        let doc = with_table(2, 3);
        assert_eq!(shape(&doc), "antes\n[a|b]\n[c|d]\n[e|f]\ndespués");
        // From one cell into another: their text goes, the cells stay.
        check_shape(
            &doc,
            &doc.removal(at(2, 0), at(4, 1)),
            "antes\n[a|]\n[|]\n[e|f]\ndespués",
        );
        // Whole rows with their breaks, inside the table: still only
        // emptied. It takes more than a slip of the mouse to lose a row.
        for (start, end) in [(at(3, 0), at(5, 0)), (at(2, 1), at(4, 1))] {
            check_shape(
                &doc,
                &doc.removal(start, end),
                "antes\n[a|b]\n[|]\n[e|f]\ndespués",
            );
        }
        check_shape(
            &doc,
            &doc.removal(at(1, 0), at(6, 1)),
            "antes\n[|]\n[|]\n[|]\ndespués",
        );
        // From before the table into it, and from it to after it.
        check_shape(
            &doc,
            &doc.removal(at(0, 2), at(1, 1)),
            "an\n[|b]\n[c|d]\n[e|f]\ndespués",
        );
        check_shape(
            &doc,
            &doc.removal(at(6, 0), at(7, 3)),
            "antes\n[a|b]\n[c|d]\n[e|]\npués",
        );
    }

    #[test]
    fn rows_go_with_a_range_that_leaves_the_table() {
        let doc = with_table(2, 3);
        // From the text above, over two whole rows and into the third:
        // the two go, the third is emptied as far as the range reaches.
        check_shape(&doc, &doc.removal(at(0, 2), at(5, 1)), "an\n[|f]\ndespués");
        // From the middle of the first row to the text below.
        check_shape(&doc, &doc.removal(at(2, 0), at(7, 3)), "antes\n[a|]\npués");
        // The whole table, from the text before to the text after: what
        // is left of the two paragraphs becomes one.
        check_shape(&doc, &doc.removal(at(0, 2), at(7, 3)), "anpués");
        // From the start of the paragraph before: that one goes too.
        check_shape(
            &doc,
            &doc.removal(at(0, 0), at(3, 0)),
            "[c|d]\n[e|f]\ndespués",
        );
        // Up to the very end of the table, the break after it not taken.
        check_shape(&doc, &doc.removal(at(0, 5), at(6, 1)), "antes\ndespués");
        // Everything.
        check_shape(&doc, &doc.removal(at(0, 0), at(7, 7)), "");

        // Two tables with a paragraph between them: the rows next to the
        // paragraph go with it; the far ones are emptied.
        let mut two = with_table(2, 2);
        let widths = even_widths(2, 65).unwrap();
        let second = two.table_insertion(at(5, 7), &widths, 2);
        apply_all(&mut two, &second.changes);
        assert_eq!(shape(&two), "antes\n[a|b]\n[c|d]\ndespués\n[|]\n[|]\n");
        two.insert_char(at(9, 0), 'z');
        check_shape(
            &two,
            &two.removal(at(2, 0), at(9, 0)),
            "antes\n[a|]\n[|z]\n",
        );

        // With the paragraph that is always left after a table, selecting
        // everything and removing it takes the table too.
        let mut made = document("");
        let table = made.table_insertion(at(0, 0), &widths, 2);
        apply_all(&mut made, &table.changes);
        assert_eq!(shape(&made), "[|]\n[|]\n");
        check_shape(&made, &made.removal(at(0, 0), made.end()), "");
        // A document that is only rows (they can be pasted at its end)
        // has no outside to leave to: its cells are emptied.
        let rows = made.paragraphs()[..4].to_vec();
        let mut only = Document::from_paragraphs(made.page, rows);
        only.insert_char(at(0, 0), 'x');
        only.insert_char(at(3, 0), 'y');
        assert_eq!(shape(&only), "[x|]\n[|y]");
        check_shape(&only, &only.removal(at(0, 0), only.end()), "[|]\n[|]");
        // Taken as whole paragraphs, everything goes all the same.
        let all = only.paragraphs_removal(0, 3);
        check_shape(&only, &all, "");
        let mut after = only.clone();
        apply_all(&mut after, &all);
        assert_eq!(after.paragraphs()[0].cell(), None);
    }

    #[test]
    fn whole_paragraphs_in_a_table_are_cells_and_rows() {
        let doc = with_table(2, 2);
        // Taken away as whole paragraphs, the rows that are whole go.
        check_shape(&doc, &doc.paragraphs_removal(1, 2), "antes\n[c|d]\ndespués");
        check_shape(&doc, &doc.paragraphs_removal(3, 4), "antes\n[a|b]\ndespués");
        check_shape(&doc, &doc.paragraphs_removal(1, 4), "antes\ndespués");
        // A cell alone, or the cells left over of a row, are emptied.
        check_shape(
            &doc,
            &doc.paragraphs_removal(2, 2),
            "antes\n[a|]\n[c|d]\ndespués",
        );
        check_shape(&doc, &doc.paragraphs_removal(1, 3), "antes\n[|d]\ndespués");
        // With the paragraphs around it.
        check_shape(&doc, &doc.paragraphs_removal(0, 2), "[c|d]\ndespués");
        check_shape(&doc, &doc.paragraphs_removal(3, 5), "antes\n[a|b]\n");
        check_shape(&doc, &doc.paragraphs_removal(0, 5), "");
        // The paragraph after the table, last of the document, is emptied
        // and stays.
        check_shape(&doc, &doc.paragraphs_removal(5, 5), "antes\n[a|b]\n[c|d]\n");

        // Emptying leaves the cells there to type in.
        check_shape(
            &doc,
            &doc.paragraphs_emptying(3, 3),
            "antes\n[a|b]\n[|d]\ndespués",
        );
        check_shape(
            &doc,
            &doc.paragraphs_emptying(1, 4),
            "antes\n[|]\n[|]\ndespués",
        );
        // From outside the table it takes the rows, as removing does.
        check_shape(&doc, &doc.paragraphs_emptying(0, 4), "\ndespués");

        // A table that ends the document, taken whole with what is before.
        let mut last = document("uno");
        let widths = even_widths(2, 65).unwrap();
        let table = last.table_insertion(at(0, 3), &widths, 1);
        apply_all(&mut last, &table.changes);
        assert_eq!(shape(&last), "uno\n[|]\n");
        check_shape(&last, &last.paragraphs_removal(1, 3), "uno");
        check_shape(&last, &last.paragraphs_removal(0, 3), "");
    }

    #[test]
    fn what_is_put_into_a_cell_stays_in_that_cell() {
        let doc = with_table(2, 1);
        let (lines, _) = Fragment::from_text("uno\ndos\n\ntres", Format::default());
        let insertion = doc.insertion(at(1, 1), &lines);
        check_shape(
            &doc,
            &insertion.changes,
            "antes\n[auno dos  tres|b]\ndespués",
        );
        assert_eq!(insertion.end, at(1, 14));
        // Paragraphs with styles of their own bring none of them.
        let centered = aligned("x\ny", "CC").paragraphs_fragment(0, 1);
        let mut edited = doc.clone();
        apply_all(&mut edited, &doc.insertion(at(2, 0), &centered).changes);
        assert_eq!(shape(&edited), "antes\n[a|x yb]\ndespués");
        assert_eq!(alignments(&edited), "LLLL");
    }

    #[test]
    fn rows_are_pasted_as_rows_only_when_they_are_whole() {
        let doc = with_table(2, 2);
        // A whole row, as paragraphs: below the row of the cursor when
        // asked for the middle of a row, and as one more row.
        let row = doc.paragraphs_fragment(1, 2);
        for place in [2, 3] {
            let insertion = doc.paragraphs_insertion(place, &row);
            check_shape(
                &doc,
                &insertion.changes,
                "antes\n[a|b]\n[a|b]\n[c|d]\ndespués",
            );
        }
        // Before the table, after it, and at the end of the document.
        check_shape(
            &doc,
            &doc.paragraphs_insertion(1, &row).changes,
            "antes\n[a|b]\n[a|b]\n[c|d]\ndespués",
        );
        check_shape(
            &doc,
            &doc.paragraphs_insertion(0, &row).changes,
            "[a|b]\nantes\n[a|b]\n[c|d]\ndespués",
        );
        check_shape(
            &doc,
            &doc.paragraphs_insertion(6, &row).changes,
            "antes\n[a|b]\n[c|d]\ndespués\n[a|b]",
        );
        // One cell alone, or a row and a half, is just paragraphs; put
        // between two rows they cut the table in two.
        let cell = doc.paragraphs_fragment(2, 2);
        check_shape(
            &doc,
            &doc.paragraphs_insertion(2, &cell).changes,
            "antes\n[a|b]\nb\n[c|d]\ndespués",
        );
        let more = doc.paragraphs_fragment(1, 3);
        check_shape(
            &doc,
            &doc.paragraphs_insertion(5, &more).changes,
            "antes\n[a|b]\n[c|d]\n[a|b]\nc\ndespués",
        );
        // Lines from outside next to a cell are ordinary paragraphs.
        let (lines, _) = Fragment::from_text("x\ny", Format::default());
        check_shape(
            &doc,
            &doc.paragraphs_insertion(4, &lines).changes,
            "antes\n[a|b]\n[c|d]\nx\ny\ndespués",
        );

        // Copied as a stretch of text: the rows that are whole and have
        // their breaks arrive as rows at the start of a paragraph...
        let stretch = doc.fragment_between(at(1, 0), at(5, 0));
        check_shape(
            &doc,
            &doc.insertion(at(0, 0), &stretch).changes,
            "[a|b]\n[c|d]\nantes\n[a|b]\n[c|d]\ndespués",
        );
        // ...and in the middle of one, all but the row that is glued to
        // the text before.
        check_shape(
            &doc,
            &doc.insertion(at(0, 2), &stretch).changes,
            "ana\nb\n[c|d]\ntes\n[a|b]\n[c|d]\ndespués",
        );
        // Without the break after the last cell it is half a row.
        let half = doc.fragment_between(at(3, 0), at(4, 1));
        check_shape(
            &doc,
            &doc.insertion(at(5, 0), &half).changes,
            "antes\n[a|b]\n[c|d]\nc\nddespués",
        );
    }

    #[test]
    fn rows_pasted_at_the_caption_of_a_picture_do_not_leave_half_a_row() {
        // A table, and below it a picture whose caption is still empty:
        // where the cursor is right after a picture or a formula is put
        // in.
        let table = with_table(2, 2);
        let mut doc = table.clone();
        let put = doc.picture_insertion(at(5, 0), picture(1));
        apply_all(&mut doc, &put.changes);
        assert_eq!(shape(&doc), "antes\n[a|b]\n[c|d]\n{1}\ndespués");

        // The two rows, with their breaks. The first cell becomes the
        // caption, which stays with its picture; the cell that was next
        // to it is then half a row, and arrives as a paragraph. The row
        // after them is whole.
        let rows = table.fragment_between(at(1, 0), at(5, 0));
        check_shape(
            &doc,
            &doc.insertion(at(5, 0), &rows).changes,
            "antes\n[a|b]\n[c|d]\n{1}a\nb\n[c|d]\n\ndespués",
        );
        // One row alone: its second cell is a paragraph too.
        let row = table.fragment_between(at(1, 0), at(3, 0));
        check_shape(
            &doc,
            &doc.insertion(at(5, 0), &row).changes,
            "antes\n[a|b]\n[c|d]\n{1}a\nb\n\ndespués",
        );
    }

    #[test]
    fn cells_are_aligned_but_are_never_items_of_a_list() {
        let doc = with_table(2, 1);
        let listed = doc.listing(0, 3, Some(List::Bullets));
        let mut edited = doc.clone();
        apply_all(&mut edited, &listed);
        assert_eq!(lists(&edited), "b--b");
        assert!(edited.is_well_formed());
        assert!(edited.all_listed(0, 3, Some(List::Bullets)));
        assert!(!edited.all_listed(1, 2, Some(List::Bullets)));
        assert!(edited.all_listed(1, 2, None));
        assert!(!edited.all_listed(0, 2, None));

        let centered = doc.aligning(1, 2, Alignment::Center);
        let mut edited = doc.clone();
        apply_all(&mut edited, &centered);
        assert_eq!(alignments(&edited), "LCCL");
        assert_eq!(shape(&edited), "antes\n[a|b]\ndespués");
        assert!(edited.is_well_formed());
    }

    // ----- Pictures -----

    /// A mark for the picture named `id`, ten cells by six.
    fn picture(id: u64) -> Picture {
        Picture {
            id: PictureId(id),
            cols: 10,
            rows: 6,
        }
    }

    /// A document from text in which a line that starts with a number in
    /// braces is a paragraph with that picture: the opposite of `shape`.
    fn illustrated(text: &str) -> Document {
        let mut doc = document("");
        let paragraphs = text.split('\n').map(|line| {
            let marked = line.strip_prefix('{').and_then(|rest| rest.split_once('}'));
            match marked {
                Some((id, caption)) => {
                    let mut paragraph = Paragraph::from_text(caption);
                    paragraph.set_style(ParagraphStyle {
                        picture: Some(picture(id.parse().unwrap())),
                        ..ParagraphStyle::default()
                    });
                    paragraph
                }
                None => Paragraph::from_text(line),
            }
        });
        doc.paragraphs = paragraphs.collect();
        assert_eq!(shape(&doc), text);
        assert!(doc.is_well_formed());
        doc
    }

    #[test]
    fn a_picture_goes_in_a_paragraph_of_its_own_where_the_cursor_is() {
        let doc = document("uno dos\n\ntres");
        let put = |doc: &Document, paragraph, offset| {
            doc.picture_insertion(at(paragraph, offset), picture(1))
        };
        // An empty paragraph takes the picture itself.
        let empty = put(&doc, 1, 0);
        check_shape(&doc, &empty.changes, "uno dos\n{1}\ntres");
        assert_eq!(empty.end, at(1, 0));
        // In front of the text, in the middle of it and after it. The
        // text after the cursor goes below the picture: the caption
        // starts out empty.
        let before = put(&doc, 0, 0);
        check_shape(&doc, &before.changes, "{1}\nuno dos\n\ntres");
        assert_eq!(before.end, at(0, 0));
        let inside = put(&doc, 0, 3);
        check_shape(&doc, &inside.changes, "uno\n{1}\n dos\n\ntres");
        assert_eq!(inside.end, at(1, 0));
        let after = put(&doc, 0, 7);
        check_shape(&doc, &after.changes, "uno dos\n{1}\n\ntres");
        assert_eq!(after.end, at(1, 0));

        // In a caption, the new picture goes after the one that is there
        // and the text before the cursor.
        let doc = illustrated("uno\n{2}pie\ntres");
        check_shape(&doc, &put(&doc, 1, 0).changes, "uno\n{2}\n{1}\npie\ntres");
        check_shape(&doc, &put(&doc, 1, 1).changes, "uno\n{2}p\n{1}\nie\ntres");
        let after = put(&doc, 1, 3);
        check_shape(&doc, &after.changes, "uno\n{2}pie\n{1}\ntres");
        assert_eq!(after.end, at(2, 0));
        let doc = illustrated("{2}");
        check_shape(&doc, &put(&doc, 0, 0).changes, "{2}\n{1}");

        // The picture is aligned like the text it is put in, and is never
        // an item of a list, though the text around it goes on being one.
        let mut doc = document("uno dos");
        let aligned = doc.aligning(0, 0, Right);
        apply_all(&mut doc, &aligned);
        let listed = doc.listing(0, 0, Some(List::Bullets));
        apply_all(&mut doc, &listed);
        let inside = put(&doc, 0, 3);
        let mut edited = doc.clone();
        apply_all(&mut edited, &inside.changes);
        assert_eq!(shape(&edited), "uno\n{1}\n dos");
        assert_eq!(
            (alignments(&edited), lists(&edited)),
            ("RRR".into(), "b-b".into())
        );
        assert!(edited.is_well_formed());
        let mut empty = document("");
        let listed = empty.listing(0, 0, Some(List::Numbers));
        apply_all(&mut empty, &listed);
        check_shape(&empty, &put(&empty, 0, 0).changes, "{1}");

        // Nothing is put inside a table.
        let table = with_table(2, 1);
        assert!(put(&table, 1, 0).changes.is_empty());
        assert!(put(&table, 2, 1).changes.is_empty());
    }

    #[test]
    fn a_picture_changes_size_and_is_taken_away_leaving_its_text() {
        let doc = illustrated("uno\n{1}pie");
        let resized = doc.picture_resizing(1, 30, 18).unwrap();
        let mut edited = doc.clone();
        edited.apply(resized);
        let wider = Picture {
            cols: 30,
            rows: 18,
            ..picture(1)
        };
        assert_eq!(edited.paragraphs()[1].picture(), Some(wider));
        assert_eq!(shape(&edited), "uno\n{1}pie");
        edited.apply(resized.inverse());
        assert_eq!(edited, doc);
        // The size it has is no change, and text has no picture to size.
        assert_eq!(doc.picture_resizing(1, 10, 6), None);
        assert_eq!(doc.picture_resizing(0, 30, 18), None);
        assert_eq!(doc.picture_resizing(9, 30, 18), None);

        check_shape(&doc, &[doc.picture_removal(1).unwrap()], "uno\npie");
        assert_eq!(doc.picture_removal(0), None);
        assert_eq!(doc.picture_removal(9), None);
    }

    #[test]
    fn enter_leaves_the_picture_above_and_a_paragraph_opens_plain_over_it() {
        let doc = illustrated("uno\n{1}pie\ntres");
        // The picture stays with the first part, wherever the cut is.
        for (offset, expected) in [
            (0, "uno\n{1}\npie\ntres"),
            (2, "uno\n{1}pi\ne\ntres"),
            (3, "uno\n{1}pie\n\ntres"),
        ] {
            check_shape(&doc, &[doc.paragraph_break(at(1, offset))], expected);
        }
        // A paragraph opened above it is like it, without the picture.
        let mut centered = doc.clone();
        let change = centered.aligning(1, 1, Center);
        apply_all(&mut centered, &change);
        let opened = centered.opening_above(1);
        check_shape(&centered, &opened, "uno\n\n{1}pie\ntres");
        let mut edited = centered.clone();
        apply_all(&mut edited, &opened);
        assert_eq!(alignments(&edited), "LCCL");
        // Above ordinary text it is one cut, as it always was.
        assert_eq!(doc.opening_above(2), [doc.paragraph_break(at(2, 0))]);
        check_shape(&doc, &doc.opening_above(2), "uno\n{1}pie\n\ntres");
    }

    #[test]
    fn backspace_and_delete_take_a_picture_before_they_join_its_paragraph() {
        let doc = illustrated("texto\n{1}pie\nfin");
        // At the start of the caption, what is before the cursor is the
        // picture. With it gone, the next Backspace joins as usual.
        let first = doc.backspace(at(1, 0));
        assert_eq!(first, [doc.picture_removal(1).unwrap()]);
        check_shape(&doc, &first, "texto\npie\nfin");
        let mut edited = doc.clone();
        apply_all(&mut edited, &first);
        check_shape(&edited, &edited.backspace(at(1, 0)), "textopie\nfin");
        // The same from the other side, with Delete.
        let first = doc.delete(at(0, 5));
        check_shape(&doc, &first, "texto\npie\nfin");
        assert_eq!(first.len(), 1);
        // Inside the text around it, nothing is different.
        check_shape(&doc, &doc.backspace(at(1, 1)), "texto\n{1}ie\nfin");
        check_shape(&doc, &doc.delete(at(0, 4)), "text\n{1}pie\nfin");
        // The paragraph after a caption joins it.
        check_shape(&doc, &doc.backspace(at(2, 0)), "texto\n{1}piefin");
        check_shape(&doc, &doc.delete(at(1, 3)), "texto\n{1}piefin");

        // An empty paragraph above a picture goes away on Delete, and
        // the picture moves up with its text.
        let doc = illustrated("\n{1}pie");
        check_shape(&doc, &doc.delete(at(0, 0)), "{1}pie");
        // But a picture with no caption does not swallow the next one.
        let doc = illustrated("{1}\n{2}pie");
        check_shape(&doc, &doc.delete(at(0, 0)), "{1}\npie");
        check_shape(&doc, &doc.backspace(at(1, 0)), "{1}\npie");
    }

    #[test]
    fn removing_text_takes_the_pictures_it_runs_over_and_no_other() {
        let doc = illustrated("uno\n{1}dos\ntres");
        let removed = |from: (usize, usize), to: (usize, usize)| {
            doc.removal(at(from.0, from.1), at(to.0, to.1))
        };
        // From the paragraph before into the caption: over the picture.
        check_shape(&doc, &removed((0, 1), (1, 2)), "us\ntres");
        check_shape(&doc, &removed((0, 0), (1, 2)), "s\ntres");
        check_shape(&doc, &removed((0, 0), (2, 1)), "res");
        // Up to the very start of the caption, with nothing left of the
        // text before: the picture is past the range, and moves up.
        check_shape(&doc, &removed((0, 0), (1, 0)), "{1}dos\ntres");
        // With text left before it, the two become one paragraph, and a
        // picture cannot be in the middle of one.
        check_shape(&doc, &removed((0, 1), (1, 0)), "udos\ntres");
        // From the caption on: the picture is before the range.
        check_shape(&doc, &removed((1, 0), (1, 3)), "uno\n{1}\ntres");
        check_shape(&doc, &removed((1, 0), (2, 2)), "uno\n{1}es");
        check_shape(&doc, &removed((1, 1), (2, 1)), "uno\n{1}dres");

        // Of two pictures with nothing between them, the first stays.
        let doc = illustrated("{1}a\n{2}b");
        check_shape(&doc, &doc.removal(at(0, 0), at(1, 0)), "{1}b");
        check_shape(&doc, &doc.removal(at(0, 0), at(1, 1)), "{1}");
        check_shape(&doc, &doc.removal(at(0, 1), at(1, 1)), "{1}a");

        // Next to a table. A range that takes a row whole and leaves the
        // table takes the row, as ever; the picture is there only if the
        // range goes on past the start of its caption.
        let mut doc = with_table(2, 1);
        let put = doc.picture_insertion(at(3, 0), picture(1));
        apply_all(&mut doc, &put.changes);
        assert_eq!(shape(&doc), "antes\n[a|b]\n{1}\ndespués");
        let removed = |from: (usize, usize), to: (usize, usize)| {
            doc.removal(at(from.0, from.1), at(to.0, to.1))
        };
        check_shape(&doc, &removed((1, 0), (3, 0)), "antes\n{1}\ndespués");
        check_shape(&doc, &removed((1, 0), (4, 3)), "antes\npués");
        check_shape(&doc, &removed((0, 2), (4, 3)), "anpués");
        // From inside a cell the row stays, and nothing joins it.
        check_shape(&doc, &removed((1, 1), (3, 0)), "antes\n[a|]\n{1}\ndespués");
        check_shape(&doc, &removed((1, 1), (4, 2)), "antes\n[a|]\nspués");
        check_shape(&doc, &removed((3, 0), (4, 3)), "antes\n[a|b]\n{1}pués");
    }

    #[test]
    fn whole_paragraphs_go_with_their_pictures() {
        let doc = illustrated("uno\n{1}dos\ntres");
        check_shape(&doc, &doc.paragraphs_removal(1, 1), "uno\ntres");
        // The picture of the paragraph that moves up is not touched.
        check_shape(&doc, &doc.paragraphs_removal(0, 0), "{1}dos\ntres");
        check_shape(&doc, &doc.paragraphs_removal(2, 2), "uno\n{1}dos");
        check_shape(&doc, &doc.paragraphs_removal(1, 2), "uno");
        check_shape(&doc, &doc.paragraphs_removal(0, 1), "tres");
        check_shape(&doc, &doc.paragraphs_removal(0, 2), "");
        let last = illustrated("uno\n{1}dos");
        check_shape(&last, &last.paragraphs_removal(0, 0), "{1}dos");
        check_shape(&last, &last.paragraphs_removal(1, 1), "uno");
        let only = illustrated("{1}dos");
        check_shape(&only, &only.paragraphs_removal(0, 0), "");
        let two = illustrated("{1}a\n{2}b");
        check_shape(&two, &two.paragraphs_removal(0, 0), "{2}b");
        check_shape(&two, &two.paragraphs_removal(1, 1), "{1}a");

        // Around a table: rows and pictures go each on their own.
        let mut table = with_table(2, 1);
        for (paragraph, id) in [(3, 2), (0, 1)] {
            let put = table.picture_insertion(at(paragraph, 5), picture(id));
            apply_all(&mut table, &put.changes);
        }
        assert_eq!(shape(&table), "antes\n{1}\n[a|b]\ndespu\n{2}\nés");
        let gone = |first, last| table.paragraphs_removal(first, last);
        check_shape(&table, &gone(1, 1), "antes\n[a|b]\ndespu\n{2}\nés");
        check_shape(&table, &gone(2, 3), "antes\n{1}\ndespu\n{2}\nés");
        check_shape(&table, &gone(1, 3), "antes\ndespu\n{2}\nés");
        check_shape(&table, &gone(2, 4), "antes\n{1}\n{2}\nés");
        check_shape(&table, &gone(4, 5), "antes\n{1}\n[a|b]\nés");
        check_shape(&table, &gone(0, 5), "és");
        // Text taken from a caption into a cell leaves both in place.
        check_shape(
            &table,
            &table.removal(at(1, 0), at(2, 1)),
            "antes\n{1}\n[|b]\ndespu\n{2}\nés",
        );

        // Emptied to be written again, a paragraph keeps its picture.
        check_shape(&doc, &doc.paragraphs_emptying(1, 1), "uno\n{1}\ntres");
        check_shape(&doc, &doc.paragraphs_emptying(1, 2), "uno\n{1}");
        check_shape(&doc, &doc.paragraphs_emptying(0, 1), "\ntres");
    }

    #[test]
    fn a_copy_carries_the_pictures_it_runs_over() {
        let doc = illustrated("uno\n{1}dos\ntres");
        let one = PictureId(1);
        // Text from the caption alone has no picture: it comes before.
        assert_eq!(doc.fragment_between(at(1, 0), at(1, 3)).pictures(), []);
        assert_eq!(doc.fragment_between(at(1, 0), at(2, 2)).pictures(), []);
        // From before it into its caption, and whole paragraphs, do.
        let across = doc.fragment_between(at(0, 1), at(1, 2));
        assert_eq!(across.pictures(), [one]);
        assert_eq!(doc.fragment_between(at(0, 3), at(1, 0)).pictures(), [one]);
        let whole = doc.paragraphs_fragment(1, 1);
        assert_eq!(whole.pictures(), [one]);
        assert_eq!(doc.paragraphs_fragment(0, 2).pictures(), [one]);
        // Text from outside never does, whatever it is made to look like.
        let (outside, _) = Fragment::from_text("x\ny", Format::default());
        assert_eq!(outside.pictures(), []);
        let like_caption = outside.in_style(doc.paragraphs()[1].style());
        assert_eq!(like_caption.pictures(), []);

        // Pasted, the picture arrives with its paragraph, and the text
        // after the cursor goes on as its caption.
        let pasted = doc.insertion(at(2, 2), &across);
        check_shape(&doc, &pasted.changes, "uno\n{1}dos\ntrno\n{1}does");
        assert_eq!(pasted.end, at(3, 2));
        let longer = doc.fragment_between(at(0, 1), at(2, 1));
        check_shape(
            &doc,
            &doc.insertion(at(2, 4), &longer).changes,
            "uno\n{1}dos\ntresno\n{1}dos\nt",
        );
        // Into a caption: the picture there stays with the text before
        // the cursor, and is not copied down with the text after it.
        check_shape(
            &doc,
            &doc.insertion(at(1, 1), &outside).changes,
            "uno\n{1}dx\nyos\ntres",
        );
        check_shape(
            &doc,
            &doc.insertion(at(1, 1), &across).changes,
            "uno\n{1}dno\n{1}doos\ntres",
        );
        // At the very start of a caption the first piece is more caption.
        let other = illustrated("{2}otro\nfin");
        let whole_other = other.paragraphs_fragment(0, 0).followed_by_break();
        check_shape(
            &doc,
            &doc.insertion(at(1, 0), &whole_other).changes,
            "uno\n{1}otro\ndos\ntres",
        );
        // At the start of ordinary text it is a paragraph of its own.
        check_shape(
            &doc,
            &doc.insertion(at(2, 0), &whole_other).changes,
            "uno\n{1}dos\n{2}otro\ntres",
        );
        // Inside a cell everything is text of that cell.
        let table = with_table(2, 1);
        check_shape(
            &table,
            &table.insertion(at(1, 1), &across).changes,
            "antes\n[ano do|b]\ndespués",
        );
    }

    #[test]
    fn whole_paragraphs_are_put_in_with_their_pictures() {
        let doc = illustrated("uno\n{1}dos\ntres");
        let whole = doc.paragraphs_fragment(1, 1);
        // Above the picture it was copied from: two of the same.
        check_shape(
            &doc,
            &doc.paragraphs_insertion(1, &whole).changes,
            "uno\n{1}dos\n{1}dos\ntres",
        );
        check_shape(
            &doc,
            &doc.paragraphs_insertion(0, &whole).changes,
            "{1}dos\nuno\n{1}dos\ntres",
        );
        check_shape(
            &doc,
            &doc.paragraphs_insertion(3, &whole).changes,
            "uno\n{1}dos\ntres\n{1}dos",
        );
        // Ordinary paragraphs above a picture leave it as it was.
        let plain = doc.paragraphs_fragment(0, 0);
        check_shape(
            &doc,
            &doc.paragraphs_insertion(1, &plain).changes,
            "uno\nuno\n{1}dos\ntres",
        );
        // Text from outside is like the paragraph it lands next to, but
        // has no picture.
        let (outside, _) = Fragment::from_text("x\ny", Format::default());
        check_shape(
            &doc,
            &doc.paragraphs_insertion(1, &outside).changes,
            "uno\nx\ny\n{1}dos\ntres",
        );
        let last = illustrated("uno\n{1}dos");
        check_shape(
            &last,
            &last.paragraphs_insertion(2, &outside).changes,
            "uno\n{1}dos\nx\ny",
        );
    }

    #[test]
    fn a_paragraph_with_a_picture_is_never_an_item_of_a_list() {
        let doc = illustrated("uno\n{1}dos\ntres");
        let listed = doc.listing(0, 2, Some(List::Bullets));
        let mut edited = doc.clone();
        apply_all(&mut edited, &listed);
        assert_eq!(lists(&edited), "b-b");
        assert!(edited.is_well_formed());
        assert!(edited.all_listed(0, 2, Some(List::Bullets)));
        assert!(!edited.all_listed(1, 1, Some(List::Bullets)));
        assert!(edited.all_listed(1, 1, None));
        assert!(doc.listing(1, 1, Some(List::Numbers)).is_empty());
        // It is aligned like any other, picture and caption together.
        let centered = doc.aligning(1, 1, Center);
        check_shape(&doc, &centered, "uno\n{1}dos\ntres");
        assert_eq!(centered.len(), 1);

        // A paragraph that was given both would not be well formed.
        let mut broken = doc.clone();
        let style = ParagraphStyle {
            list: Some(List::Bullets),
            ..doc.paragraphs()[1].style()
        };
        broken.paragraphs[1].set_style(style);
        assert!(!broken.is_well_formed());
        let mut broken = with_table(1, 1);
        let style = ParagraphStyle {
            picture: Some(picture(1)),
            ..broken.paragraphs()[1].style()
        };
        broken.paragraphs[1].set_style(style);
        assert!(!broken.is_well_formed());
    }

    #[test]
    fn a_table_goes_below_the_picture_of_the_paragraph_it_is_put_in() {
        let doc = illustrated("uno\n{1}dos\ntres");
        let widths = even_widths(2, 65).unwrap();
        // In the caption: only the text after the cursor goes below.
        let inside = doc.table_insertion(at(1, 2), &widths, 1);
        check_shape(&doc, &inside.changes, "uno\n{1}do\n[|]\ns\ntres");
        let after = doc.table_insertion(at(1, 3), &widths, 1);
        check_shape(&doc, &after.changes, "uno\n{1}dos\n[|]\n\ntres");
        // At its start, the table goes above picture and caption.
        let above = doc.table_insertion(at(1, 0), &widths, 1);
        check_shape(&doc, &above.changes, "uno\n[|]\n{1}dos\ntres");
    }

    #[test]
    fn a_document_keeps_each_picture_once_and_knows_which_it_shows() {
        use crate::picture::tests::png;
        let data = |filler| Arc::new(PictureData::from_bytes(png(40, 30, filler)).unwrap());
        let mut doc = document("uno\ndos\ntres");
        let first = doc.add_picture(data(1));
        let second = doc.add_picture(data(2));
        assert_ne!(first, second);
        // The same file again is the picture it already has.
        assert_eq!(doc.add_picture(data(1)), first);
        assert_eq!(doc.pictures.len(), 2);
        assert_eq!(doc.picture_data(first), Some(&data(1)));
        assert_eq!(doc.picture_data(PictureId(7)), None);

        // Keeping a picture says nothing yet: no paragraph shows it.
        assert_eq!(doc.pictures_in_use(), []);
        assert_eq!(doc, document("uno\ndos\ntres"));
        // Shown by two paragraphs, it is in use once; in order of
        // appearance.
        let mark = |id| Picture {
            id,
            cols: 4,
            rows: 2,
        };
        for (paragraph, id) in [(2, first), (0, second), (1, first)] {
            let put = doc.picture_insertion(at(paragraph, 0), mark(id));
            apply_all(&mut doc, &put.changes);
        }
        assert_eq!(doc.pictures_in_use(), [second, first]);
        assert!(doc.is_well_formed());

        // Two documents are the same when what they show is the same.
        let mut other = doc.clone();
        assert_eq!(other, doc);
        other.add_picture(data(3));
        assert_eq!(other, doc);
        // A picture one of them does not have makes them different.
        let mut without = doc.clone();
        without.pictures.clear();
        assert_ne!(doc, without);
    }
}
