//! Layout: turning paragraphs into lines on pages.
//!
//! The document only knows paragraphs. Where each line ends and on which
//! page it falls depends on the page setup, so it is computed here and never
//! stored in the document. The layout is also the map between a position in
//! the text and a cell on paper, which the cursor and the mouse both need.
//!
//! Alignment does not change where lines break, only where each line sits
//! between the margins. On a typewriter everything moves by whole cells, so
//! a centered line can be half a cell off center, and a justified line is
//! stretched by putting whole blank cells between its words.
//!
//! A table is drawn with rules that take cells of their own, as it would
//! be on a typewriter:
//!
//! ```text
//! ┌──────────┬──────────┐    the rule above a row takes a row of paper
//! │ a cell   │ another  │    then its text: as many rows as its tallest
//! │ of text  │          │    cell needs
//! ├──────────┼──────────┤
//! │ ...      │ ...      │
//! └──────────┴──────────┘    and one more rule closes the table
//! ```
//!
//! Across, a cell is a blank, its text, a blank and a rule; the table
//! starts with one more rule. The cells of a row are paragraphs that
//! follow each other in the document, and here they are laid side by side.
//! A table row is never cut by the end of a page: if it does not fit in
//! what is left of one, with the rule under it, all of it goes to the next.
//! (That is also what LibreOffice does with the tables Retro Writer saves:
//! see `retro-odf`.)
//!
//! A picture takes whole cells too: a block of rows above the text of its
//! paragraph, which is its caption, set between the margins the way the
//! paragraph is aligned. It is not cut by the end of a page either, and
//! its caption stays under it: if picture and caption do not fit in what
//! is left of a page, both go to the next. (Again what LibreOffice does
//! with the files Retro Writer saves.)

use crate::document::{Alignment, CELL_FRAME, Document, List, TextPosition};
use crate::picture::Picture;

/// How far the text of a list item is pushed in from the left margin, in
/// cells: half an inch. The bullet or the number is drawn in that room and
/// ends one cell before the text, so that the dots of the numbers line up:
///
/// ```text
///    • a bullet        9. the ninth
///                     10. the tenth
/// ```
pub const LIST_INDENT: u16 = 5;

/// One visual line: the characters `start..end` of a paragraph, and where
/// they sit on the row.
///
/// A line that is cut by word wrap includes the spaces at its end. Those
/// spaces may reach past the right margin; they "hang" there unseen, the way
/// they do in Word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub paragraph: usize,
    pub start: usize,
    pub end: usize,
    /// The row of paper the line is on, counted from the top of the first
    /// page as if all the pages were one long roll.
    row: usize,
    /// Blank cells before the first character: what centers the line or
    /// pushes it against the right margin, and for the text of a table
    /// cell, everything to the left of the cell.
    indent: u16,
    /// The column after the last one the line has room in: the right
    /// margin, or the right side of its table cell.
    limit: u16,
    /// On a justified line, where blank cells were added to stretch it.
    /// `(offset, cells)` means that `cells` blank cells follow the character
    /// at paragraph offset `offset`, which is a space between two words.
    /// In order of offset; empty on every other line.
    stretch: Vec<(usize, u16)>,
    /// What is drawn before the first line of a list item: its bullet or
    /// its number. Empty on every other line.
    label: String,
}

impl Line {
    /// The row of paper the line is on, counted from the top of the first
    /// page as if all the pages were one long roll. Lines of cells that
    /// are side by side in a table share their rows.
    pub fn row(&self) -> usize {
        self.row
    }

    /// The column after the last one this line can draw in: the right
    /// margin, or the right side of its table cell. The spaces that hang
    /// at the end of a wrapped line are not shown from there on.
    pub fn end_col(&self) -> u16 {
        self.limit
    }

    /// The bullet or the number to draw before this line: `"•"`, `"12."`.
    /// Empty unless this is the first line of a list item.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The column where the label starts. It ends one cell before the first
    /// character of the line, wherever the alignment of the item puts that:
    /// a centered item has its number right next to it, not at the margin.
    /// LibreOffice does the same.
    pub fn label_col(&self) -> u16 {
        let width = u16::try_from(self.label.chars().count()).unwrap_or(u16::MAX);
        self.indent.saturating_sub(width.saturating_add(1))
    }

    /// The column where the character at paragraph offset `offset` is shown,
    /// counted from the left edge of the text area. Also right for the
    /// position just after the last character of the line.
    pub fn col_of(&self, offset: usize) -> u16 {
        let before = offset.saturating_sub(self.start);
        let added: usize = self
            .stretch
            .iter()
            .take_while(|&&(space, _)| space < offset)
            .map(|&(_, cells)| usize::from(cells))
            .sum();
        let col = usize::from(self.indent) + before + added;
        u16::try_from(col).unwrap_or(u16::MAX)
    }

    /// How many cells the character at `offset` takes on this line: one,
    /// or more when it is a space that was stretched.
    pub fn cells_of(&self, offset: usize) -> u16 {
        let added = self
            .stretch
            .iter()
            .find(|&&(space, _)| space == offset)
            .map_or(0, |&(_, cells)| cells);
        1 + added
    }

    /// The offset in the paragraph of the last position on this line that is
    /// not to the right of column `col`. To the left of the whole line it
    /// is the start of the line.
    pub fn offset_at(&self, col: u16) -> usize {
        (self.start..=self.end)
            .rev()
            .find(|&offset| self.col_of(offset) <= col)
            .unwrap_or(self.start)
    }
}

/// Works out where a line sits on its row: the blank cells before it and,
/// for a justified line, the blank cells added between its words.
///
/// `text` is the line, `start` its offset in the paragraph, `number` its
/// place among the lines of the paragraph (0 for the first) and `is_last`
/// whether it is the last of them.
fn place(
    text: &[char],
    start: usize,
    width: usize,
    alignment: Alignment,
    number: usize,
    is_last: bool,
) -> (u16, Vec<(usize, u16)>) {
    // The spaces at the end of a wrapped line hang in the margin and take no
    // part in aligning it. At the end of a paragraph nothing is wrapped, and
    // the spaces count like any other character. LibreOffice does the same.
    let hanging = if is_last {
        0
    } else {
        text.iter().rev().take_while(|&&c| c == ' ').count()
    };
    let used = text.len() - hanging;
    let free = width.saturating_sub(used);
    // `free` is at most `width`, which came from a `u16`.
    let cells = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);

    match alignment {
        Alignment::Left => (0, Vec::new()),
        Alignment::Right => (cells(free), Vec::new()),
        // When the room cannot be split evenly, the odd cell goes on the
        // left. That is the choice closest to where LibreOffice, which is
        // not held to whole cells, puts the line.
        Alignment::Center => (cells(free.div_ceil(2)), Vec::new()),
        // The last line of a justified paragraph is not stretched.
        Alignment::Justified if is_last => (0, Vec::new()),
        Alignment::Justified => {
            // A gap is the last space of a run of spaces between two words.
            let first_word = text.iter().position(|&c| c != ' ').unwrap_or(used);
            let gaps: Vec<usize> = (first_word + 1..used.saturating_sub(1))
                .filter(|&index| text[index] == ' ' && text[index + 1] != ' ')
                .collect();
            if gaps.is_empty() || free == 0 {
                return (0, Vec::new());
            }
            // Every gap gets the same share. The cells left over go one each
            // to gaps spread evenly along the line, so that the wide gaps do
            // not bunch up at one end. Odd lines count from the other end,
            // so that the wide gaps of consecutive lines do not pile up into
            // a white river down the page either.
            let count = gaps.len();
            let share = free / count;
            let left_over = free % count;
            let stretch = gaps
                .iter()
                .enumerate()
                .map(|(index, &gap)| {
                    let place = if number.is_multiple_of(2) {
                        index
                    } else {
                        count - 1 - index
                    };
                    // True for `left_over` of the places, evenly spaced.
                    let gets_one_more = (place + 1) * left_over / count > place * left_over / count;
                    (start + gap, cells(share + usize::from(gets_one_more)))
                })
                .filter(|&(_, added)| added > 0)
                .collect();
            (0, stretch)
        }
    }
}

/// A cell on paper: a page, and a row and column inside its text area.
///
/// `(row 0, col 0)` is the first cell inside the margins. `col` can be equal
/// to the width of the text area when the position is past a full line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageCell {
    pub page: usize,
    pub row: u16,
    pub col: u16,
}

/// One row of a table, as it lies on paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// Number of the paragraph that is its first cell.
    pub first: usize,
    /// The row of paper with the rule above the cells.
    pub top: usize,
    /// How many rows of paper the text takes: as many as its tallest cell.
    pub height: usize,
    /// For each cell, the column where its text starts and how many
    /// characters fit across it. The rule on its left is two columns
    /// before the text, and the one on its right, one after its room.
    pub cells: Vec<(u16, u16)>,
    /// Whether the rule above is shared with the row before: they are
    /// rows of one table on the same page.
    pub joined: bool,
    /// Whether a rule is drawn under the row, on the row of paper after
    /// its text: it is the last of its table, or the last on its page.
    pub closed: bool,
    /// Whether the row is the first thing on a page other than the first
    /// of the document. (LibreOffice sets such a row half a line higher
    /// than any other; the files written for it make up for that.)
    pub tops_page: bool,
    /// For each cell, the index of its first line and how many it has.
    lines: Vec<(usize, usize)>,
}

impl TableRow {
    /// The columns of the rules that go down the row: the one on the left
    /// of every cell, and the one that closes the last.
    pub fn rule_cols(&self) -> Vec<u16> {
        let last = self.cells.last().map(|&(left, width)| left + width + 1);
        let lefts = self.cells.iter().map(|&(left, _)| left.saturating_sub(2));
        lefts.chain(last).collect()
    }

    /// Which cell a column of the page belongs to: the one it is in, rule
    /// on its left included, or the nearest.
    fn cell_at(&self, col: u16) -> usize {
        self.cells
            .iter()
            .rposition(|&(left, _)| left.saturating_sub(2) <= col)
            .unwrap_or(0)
    }
}

/// A picture, as it lies on paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureBox {
    /// Number of the paragraph it belongs to, whose text is its caption.
    pub paragraph: usize,
    /// The first of the rows of paper it takes.
    pub top: usize,
    /// The column where it starts, counted from the left edge of the
    /// text area.
    pub col: u16,
    /// Which picture it is, and how many cells and rows it takes.
    pub picture: Picture,
}

/// What a row of paper holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnRow {
    /// Nothing: the room left at the end of a page by a table row or a
    /// picture that went to the next one.
    Nothing,
    /// A line of an ordinary paragraph, by its index.
    Line(usize),
    /// A table row, by its index: one of its rules or a row of its text.
    Table(usize),
    /// A row of a picture, by its index.
    Picture(usize),
}

/// The lines of a whole document, in order, and how they fall on pages.
#[derive(Debug, Clone)]
pub struct Layout {
    lines: Vec<Line>,
    /// For each paragraph, the index in `lines` of its first line.
    paragraph_starts: Vec<usize>,
    /// The rows of the tables, top to bottom.
    table_rows: Vec<TableRow>,
    /// The pictures, top to bottom.
    pictures: Vec<PictureBox>,
    /// What each row of paper holds, from the first to the last one used.
    paper: Vec<OnRow>,
    /// Lines that fit on one page.
    rows: u16,
}

impl Layout {
    /// Lays out a document according to its own page setup.
    pub fn new(document: &Document) -> Self {
        let area = document.page.text_area();
        // A text area with no room is treated as one cell, so there is always
        // somewhere to put the text.
        let cols = area.cols.max(1);
        let rows = area.rows.max(1);
        let per_page = usize::from(rows);

        let mut layout = Self {
            lines: Vec::new(),
            paragraph_starts: Vec::new(),
            table_rows: Vec::new(),
            pictures: Vec::new(),
            paper: Vec::new(),
            rows,
        };
        // The number of the last item, while going down a numbered list.
        // Anything that is not an item of one starts the count again.
        let mut item_number = 0;
        // Whether the last thing laid out was a table row, still to close.
        let mut in_table = false;
        let paragraphs = document.paragraphs();
        let mut index = 0;
        while index < paragraphs.len() {
            let paragraph = &paragraphs[index];
            let row = document.row_of(index).filter(|row| row.start == index);
            if let Some(row) = row {
                item_number = 0;
                let widths: Vec<u16> = paragraphs[row.clone()]
                    .iter()
                    .map(|cell| cell.cell().map_or(1, |cell| u16::from(cell.width.max(1))))
                    .collect();
                // The text of each cell starts after a rule and a blank.
                let mut left: u16 = 2;
                let cells: Vec<(u16, u16)> = widths
                    .iter()
                    .map(|&width| {
                        let cell = (left, width);
                        left = left.saturating_add(width + CELL_FRAME);
                        cell
                    })
                    .collect();
                let wrapped: Vec<Vec<(usize, usize)>> = paragraphs[row.clone()]
                    .iter()
                    .zip(&cells)
                    .map(|(cell, &(_, width))| wrap(cell.chars(), usize::from(width)))
                    .collect();
                let height = wrapped.iter().map(Vec::len).max().unwrap_or(1);

                // A row of the same table as the one before shares its
                // rule; any other table row starts with a rule of its own.
                let mut joined = in_table
                    && layout
                        .table_rows
                        .last()
                        .is_some_and(|before| before.cells == cells);
                if in_table && !joined {
                    layout.close_table();
                }
                // A row is not cut by the end of a page. It needs room for
                // its rule, for its text, and for a rule under it: the
                // one that closes the table, or that of the next row. If
                // what is left of this page is less, it starts the next.
                // (One taller than a page has to be cut somewhere.)
                let needed = 1 + height;
                let used = layout.paper.len() % per_page;
                if used > 0 && used + needed + 1 > per_page {
                    if joined {
                        layout.close_table();
                    }
                    let filled = layout.paper.len().next_multiple_of(per_page);
                    layout.paper.resize(filled, OnRow::Nothing);
                }
                // At the top of a page a row has a rule of its own.
                if layout.paper.len().is_multiple_of(per_page) {
                    joined = false;
                }

                let top = layout.paper.len();
                let table_row = layout.table_rows.len();
                layout.paper.resize(top + needed, OnRow::Table(table_row));
                let mut cell_lines = Vec::new();
                for (offset, ranges) in wrapped.into_iter().enumerate() {
                    let cell = &paragraphs[index + offset];
                    let (left, width) = cells[offset];
                    layout.paragraph_starts.push(layout.lines.len());
                    cell_lines.push((layout.lines.len(), ranges.len()));
                    let chars = cell.chars();
                    let last = ranges.len() - 1;
                    for (number, (start, end)) in ranges.into_iter().enumerate() {
                        let (indent, stretch) = place(
                            &chars[start..end],
                            start,
                            usize::from(width),
                            cell.alignment(),
                            number,
                            number == last,
                        );
                        layout.lines.push(Line {
                            paragraph: index + offset,
                            start,
                            end,
                            row: top + 1 + number,
                            indent: left.saturating_add(indent),
                            limit: left.saturating_add(width),
                            stretch,
                            label: String::new(),
                        });
                    }
                }
                layout.table_rows.push(TableRow {
                    first: index,
                    top,
                    height,
                    cells,
                    joined,
                    closed: false,
                    tops_page: top > 0 && top.is_multiple_of(per_page),
                    lines: cell_lines,
                });
                in_table = true;
                index = row.end;
                continue;
            }

            if in_table {
                layout.close_table();
                in_table = false;
            }
            layout.paragraph_starts.push(layout.lines.len());
            let list = paragraph.list();
            item_number = if list == Some(List::Numbers) {
                item_number + 1
            } else {
                0
            };
            // The text of a list item has less room: it starts further in.
            // (On a page too narrow for that, a list looks like plain text.)
            let room = if list.is_some() && cols > LIST_INDENT {
                LIST_INDENT
            } else {
                0
            };
            let width = usize::from(cols - room);
            let chars = paragraph.chars();
            let ranges = wrap(chars, width);

            if let Some(picture) = paragraph.picture() {
                // A picture is not cut by the end of a page, and its
                // caption, all of it, stays under it. If what is left of
                // this page is less than that, they start the next. (If
                // together they are taller than a page, they are cut
                // where the page ends.)
                let height = usize::from(picture.rows);
                let used = layout.paper.len() % per_page;
                if used > 0 && used + height + ranges.len() > per_page {
                    let filled = layout.paper.len().next_multiple_of(per_page);
                    layout.paper.resize(filled, OnRow::Nothing);
                }
                // Set between the margins like a line of its width.
                let free = cols.saturating_sub(u16::from(picture.cols));
                let col = match paragraph.alignment() {
                    Alignment::Left | Alignment::Justified => 0,
                    Alignment::Center => free.div_ceil(2),
                    Alignment::Right => free,
                };
                let top = layout.paper.len();
                let number = layout.pictures.len();
                layout.paper.resize(top + height, OnRow::Picture(number));
                layout.pictures.push(PictureBox {
                    paragraph: index,
                    top,
                    col,
                    picture,
                });
            }
            let last = ranges.len() - 1;
            for (number, (start, end)) in ranges.into_iter().enumerate() {
                let (indent, stretch) = place(
                    &chars[start..end],
                    start,
                    width,
                    paragraph.alignment(),
                    number,
                    number == last,
                );
                let label = match list {
                    Some(List::Bullets) if number == 0 => "•".to_string(),
                    Some(List::Numbers) if number == 0 => format!("{item_number}."),
                    _ => String::new(),
                };
                layout.paper.push(OnRow::Line(layout.lines.len()));
                layout.lines.push(Line {
                    paragraph: index,
                    start,
                    end,
                    row: layout.paper.len() - 1,
                    indent: indent + room,
                    limit: cols,
                    stretch,
                    label,
                });
            }
            index += 1;
        }
        if in_table {
            layout.close_table();
        }
        layout
    }

    /// Puts the rule under the last table row laid out so far. There is
    /// always a row of paper for it on the same page, except after a row
    /// taller than a page: at the very top of a page there is nothing to
    /// close, and the rule is left out rather than drawn alone.
    fn close_table(&mut self) {
        let Some(last) = self.table_rows.len().checked_sub(1) else {
            return;
        };
        if !self.paper.len().is_multiple_of(usize::from(self.rows)) {
            self.table_rows[last].closed = true;
            self.paper.push(OnRow::Table(last));
        }
    }

    /// Every line of the document, top to bottom. The lines of the cells
    /// of a table row come cell by cell, not row of paper by row of paper:
    /// see `Line::row` for where each one is.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The rows of the tables of the document, top to bottom.
    pub fn table_rows(&self) -> &[TableRow] {
        &self.table_rows
    }

    /// The pictures of the document, top to bottom.
    pub fn pictures(&self) -> &[PictureBox] {
        &self.pictures
    }

    /// Lines that fit on one page.
    pub fn lines_per_page(&self) -> u16 {
        self.rows
    }

    /// Number of pages. An empty document still has one.
    pub fn page_count(&self) -> usize {
        self.paper.len().div_ceil(usize::from(self.rows)).max(1)
    }

    /// Index of the line that shows a text position.
    ///
    /// A position exactly at a line break belongs to the start of the lower
    /// line, not to the end of the upper one.
    pub fn line_of(&self, position: TextPosition) -> usize {
        let paragraph = position.paragraph.min(self.paragraph_starts.len() - 1);
        let first = self.paragraph_starts[paragraph];
        let after_last = self
            .paragraph_starts
            .get(paragraph + 1)
            .copied()
            .unwrap_or(self.lines.len());
        // The last line of the paragraph that starts at or before the offset.
        (first..after_last)
            .rev()
            .find(|&index| self.lines[index].start <= position.offset)
            .unwrap_or(first)
    }

    /// The cell on paper where a text position is shown.
    pub fn cell_of(&self, position: TextPosition) -> PageCell {
        let line = &self.lines[self.line_of(position)];
        // Spaces that hang past the right margin, or past the side of a
        // table cell, all show at its edge.
        let col = line.col_of(position.offset).min(line.limit);
        let rows = usize::from(self.rows);
        PageCell {
            page: line.row / rows,
            // Smaller than a `u16` limit: `rows` is a `u16`.
            row: (line.row % rows) as u16,
            col,
        }
    }

    /// The text position on line `line` nearest to column `col`.
    /// A line index past the end means the last line.
    pub fn position_at(&self, line: usize, col: u16) -> TextPosition {
        let index = line.min(self.lines.len() - 1);
        let line = &self.lines[index];
        // On a wrapped line the last position is before its final character:
        // the position after it is the start of the next line.
        let last_offset = if self.ends_paragraph(index) {
            line.end
        } else {
            line.end - 1
        };
        let offset = line.offset_at(col).min(last_offset);
        TextPosition::new(line.paragraph, offset)
    }

    /// Index of the line at a given page, row and column, or the nearest
    /// to there: on a rule of a table or under the text of a short cell,
    /// a line of the cell at that column; on a picture, the first line of
    /// its caption. `None` below the last line of the document.
    pub fn line_at(&self, page: usize, row: u16, col: u16) -> Option<usize> {
        let paper_row = page * usize::from(self.rows) + usize::from(row);
        if row >= self.rows || paper_row >= self.paper.len() {
            return None;
        }
        // In the room left at the end of a page: what is above it.
        (0..=paper_row).rev().find_map(|at| match self.paper[at] {
            OnRow::Nothing => None,
            OnRow::Line(line) => Some(line),
            OnRow::Table(index) => {
                let table_row = &self.table_rows[index];
                let (first, count) = table_row.lines[table_row.cell_at(col)];
                // Above the text is the rule; below it, room or a rule.
                let down = paper_row.saturating_sub(table_row.top + 1);
                Some(first + down.min(count - 1))
            }
            OnRow::Picture(index) => Some(self.paragraph_starts[self.pictures[index].paragraph]),
        })
    }

    /// The line exactly on a row of paper at a column, if there is text
    /// there: not on the rules of a table, nor under a short cell, nor on
    /// a picture.
    fn line_on(&self, paper_row: usize, col: u16) -> Option<usize> {
        match *self.paper.get(paper_row)? {
            OnRow::Nothing | OnRow::Picture(_) => None,
            OnRow::Line(line) => Some(line),
            OnRow::Table(index) => {
                let table_row = &self.table_rows[index];
                let (first, count) = table_row.lines[table_row.cell_at(col)];
                let down = paper_row.checked_sub(table_row.top + 1)?;
                (down < count).then_some(first + down)
            }
        }
    }

    /// The index of the line reached from line `line` by going down `by`
    /// lines (up, when negative) along column `col`: what the arrow keys
    /// do. In a table that is the next line of the same cell and then the
    /// cell below, not the next cell of the row. Stops at the first and at
    /// the last line there is that way.
    pub fn line_moved(&self, line: usize, by: isize, col: u16) -> usize {
        let mut index = line.min(self.lines.len() - 1);
        for _ in 0..by.unsigned_abs() {
            let row = self.lines[index].row;
            let next = if by > 0 {
                (row + 1..self.paper.len()).find_map(|at| self.line_on(at, col))
            } else {
                (0..row).rev().find_map(|at| self.line_on(at, col))
            };
            match next {
                Some(next) => index = next,
                None => break,
            }
        }
        index
    }

    /// Whether a line is the last one of its paragraph.
    fn ends_paragraph(&self, index: usize) -> bool {
        match self.lines.get(index + 1) {
            Some(next) => next.paragraph != self.lines[index].paragraph,
            None => true,
        }
    }
}

/// Splits the characters of a paragraph into lines at most `width` cells wide.
///
/// Returns the `(start, end)` range of each line. Lines break after a space
/// when there is one; a word longer than a whole line is cut. Spaces at a
/// break stay with the upper line even if they do not fit. An empty paragraph
/// gives one empty line.
pub fn wrap(chars: &[char], width: usize) -> Vec<(usize, usize)> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut start = 0;

    loop {
        // Everything left fits: this is the last line.
        if chars.len() - start <= width {
            lines.push((start, chars.len()));
            return lines;
        }

        // `limit` is the first character that does not fit on this line.
        let limit = start + width;
        let end = if chars[limit] == ' ' {
            // The line is exactly full and spaces follow: they hang.
            limit + chars[limit..].iter().take_while(|&&c| c == ' ').count()
        } else if let Some(space) = chars[start..limit].iter().rposition(|&c| c == ' ') {
            // Break after the last space, moving the cut word to the next line.
            start + space + 1
        } else {
            // One word fills the whole line: cut it.
            limit
        };

        lines.push((start, end));
        if end == chars.len() {
            // The paragraph ended in hanging spaces; there is no next line.
            return lines;
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{Margins, PageSetup};

    /// A tiny page: 10 columns wide, 3 lines per page, no margins.
    fn tiny_page() -> PageSetup {
        PageSetup {
            width_in: 1.0,
            height_in: 0.5,
            margins: Margins::uniform(0.0),
        }
    }

    fn layout(text: &str) -> Layout {
        Layout::new(&Document::from_text(tiny_page(), text))
    }

    /// Wraps a string and returns the text of each line.
    fn wrapped(text: &str, width: usize) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        wrap(&chars, width)
            .into_iter()
            .map(|(start, end)| chars[start..end].iter().collect())
            .collect()
    }

    #[test]
    fn an_empty_paragraph_is_one_empty_line() {
        assert_eq!(wrap(&[], 10), vec![(0, 0)]);
    }

    #[test]
    fn text_that_fits_stays_on_one_line() {
        assert_eq!(wrapped("hola mundo", 10), ["hola mundo"]);
    }

    #[test]
    fn lines_break_after_the_last_space_that_fits() {
        assert_eq!(wrapped("aaa bbb ccc", 6), ["aaa ", "bbb ", "ccc"]);
        assert_eq!(
            wrapped("uno dos tres cuatro", 10),
            ["uno dos ", "tres ", "cuatro"]
        );
    }

    #[test]
    fn spaces_at_a_break_hang_past_the_margin() {
        // "aaa bbb" fills the 7 cells; the space after it belongs to that line.
        assert_eq!(wrapped("aaa bbb ccc", 7), ["aaa bbb ", "ccc"]);
        assert_eq!(wrapped("aaa bbb    ccc", 7), ["aaa bbb    ", "ccc"]);
    }

    #[test]
    fn a_word_longer_than_the_line_is_cut() {
        assert_eq!(wrapped("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped("ab cdefghij", 4), ["ab ", "cdef", "ghij"]);
    }

    #[test]
    fn trailing_spaces_do_not_create_an_empty_line() {
        assert_eq!(wrapped("abcd", 4), ["abcd"]);
        assert_eq!(wrapped("abcd  ", 4), ["abcd  "]);
    }

    #[test]
    fn no_character_is_lost_or_repeated() {
        let text = "El  sistema de control   se probó con tres cargas distintas y funcionó.";
        for width in 1..30 {
            assert_eq!(wrapped(text, width).concat(), text, "width {width}");
        }
    }

    #[test]
    fn every_paragraph_starts_on_its_own_line() {
        let layout = layout("uno dos tres\n\ncuatro");
        let lines: Vec<(usize, usize, usize)> = layout
            .lines()
            .iter()
            .map(|l| (l.paragraph, l.start, l.end))
            .collect();
        assert_eq!(lines, [(0, 0, 8), (0, 8, 12), (1, 0, 0), (2, 0, 6)]);
    }

    #[test]
    fn positions_map_to_cells() {
        let layout = layout("uno dos tres\n\ncuatro");
        let cell = |paragraph, offset| {
            let cell = layout.cell_of(TextPosition::new(paragraph, offset));
            (cell.page, cell.row, cell.col)
        };
        assert_eq!(cell(0, 0), (0, 0, 0));
        assert_eq!(cell(0, 7), (0, 0, 7));
        // Offset 8 is the line break: it shows at the start of the second line.
        assert_eq!(cell(0, 8), (0, 1, 0));
        assert_eq!(cell(0, 12), (0, 1, 4));
        assert_eq!(cell(1, 0), (0, 2, 0));
        // The fourth line does not fit on a 3-line page.
        assert_eq!(cell(2, 0), (1, 0, 0));
        assert_eq!(cell(2, 6), (1, 0, 6));
    }

    #[test]
    fn a_position_past_a_full_line_shows_at_the_margin() {
        // Ten characters fill the line; the end of the paragraph is at column 10.
        let layout = layout("abcdefghij");
        assert_eq!(layout.cell_of(TextPosition::new(0, 10)).col, 10);
        // Hanging spaces pile up on that same column.
        let layout = self::layout("abcdefghij   ");
        assert_eq!(layout.cell_of(TextPosition::new(0, 13)).col, 10);
        assert_eq!(layout.lines().len(), 1);
    }

    #[test]
    fn cells_map_back_to_positions() {
        let layout = layout("uno dos tres\n\ncuatro");
        assert_eq!(layout.position_at(0, 4), TextPosition::new(0, 4));
        // Past the end of a wrapped line: before its last character.
        assert_eq!(layout.position_at(0, 99), TextPosition::new(0, 7));
        // Past the end of a paragraph's last line: the end of the paragraph.
        assert_eq!(layout.position_at(1, 99), TextPosition::new(0, 12));
        assert_eq!(layout.position_at(2, 5), TextPosition::new(1, 0));
        assert_eq!(layout.position_at(3, 2), TextPosition::new(2, 2));
        // A line index past the end means the last line.
        assert_eq!(layout.position_at(50, 99), TextPosition::new(2, 6));
    }

    #[test]
    fn positions_and_cells_convert_both_ways() {
        let document = Document::from_text(tiny_page(), "uno dos tres cuatro\n\ncinco seis");
        let layout = Layout::new(&document);
        for (index, paragraph) in document.paragraphs().iter().enumerate() {
            for offset in 0..=paragraph.len() {
                let position = TextPosition::new(index, offset);
                let line = layout.line_of(position);
                let cell = layout.cell_of(position);
                assert_eq!(layout.position_at(line, cell.col), position);
            }
        }
    }

    #[test]
    fn lines_fill_pages_in_order() {
        let layout = layout("1\n2\n3\n4\n5\n6\n7");
        assert_eq!(layout.lines_per_page(), 3);
        assert_eq!(layout.page_count(), 3);
        assert_eq!(layout.line_at(0, 0, 0), Some(0));
        assert_eq!(layout.line_at(1, 2, 9), Some(5));
        assert_eq!(layout.line_at(2, 0, 0), Some(6));
        // No text on the rest of the last page, and no row 3 on any page.
        assert_eq!(layout.line_at(2, 1, 0), None);
        assert_eq!(layout.line_at(0, 3, 0), None);
    }

    #[test]
    fn an_empty_document_has_one_page_and_one_line() {
        let layout = layout("");
        assert_eq!(layout.page_count(), 1);
        assert_eq!(layout.lines().len(), 1);
        assert_eq!(
            layout.cell_of(TextPosition::default()),
            PageCell {
                page: 0,
                row: 0,
                col: 0
            }
        );
    }

    #[test]
    fn letter_pages_hold_54_lines_of_65_columns() {
        let text = vec!["x".repeat(65); 55].join("\n");
        let layout = Layout::new(&Document::from_text(PageSetup::letter(), &text));
        assert_eq!(layout.page_count(), 2);
        assert_eq!(layout.lines().len(), 55);
        assert_eq!(layout.cell_of(TextPosition::new(54, 0)).page, 1);
    }

    // ----- Alignment -----

    use Alignment::{Center, Justified, Left, Right};

    /// The lines of a text laid out on the tiny page (10 columns) with one
    /// alignment for all its paragraphs, drawn the way they would look:
    /// each line as 10 cells or more, `·` for blank cells.
    fn drawn(text: &str, alignment: Alignment) -> Vec<String> {
        let mut document = Document::from_text(tiny_page(), text);
        let last = document.paragraphs().len() - 1;
        for change in document.aligning(0, last, alignment) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        layout
            .lines()
            .iter()
            .map(|line| {
                let chars = document.paragraphs()[line.paragraph].chars();
                let mut row = vec!['·'; 10];
                for (offset, &character) in (line.start..).zip(&chars[line.start..line.end]) {
                    // A space is a blank cell wherever it is, also when it
                    // hangs past the right margin.
                    let col = usize::from(line.col_of(offset));
                    if character != ' ' {
                        if col >= row.len() {
                            row.resize(col + 1, '·');
                        }
                        row[col] = character;
                    }
                }
                row.into_iter().collect()
            })
            .collect()
    }

    #[test]
    fn left_aligned_lines_start_at_the_margin() {
        assert_eq!(drawn("uno dos tres", Left), ["uno·dos···", "tres······"]);
    }

    #[test]
    fn right_aligned_lines_end_at_the_margin() {
        assert_eq!(drawn("uno dos tres", Right), ["···uno·dos", "······tres"]);
        // An empty paragraph puts the cursor at the right edge.
        let mut document = Document::from_text(tiny_page(), "");
        for change in document.aligning(0, 0, Right) {
            document.apply(change);
        }
        let cell = Layout::new(&document).cell_of(TextPosition::new(0, 0));
        assert_eq!(cell.col, 10);
    }

    #[test]
    fn centered_lines_have_the_same_room_on_both_sides() {
        assert_eq!(drawn("uno dos tres", Center), ["··uno·dos·", "···tres···"]);
        // An odd cell of room goes on the left.
        assert_eq!(drawn("abc", Center), ["····abc···"]);
        assert_eq!(drawn("abcd", Center), ["···abcd···"]);
    }

    #[test]
    fn justified_lines_are_stretched_from_margin_to_margin_except_the_last() {
        assert_eq!(
            drawn("uno dos tres cuatro", Justified),
            ["uno····dos", "tres······", "cuatro····"]
        );
    }

    #[test]
    fn the_cells_left_over_alternate_between_the_right_and_the_left_gaps() {
        // Each of the first two lines takes 7 of the 10 cells and has two
        // gaps, so there are 3 cells to share: one gap gets 2 and the other
        // 1. The bigger share goes to the right gap on the first line and
        // to the left gap on the second.
        assert_eq!(
            drawn("a bb cc ddd e f ggg", Justified),
            ["a··bb···cc", "ddd···e··f", "ggg·······"]
        );
    }

    #[test]
    fn the_cells_left_over_are_spread_along_the_line() {
        // A wider page for this one: 30 columns.
        let page = PageSetup {
            width_in: 3.0,
            height_in: 0.5,
            margins: Margins::uniform(0.0),
        };
        // Six gaps and 20 cells of text: 10 to share. Every gap gets one
        // more cell, and four of them a second one: not four in a row at
        // one end, but spread along the line.
        let mut document =
            Document::from_text(page, "a b c d e f gggggggg hhhhhhhhhhhhhhhhhhhhhhhhhhhh");
        for change in document.aligning(0, 0, Justified) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        let line = &layout.lines()[0];
        let widths: Vec<u16> = [1, 3, 5, 7, 9, 11]
            .iter()
            .map(|&space| line.cells_of(space))
            .collect();
        assert_eq!(widths, [2, 3, 3, 2, 3, 3]);
        // The last letter of the line is in the last column.
        assert_eq!(line.col_of(19), 29);
    }

    #[test]
    fn spaces_at_a_wrap_hang_but_spaces_at_the_end_of_a_paragraph_count() {
        // The space after "dos" hangs: the line is as wide as "uno dos".
        assert_eq!(drawn("uno dos tres", Right)[0], "···uno·dos");
        // Two spaces typed at the very end push the text two cells left.
        assert_eq!(drawn("uno  ", Right), ["·····uno··"]);
        assert_eq!(drawn("uno  ", Center), ["···uno····"]);
        // Spaces at the start of a paragraph are never stretched.
        assert_eq!(drawn("  a b ccccc d", Justified)[0], "··a······b");
    }

    #[test]
    fn a_line_with_one_word_cannot_be_stretched() {
        assert_eq!(
            drawn("abcdefg hijklmnop", Justified),
            ["abcdefg···", "hijklmnop·"]
        );
    }

    #[test]
    fn cells_and_positions_follow_the_alignment_both_ways() {
        let mut document = Document::from_text(tiny_page(), "uno dos tres");
        for change in document.aligning(0, 0, Right) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        // "···uno·dos" and "······tres".
        assert_eq!(layout.cell_of(TextPosition::new(0, 0)).col, 3);
        assert_eq!(layout.cell_of(TextPosition::new(0, 6)).col, 9);
        assert_eq!(layout.cell_of(TextPosition::new(0, 8)).col, 6);
        assert_eq!(layout.cell_of(TextPosition::new(0, 12)).col, 10);
        // From a column back to the text: the blank cells before a line
        // count as its start.
        assert_eq!(layout.position_at(0, 0), TextPosition::new(0, 0));
        assert_eq!(layout.position_at(0, 4), TextPosition::new(0, 1));
        assert_eq!(layout.position_at(1, 2), TextPosition::new(0, 8));
        assert_eq!(layout.position_at(1, 7), TextPosition::new(0, 9));
        assert_eq!(layout.position_at(1, 10), TextPosition::new(0, 12));
    }

    #[test]
    fn a_stretched_space_takes_several_cells() {
        let mut document = Document::from_text(tiny_page(), "uno dos tres");
        for change in document.aligning(0, 0, Justified) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        let line = &layout.lines()[0];
        // "uno····dos": the space is at offset 3 and takes 4 cells.
        assert_eq!(
            (line.cells_of(2), line.cells_of(3), line.cells_of(4)),
            (1, 4, 1)
        );
        assert_eq!((line.col_of(3), line.col_of(4)), (3, 7));
        // A click on any of its cells lands on the space.
        for col in 3..7 {
            assert_eq!(layout.position_at(0, col), TextPosition::new(0, 3));
        }
        assert_eq!(layout.position_at(0, 7), TextPosition::new(0, 4));
    }

    #[test]
    fn alignment_does_not_change_where_lines_break() {
        let text = "En un lugar de la Mancha de cuyo nombre no quiero acordarme";
        let breaks = |alignment| {
            let mut document = Document::from_text(tiny_page(), text);
            for change in document.aligning(0, 0, alignment) {
                document.apply(change);
            }
            Layout::new(&document)
                .lines()
                .iter()
                .map(|line| (line.start, line.end))
                .collect::<Vec<_>>()
        };
        for alignment in [Center, Right, Justified] {
            assert_eq!(breaks(alignment), breaks(Left));
        }
    }

    // ----- Lists -----

    /// A page 20 columns wide: room for the indent of a list and some text.
    fn narrow_page() -> PageSetup {
        PageSetup {
            width_in: 2.0,
            height_in: 1.0,
            margins: Margins::uniform(0.0),
        }
    }

    /// A document on the narrow page where each paragraph is an item of the
    /// list its letter says: `b` bullets, `n` numbers, `-` none.
    fn listed(text: &str, kinds: &str) -> Document {
        let mut document = Document::from_text(narrow_page(), text);
        for (index, kind) in kinds.chars().enumerate() {
            let list = match kind {
                'b' => Some(List::Bullets),
                'n' => Some(List::Numbers),
                _ => None,
            };
            for change in document.listing(index, index, list) {
                document.apply(change);
            }
        }
        document
    }

    /// Each line as it would be drawn on the narrow page: its label and its
    /// text in their columns, `·` for blank cells.
    fn drawn_list(document: &Document) -> Vec<String> {
        Layout::new(document)
            .lines()
            .iter()
            .map(|line| {
                let chars = document.paragraphs()[line.paragraph].chars();
                let mut row = vec!['·'; 20];
                for (col, character) in (usize::from(line.label_col())..).zip(line.label().chars())
                {
                    row[col] = character;
                }
                for (offset, &character) in (line.start..).zip(&chars[line.start..line.end]) {
                    let col = usize::from(line.col_of(offset));
                    if character != ' ' && col < row.len() {
                        row[col] = character;
                    }
                }
                row.into_iter().collect()
            })
            .collect()
    }

    #[test]
    fn a_list_item_is_pushed_in_and_starts_with_its_bullet() {
        let document = listed("uno\ndos tres cuatro cinco seis", "bb");
        assert_eq!(
            drawn_list(&document),
            [
                "···•·uno············",
                "···•·dos·tres·cuatro",
                // The second line of an item starts under its text, and has
                // no bullet.
                "·····cinco·seis·····",
            ]
        );
    }

    #[test]
    fn numbered_items_count_up_with_their_dots_in_one_column() {
        let text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj";
        let lines = drawn_list(&listed(text, "nnnnnnnnnn"));
        assert_eq!(lines[0], "··1.·a··············");
        assert_eq!(lines[8], "··9.·i··············");
        assert_eq!(lines[9], "·10.·j··············");
    }

    #[test]
    fn the_count_starts_again_after_anything_that_is_not_a_numbered_item() {
        let lines = drawn_list(&listed("a\nb\nc\nd\ne\nf\n\ng", "nn-nbn-n"));
        let labels: Vec<String> = lines
            .iter()
            .map(|line| line.chars().take(5).collect())
            .collect();
        assert_eq!(
            labels,
            [
                "··1.·",
                "··2.·",
                "c····",
                "··1.·",
                "···•·",
                "··1.·",
                "·····",
                "··1.·"
            ]
        );
    }

    #[test]
    fn the_cursor_of_a_list_item_starts_where_its_text_does() {
        let document = listed("uno\n\ndos", "bn-");
        let layout = Layout::new(&document);
        assert_eq!(layout.cell_of(TextPosition::new(0, 0)).col, 5);
        assert_eq!(layout.cell_of(TextPosition::new(0, 3)).col, 8);
        // An empty item too.
        assert_eq!(layout.cell_of(TextPosition::new(1, 0)).col, 5);
        assert_eq!(layout.cell_of(TextPosition::new(2, 0)).col, 0);
        // A click on the bullet, or to the left of it, is the start of the text.
        assert_eq!(layout.position_at(0, 3), TextPosition::new(0, 0));
        assert_eq!(layout.position_at(0, 6), TextPosition::new(0, 1));
    }

    #[test]
    fn a_list_item_is_aligned_inside_its_own_room() {
        let mut document = listed("uno\ndos", "bb");
        for (index, alignment) in [(0, Right), (1, Center)] {
            for change in document.aligning(index, index, alignment) {
                document.apply(change);
            }
        }
        // 15 cells of room after the indent: "uno" ends at the right
        // margin, "dos" has 6 cells on each side. The bullet goes with
        // the text.
        assert_eq!(
            drawn_list(&document),
            ["···············•·uno", "·········•·dos······"]
        );
    }

    #[test]
    fn a_page_too_narrow_for_the_indent_shows_a_list_as_plain_text() {
        // The tiny page has 10 columns, twice the indent; one of 5 has none
        // to spare.
        let page = PageSetup {
            width_in: 0.5,
            height_in: 0.5,
            margins: Margins::uniform(0.0),
        };
        let mut document = Document::from_text(page, "uno");
        for change in document.listing(0, 0, Some(List::Bullets)) {
            document.apply(change);
        }
        assert_eq!(
            Layout::new(&document).cell_of(TextPosition::new(0, 0)).col,
            0
        );
    }

    // ----- Tables -----

    /// A page 21 columns wide: room for two cells of 7 characters with
    /// their rules. `lines` rows to a page, no margins.
    fn table_page(lines: u16) -> PageSetup {
        PageSetup {
            width_in: 2.1,
            height_in: f32::from(lines) / 6.0,
            margins: Margins::uniform(0.0),
        }
    }

    /// A document that is the paragraphs of `before`, then a table with
    /// two columns and a row for every pair of `cells`, then `after`.
    fn with_table(page: PageSetup, before: &str, cells: &[&str], after: &str) -> Document {
        let mut document = Document::from_text(page, &format!("{before}\n{after}"));
        let first = before.split('\n').count();
        let widths = crate::document::even_widths(2, page.text_area().cols).unwrap();
        let table = document.table_insertion(TextPosition::new(first, 0), &widths, cells.len() / 2);
        for change in table.changes {
            document.apply(change);
        }
        for (index, text) in cells.iter().enumerate() {
            for (offset, character) in text.chars().enumerate() {
                document.insert_char(TextPosition::new(first + index, offset), character);
            }
        }
        assert!(document.is_well_formed());
        document
    }

    /// The row of paper of every line, in the order of the lines.
    fn rows(layout: &Layout) -> Vec<usize> {
        layout.lines().iter().map(Line::row).collect()
    }

    #[test]
    fn the_cells_of_a_row_are_laid_side_by_side() {
        let cells = ["a", "b b b b b", "c", "d"];
        let document = with_table(table_page(12), "uno", &cells, "fin");
        let layout = Layout::new(&document);
        // "uno"; a rule; the first row, as tall as its tallest cell; a
        // rule; the second row; the rule that closes the table; "fin".
        //   uno
        //   ┌─────────┬─────────┐
        //   │ a       │ b b b b │
        //   │         │ b       │
        //   ├─────────┼─────────┤
        //   │ c       │ d       │
        //   └─────────┴─────────┘
        //   fin
        assert_eq!(rows(&layout), [0, 2, 2, 3, 5, 5, 7]);
        assert_eq!(layout.page_count(), 1);
        let table = layout.table_rows();
        assert_eq!(table.len(), 2);
        assert_eq!((table[0].first, table[0].top, table[0].height), (1, 1, 2));
        assert_eq!(table[0].cells, [(2, 7), (12, 7)]);
        assert_eq!(table[0].rule_cols(), [0, 10, 20]);
        assert_eq!((table[0].joined, table[0].closed), (false, false));
        assert_eq!((table[1].first, table[1].top, table[1].height), (3, 4, 1));
        assert_eq!((table[1].joined, table[1].closed), (true, true));

        // Where the text of each cell is shown.
        let cell = |paragraph, offset| {
            let cell = layout.cell_of(TextPosition::new(paragraph, offset));
            (cell.row, cell.col)
        };
        assert_eq!(cell(0, 0), (0, 0));
        assert_eq!(cell(1, 0), (2, 2));
        assert_eq!(cell(1, 1), (2, 3));
        assert_eq!(cell(2, 0), (2, 12));
        // "b b b b " fills the cell, its last space hanging; "b" wraps.
        assert_eq!(cell(2, 8), (3, 12));
        assert_eq!(cell(3, 0), (5, 2));
        assert_eq!(cell(4, 1), (5, 13));
        assert_eq!(cell(5, 0), (7, 0));
        // And back: every position is found from its cell on paper.
        for (index, paragraph) in document.paragraphs().iter().enumerate() {
            for offset in 0..=paragraph.len() {
                let position = TextPosition::new(index, offset);
                let line = layout.line_of(position);
                let col = layout.cell_of(position).col;
                assert_eq!(layout.position_at(line, col), position);
            }
        }
    }

    #[test]
    fn text_is_aligned_inside_its_cell() {
        let mut document = with_table(table_page(12), "", &["x", "yy"], "");
        for (cell, alignment) in [(1, Alignment::Right), (2, Alignment::Center)] {
            for change in document.aligning(cell, cell, alignment) {
                document.apply(change);
            }
        }
        let layout = Layout::new(&document);
        // 7 characters of room from column 2, and from column 12.
        assert_eq!(layout.cell_of(TextPosition::new(1, 0)).col, 8);
        assert_eq!(layout.cell_of(TextPosition::new(2, 0)).col, 15);
    }

    #[test]
    fn up_and_down_follow_the_column_through_a_table() {
        let cells = ["a", "b b b b b", "c", "d"];
        let document = with_table(table_page(12), "uno", &cells, "fin");
        let layout = Layout::new(&document);
        // Lines: 0 uno, 1 a, 2 and 3 b, 4 c, 5 d, 6 fin.
        // Down the first column: a has one line, so from it comes c.
        assert_eq!(layout.line_moved(0, 1, 3), 1);
        assert_eq!(layout.line_moved(1, 1, 3), 4);
        assert_eq!(layout.line_moved(4, 1, 3), 6);
        assert_eq!(layout.line_moved(0, 3, 3), 6);
        // Down the second: both lines of b, then d.
        assert_eq!(layout.line_moved(0, 1, 14), 2);
        assert_eq!(layout.line_moved(2, 1, 14), 3);
        assert_eq!(layout.line_moved(3, 1, 14), 5);
        // And up again.
        assert_eq!(layout.line_moved(6, -1, 14), 5);
        assert_eq!(layout.line_moved(5, -1, 14), 3);
        assert_eq!(layout.line_moved(6, -4, 14), 0);
        assert_eq!(layout.line_moved(4, -1, 0), 1);
        // On the rule between two cells, the cell on the right.
        assert_eq!(layout.line_moved(0, 1, 10), 2);
        assert_eq!(layout.line_moved(0, 1, 9), 1);
        // At the ends there is nowhere further to go.
        assert_eq!(layout.line_moved(0, -1, 0), 0);
        assert_eq!(layout.line_moved(6, 5, 0), 6);

        // A click finds the cell: on its text, on the rule above it,
        // under it when it is shorter than its row, and on its blanks.
        assert_eq!(layout.line_at(0, 2, 2), Some(1));
        assert_eq!(layout.line_at(0, 1, 5), Some(1));
        assert_eq!(layout.line_at(0, 3, 5), Some(1));
        assert_eq!(layout.line_at(0, 3, 13), Some(3));
        assert_eq!(layout.line_at(0, 2, 11), Some(2));
        assert_eq!(layout.line_at(0, 4, 13), Some(5));
        assert_eq!(layout.line_at(0, 5, 0), Some(4));
        // On the rule that closes the table, the last row.
        assert_eq!(layout.line_at(0, 6, 20), Some(5));
        assert_eq!(layout.line_at(0, 7, 20), Some(6));
        assert_eq!(layout.line_at(0, 8, 0), None);
    }

    #[test]
    fn a_table_row_is_not_cut_by_the_end_of_a_page() {
        // Six rows to a page. Three lines, a row of one line (rule and
        // text), and a row of two that needs four rows of paper: its
        // rule, its text and the rule under it. There is one left. It
        // goes to the next page whole, and the rule that closes the first
        // part of the table takes the row left over.
        let cells = ["a", "b", "c c c c c", "d"];
        let document = with_table(table_page(6), "1\n2\n3", &cells, "fin");
        let layout = Layout::new(&document);
        assert_eq!(rows(&layout), [0, 1, 2, 4, 4, 7, 8, 7, 10]);
        assert_eq!(layout.page_count(), 2);
        let table = layout.table_rows();
        assert_eq!(
            (table[0].top, table[0].joined, table[0].closed),
            (3, false, true)
        );
        assert_eq!(
            (table[1].top, table[1].joined, table[1].closed),
            (6, false, true)
        );
        assert_eq!((table[0].tops_page, table[1].tops_page), (false, true));
        let cell = layout.cell_of(TextPosition::new(5, 0));
        assert_eq!((cell.page, cell.row, cell.col), (1, 1, 2));
        // The closing rule on the first page belongs to the row above it.
        assert_eq!(layout.line_at(0, 5, 3), Some(3));

        // A row needs room for the rule under it too: with its text on the
        // last row of the page there would be none, so it goes to the next
        // page, and the row after it shares its rule as always.
        let cells = ["a", "b", "c", "d"];
        let document = with_table(table_page(6), "1\n2\n3\n4", &cells, "fin");
        let layout = Layout::new(&document);
        assert_eq!(rows(&layout), [0, 1, 2, 3, 7, 7, 9, 9, 11]);
        let table = layout.table_rows();
        assert_eq!(
            (table[0].top, table[0].joined, table[0].closed),
            (6, false, false)
        );
        assert_eq!(
            (table[1].top, table[1].joined, table[1].closed),
            (8, true, true)
        );
        // A click in the room left on the first page finds what is above.
        assert_eq!(layout.line_at(0, 5, 0), Some(3));

        // With exactly that room, it stays: text on the row before the
        // last, and the closing rule on the last.
        let document = with_table(table_page(6), "1\n2\n3", &["a", "b"], "fin");
        let layout = Layout::new(&document);
        assert_eq!(rows(&layout), [0, 1, 2, 4, 4, 6]);
        assert!(layout.table_rows()[0].closed);
        assert_eq!(layout.page_count(), 2);

        // A table at the top of the first page is not at the top of a
        // later one.
        let document = with_table(table_page(6), "", &["a", "b"], "fin");
        let layout = Layout::new(&document);
        assert_eq!(rows(&layout), [0, 2, 2, 4]);
        assert!(!layout.table_rows()[0].tops_page);

        // A row taller than a page has to be cut: it starts a page and
        // runs on to the next.
        let tall = "x x x x x x x x x x x x x x x x x x x x";
        let document = with_table(table_page(6), "1", &[tall, "b"], "fin");
        let layout = Layout::new(&document);
        let table = &layout.table_rows()[0];
        assert_eq!((table.top, table.height, table.tops_page), (6, 5, true));
        assert_eq!(layout.page_count(), 3);
    }

    #[test]
    fn rows_of_another_shape_are_another_table() {
        let mut document = with_table(table_page(12), "", &["a", "b"], "");
        // One wide cell right under the two.
        let under = TextPosition::new(3, 0);
        for change in document.table_insertion(under, &[17], 1).changes {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        let table = layout.table_rows();
        assert_eq!(
            (table[0].top, table[0].joined, table[0].closed),
            (1, false, true)
        );
        assert_eq!(
            (table[1].top, table[1].joined, table[1].closed),
            (4, false, true)
        );
        assert_eq!(table[1].rule_cols(), [0, 20]);
        assert_eq!(rows(&layout), [0, 2, 2, 5, 7]);
    }

    #[test]
    fn a_cell_that_is_not_in_a_whole_row_is_laid_out_as_a_paragraph() {
        // No edit leaves one behind, but a layout must never fail.
        let whole = with_table(table_page(12), "uno", &["a", "b"], "fin");
        let mut paragraphs = whole.paragraphs().to_vec();
        paragraphs.remove(2);
        let document = Document::from_paragraphs(whole.page, paragraphs);
        assert!(!document.is_well_formed());
        let layout = Layout::new(&document);
        assert!(layout.table_rows().is_empty());
        assert_eq!(rows(&layout), [0, 1, 2]);
        assert_eq!(layout.cell_of(TextPosition::new(1, 0)).col, 0);
    }

    #[test]
    fn a_table_starts_the_count_of_a_numbered_list_again() {
        let mut document = with_table(table_page(12), "uno", &["a", "b"], "dos");
        for change in document.listing(0, 3, Some(List::Numbers)) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        let labels: Vec<&str> = layout.lines().iter().map(Line::label).collect();
        assert_eq!(labels, ["1.", "", "", "1."]);
    }

    // ----- Pictures -----

    /// The paragraphs of `text`, where the paragraph numbered `index` has
    /// a picture of `cols` by `rows` cells above it.
    fn with_picture(page: PageSetup, text: &str, index: usize, size: (u8, u8)) -> Document {
        let mut document = Document::from_text(page, text);
        let picture = Picture {
            id: crate::picture::PictureId(1),
            cols: size.0,
            rows: size.1,
        };
        let change = crate::document::Change::Restyle {
            paragraph: index,
            from: document.paragraphs()[index].style(),
            to: crate::document::ParagraphStyle {
                picture: Some(picture),
                ..document.paragraphs()[index].style()
            },
        };
        document.apply(change);
        assert!(document.is_well_formed());
        document
    }

    #[test]
    fn a_picture_takes_rows_of_its_own_above_its_caption() {
        let document = with_picture(table_page(12), "uno\npie\ntres", 1, (6, 4));
        let layout = Layout::new(&document);
        // The picture is under "uno", and its caption right under it.
        assert_eq!(rows(&layout), [0, 5, 6]);
        let [picture] = layout.pictures() else {
            panic!("one picture expected");
        };
        assert_eq!((picture.paragraph, picture.top, picture.col), (1, 1, 0));
        assert_eq!((picture.picture.cols, picture.picture.rows), (6, 4));
        assert_eq!(layout.page_count(), 1);
        // The cursor of the caption is in the caption.
        let caption = layout.cell_of(TextPosition::new(1, 1));
        assert_eq!((caption.page, caption.row, caption.col), (0, 5, 1));
        // An empty caption still has its line under the picture.
        let document = with_picture(table_page(12), "uno\n\ntres", 1, (6, 4));
        assert_eq!(rows(&Layout::new(&document)), [0, 5, 6]);
    }

    #[test]
    fn a_picture_sits_where_the_alignment_of_its_paragraph_puts_it() {
        // 21 columns to the page, and a picture 6 across: 15 are free.
        let col_when = |alignment: Alignment| {
            let mut document = with_picture(table_page(12), "pie", 0, (6, 2));
            for change in document.aligning(0, 0, alignment) {
                document.apply(change);
            }
            let layout = Layout::new(&document);
            (layout.pictures()[0].col, layout.lines()[0].col_of(0))
        };
        assert_eq!(col_when(Left), (0, 0));
        assert_eq!(col_when(Justified), (0, 0));
        // The odd cell goes on the left, as with a line of text.
        assert_eq!(col_when(Center), (8, 9));
        assert_eq!(col_when(Right), (15, 18));
        // One wider than the page starts at the margin all the same.
        let mut document = with_picture(table_page(12), "pie", 0, (30, 2));
        for change in document.aligning(0, 0, Right) {
            document.apply(change);
        }
        assert_eq!(Layout::new(&document).pictures()[0].col, 0);
    }

    #[test]
    fn a_picture_is_not_cut_by_the_end_of_a_page() {
        // Pages of 6 rows. After one line, a picture of 4 rows and its
        // caption just fit.
        let document = with_picture(table_page(6), "1\npie\nfin", 1, (6, 4));
        let layout = Layout::new(&document);
        assert_eq!(
            (layout.pictures()[0].top, rows(&layout)),
            (1, vec![0, 5, 6])
        );
        assert_eq!(layout.page_count(), 2);
        // After two lines they do not: picture and caption start the next
        // page, and the rest of this one is left empty.
        let document = with_picture(table_page(6), "1\n2\npie\nfin", 2, (6, 4));
        let layout = Layout::new(&document);
        assert_eq!(layout.pictures()[0].top, 6);
        assert_eq!(rows(&layout), [0, 1, 10, 11]);
        assert_eq!(layout.page_count(), 2);
        // All of the caption stays with the picture, not only its first
        // line: with one of two lines, the same picture after one line
        // of text does not fit any more.
        let long = "un pie de dos renglones largo";
        let text = format!("1\n{long}\nfin");
        let document = with_picture(table_page(6), &text, 1, (6, 4));
        let layout = Layout::new(&document);
        assert_eq!(layout.pictures()[0].top, 6);
        assert_eq!(rows(&layout), [0, 10, 11, 12]);
        // Picture and caption taller than a page start one, and are cut
        // where it ends: the caption goes on, on the next.
        let document = with_picture(table_page(6), &format!("1\n{long}"), 1, (6, 5));
        let layout = Layout::new(&document);
        assert_eq!(layout.pictures()[0].top, 6);
        assert_eq!(rows(&layout), [0, 11, 12]);
        // A click in the room left empty finds the text above it.
        let document = with_picture(table_page(6), "1\n2\npie\nfin", 2, (6, 4));
        let layout = Layout::new(&document);
        assert_eq!(layout.line_at(0, 4, 3), Some(1));
        // At the very top of a page nothing is left empty.
        let document = with_picture(table_page(6), "pie", 0, (6, 4));
        assert_eq!(Layout::new(&document).pictures()[0].top, 0);
        // One taller than a page has to be cut: it starts a page and
        // runs on to the next.
        let document = with_picture(table_page(6), "1\npie", 1, (6, 8));
        let layout = Layout::new(&document);
        assert_eq!((layout.pictures()[0].top, rows(&layout)), (6, vec![0, 14]));
        assert_eq!(layout.page_count(), 3);
    }

    #[test]
    fn the_cursor_passes_over_a_picture_and_a_click_on_it_finds_its_caption() {
        let document = with_picture(table_page(12), "uno\npie\ntres", 1, (6, 4));
        let layout = Layout::new(&document);
        // Down from the line above goes to the caption, and back up.
        assert_eq!(layout.line_moved(0, 1, 2), 1);
        assert_eq!(layout.line_moved(1, -1, 2), 0);
        assert_eq!(layout.line_moved(0, 2, 2), 2);
        // A click anywhere on the picture, even beside it, is a click on
        // the first line of its caption.
        for (row, col) in [(1, 0), (3, 4), (4, 20)] {
            assert_eq!(layout.line_at(0, row, col), Some(1));
        }
        assert_eq!(layout.line_at(0, 0, 0), Some(0));
        assert_eq!(layout.line_at(0, 6, 0), Some(2));
    }

    #[test]
    fn a_picture_starts_the_count_of_a_numbered_list_again() {
        let mut document = with_picture(table_page(12), "uno\npie\ndos", 1, (6, 2));
        for change in document.listing(0, 2, Some(List::Numbers)) {
            document.apply(change);
        }
        let layout = Layout::new(&document);
        let labels: Vec<&str> = layout.lines().iter().map(Line::label).collect();
        assert_eq!(labels, ["1.", "", "1."]);
    }
}
