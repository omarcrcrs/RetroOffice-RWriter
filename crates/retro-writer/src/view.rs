//! Drawing. Everything on screen is computed from `App`; nothing in this file
//! changes the state. Same state and same terminal size give the same screen,
//! which is what lets the tests at the bottom check the picture as text.

use std::collections::HashMap;
use std::ops::Range;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use retro_core::document::{Alignment, Format, TextPosition};
use retro_core::layout::{PageCell, PictureBox};
use retro_core::page::PageSetup;

use crate::app::{ADD_WORD, ADD_WORD_KEY, App, Mode, Prompt};
use crate::graphics;
use crate::ribbon::{self, Strip, Tab};

/// Empty desk shown to the left and right of the sheets, in cells.
const DESK_GAP_COLS: u16 = 2;
/// Empty desk shown above the first sheet.
const DESK_GAP_ROWS: u16 = 1;
/// Rows between one sheet and the next: the shadow of the upper sheet, then
/// one row of desk.
const PAGE_GAP_ROWS: u16 = 2;
/// Rows of the ribbon: the buttons, and under them the key of each one.
const RIBBON_ROWS: u16 = 2;
/// A terminal with fewer rows than this shows no ribbon: on a small window
/// the rows are worth more as page.
const RIBBON_MIN_HEIGHT: u16 = 16;

// The palette: dark blues around the paper, and one bright blue for what is
// switched on. Colors are 24-bit so they look the same under any terminal
// theme. To change how the program looks, change these lines.
/// The ink color as plain numbers, for code that needs to tell the terminal.
pub const INK_RGB: (u8, u8, u8) = (34, 34, 34);
const INK: Color = Color::Rgb(INK_RGB.0, INK_RGB.1, INK_RGB.2);
/// The color of the paper, which shows through a picture where it is
/// transparent.
pub const PAPER_RGB: [u8; 3] = [250, 247, 240];
/// The color of the part of its room that a picture does not fill: the
/// cells of the screen are not the shape of the cells of the paper, and a
/// picture is drawn in its true shape. A little darker than the paper.
pub const MAT_RGB: [u8; 3] = [243, 240, 232];
const PAPER: Color = Color::Rgb(PAPER_RGB[0], PAPER_RGB[1], PAPER_RGB[2]);
const DESK: Color = Color::Rgb(10, 18, 36);
const SHADOW: Color = Color::Rgb(5, 9, 18);
const GUIDE: Color = Color::Rgb(176, 170, 158);
/// The rules of a table: ink, but lighter than the text they frame.
const TABLE_RULE: Color = Color::Rgb(120, 114, 104);
/// The title bar and the status bar.
const BAR: Color = Color::Rgb(14, 26, 51);
const BAR_TEXT: Color = Color::Rgb(201, 214, 242);
/// The ribbon, one step lighter than the bars.
const PANEL: Color = Color::Rgb(22, 35, 63);
const PANEL_TEXT: Color = Color::Rgb(227, 234, 248);
/// Text that comes second: the keys under the buttons, the tab that is not
/// open, what the keys in the status bar do.
const SOFT: Color = Color::Rgb(143, 168, 216);
/// Buttons that have nothing to act on right now.
const FAINT: Color = Color::Rgb(111, 132, 179);
/// The lines between the groups of the ribbon.
const RULE: Color = Color::Rgb(58, 77, 117);
/// The one bright color: the open tab and the buttons that are on.
const ACCENT: Color = Color::Rgb(47, 111, 235);
/// Text on the bright color, and the words that must stand out.
const BRIGHT: Color = Color::Rgb(255, 255, 255);
/// The part of the ruler over the text area.
const RULER: Color = Color::Rgb(29, 45, 80);
const RULER_MARGIN_TEXT: Color = Color::Rgb(128, 148, 191);
/// The cursor's column on the ruler.
const MARKER: Color = Color::Rgb(96, 165, 250);
// The colors of the modes, for the badge in the status bar.
const AMBER: Color = Color::Rgb(255, 180, 84);
const GREEN: Color = Color::Rgb(152, 195, 121);
const BLUE: Color = Color::Rgb(97, 175, 239);
/// The background of selected text: the blue of Visual mode, on paper.
/// The line under a word the spell checker does not know.
const WRONG: Color = Color::Rgb(214, 48, 49);
pub const SELECTION_RGB: [u8; 3] = [176, 208, 245];
const SELECTION: Color = Color::Rgb(SELECTION_RGB[0], SELECTION_RGB[1], SELECTION_RGB[2]);
const ERROR: Color = Color::Rgb(255, 128, 118);

/// Where each part of the interface sits on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    /// The top row: the program's name, the tabs of the ribbon, the file.
    pub title: Rect,
    /// The buttons of the open tab. Empty on a terminal too short for it.
    pub ribbon: Rect,
    pub ruler: Rect,
    /// The area where the desk and the sheets are drawn.
    pub canvas: Rect,
    pub status: Rect,
}

/// Splits the terminal into title bar, ribbon, ruler, canvas and status bar.
pub fn screen(area: Rect) -> Screen {
    let ribbon_rows = if area.height >= RIBBON_MIN_HEIGHT {
        RIBBON_ROWS
    } else {
        0
    };
    let [title, ribbon, ruler, canvas, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(ribbon_rows),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);
    Screen {
        title,
        ribbon,
        ruler,
        canvas,
        status,
    }
}

/// What is drawn at a cell of the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// A cell of a sheet. `col` and `row` count from the sheet's top-left corner.
    Sheet { page: usize, col: u16, row: u16 },
    /// The shadow a sheet casts on the desk.
    Shadow,
    /// The desk around the sheets.
    Desk,
}

/// The mapping between cells on paper and cells on screen.
///
/// The sheets lie one below the other on a "desk" slightly larger than them.
/// The canvas is a window onto that desk, moved around by scrolling.
pub struct Viewport {
    canvas: Rect,
    /// Screen column of the left edge of the sheets. Negative once scrolled past.
    origin_x: i64,
    /// Screen row of the top edge of the first sheet.
    origin_y: i64,
    sheet_cols: i64,
    sheet_rows: i64,
    pages: i64,
}

impl Viewport {
    pub fn new(
        canvas: Rect,
        page: &PageSetup,
        pages: usize,
        scroll_col: usize,
        scroll_row: usize,
    ) -> Self {
        // A canvas wider than the desk shows it centered.
        let (desk_cols, _) = Self::desk_size(page, pages);
        let centering = usize::from(canvas.width).saturating_sub(desk_cols) / 2;
        Self {
            canvas,
            origin_x: i64::from(canvas.x) + to_i64(centering) + i64::from(DESK_GAP_COLS)
                - to_i64(scroll_col),
            origin_y: i64::from(canvas.y) + i64::from(DESK_GAP_ROWS) - to_i64(scroll_row),
            sheet_cols: i64::from(page.cols()),
            sheet_rows: i64::from(page.rows()),
            pages: to_i64(pages.max(1)),
        }
    }

    /// Rows from the top of one sheet to the top of the next.
    fn pitch(&self) -> i64 {
        self.sheet_rows + i64::from(PAGE_GAP_ROWS)
    }

    /// Size of the desk in cells: all the sheets plus the gaps around them.
    fn desk_size(page: &PageSetup, pages: usize) -> (usize, usize) {
        let pages = pages.max(1);
        let cols = usize::from(page.cols()) + 2 * usize::from(DESK_GAP_COLS);
        // The gap above the first sheet, the sheets, the gaps between them,
        // and one last row for the shadow of the last sheet.
        let rows = usize::from(DESK_GAP_ROWS)
            + pages * usize::from(page.rows())
            + (pages - 1) * usize::from(PAGE_GAP_ROWS)
            + 1;
        (cols, rows)
    }

    /// Position on the desk of a cell of a sheet. Scroll offsets use this unit.
    pub fn desk_position(
        page: &PageSetup,
        page_index: usize,
        col: u16,
        row: u16,
    ) -> (usize, usize) {
        let pitch = usize::from(page.rows()) + usize::from(PAGE_GAP_ROWS);
        (
            usize::from(DESK_GAP_COLS) + usize::from(col),
            usize::from(DESK_GAP_ROWS) + page_index * pitch + usize::from(row),
        )
    }

    /// The largest useful scroll offset: the part of the desk that does not fit.
    pub fn max_scroll(canvas: Rect, page: &PageSetup, pages: usize) -> (usize, usize) {
        let (desk_cols, desk_rows) = Self::desk_size(page, pages);
        (
            desk_cols.saturating_sub(usize::from(canvas.width)),
            desk_rows.saturating_sub(usize::from(canvas.height)),
        )
    }

    /// Screen cell where a cell of a sheet is drawn, or `None` if it is
    /// scrolled out of the canvas.
    pub fn to_screen(&self, page: usize, col: i64, row: i64) -> Option<(u16, u16)> {
        Some((self.screen_x(col)?, self.screen_y(page, row)?))
    }

    /// Screen column of a sheet column, if it is inside the canvas.
    fn screen_x(&self, col: i64) -> Option<u16> {
        let x = u16::try_from(self.origin_x + col).ok()?;
        (self.canvas.left()..self.canvas.right())
            .contains(&x)
            .then_some(x)
    }

    /// Screen row of a row of a sheet, if it is inside the canvas.
    fn screen_y(&self, page: usize, row: i64) -> Option<u16> {
        let y = u16::try_from(self.origin_y + to_i64(page) * self.pitch() + row).ok()?;
        (self.canvas.top()..self.canvas.bottom())
            .contains(&y)
            .then_some(y)
    }

    /// Sheet column drawn at a screen column. Can lie outside the sheets.
    pub fn sheet_col_at(&self, x: u16) -> i64 {
        i64::from(x) - self.origin_x
    }

    /// The cell of a sheet nearest to a screen cell: the one under it, or
    /// the closest one when the screen cell shows desk or is off the canvas.
    /// Gives the page, and the column and row counted from its top-left corner.
    pub fn nearest_sheet_cell(&self, x: u16, y: u16) -> (usize, u16, u16) {
        let col = self.sheet_col_at(x).clamp(0, (self.sheet_cols - 1).max(0));
        let down = (i64::from(y) - self.origin_y).max(0);
        let page = (down / self.pitch()).min(self.pages - 1);
        // Between two sheets, or below the last one: the bottom row of the
        // sheet above.
        let row = (down - page * self.pitch()).min((self.sheet_rows - 1).max(0));
        // In range: all three were just limited to the size of the sheets.
        (page as usize, col as u16, row as u16)
    }

    /// What lies under a screen cell.
    pub fn spot_at(&self, x: u16, y: u16) -> Spot {
        let col = self.sheet_col_at(x);
        // Rows below the top of the first sheet, split into "which sheet" and
        // "which row counting from that sheet's top edge".
        let down = i64::from(y) - self.origin_y;
        let page = down.div_euclid(self.pitch());
        let row = down.rem_euclid(self.pitch());

        if !(0..self.pages).contains(&page) {
            return Spot::Desk;
        }
        if (0..self.sheet_cols).contains(&col) && row < self.sheet_rows {
            // In range for `u16`: both are smaller than the sheet's size.
            return Spot::Sheet {
                page: page as usize,
                col: col as u16,
                row: row as u16,
            };
        }
        // The shadow is the sheet's outline shifted one cell right and down.
        let right_of_sheet = col == self.sheet_cols && (1..=self.sheet_rows).contains(&row);
        let below_sheet = row == self.sheet_rows && (1..=self.sheet_cols).contains(&col);
        if right_of_sheet || below_sheet {
            Spot::Shadow
        } else {
            Spot::Desk
        }
    }
}

/// Converts a count to `i64`. Counts of cells and pages are far below the limit.
fn to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Draws the whole interface for the current state.
pub fn draw(frame: &mut Frame, app: &App) {
    let screen = screen(frame.area());
    let viewport = app.viewport(screen.canvas);
    let cursor = app.layout.cell_of(app.cursor);

    let has_ribbon = !screen.ribbon.is_empty();
    draw_title(frame.buffer_mut(), screen.title, app, has_ribbon);
    draw_ribbon(frame.buffer_mut(), screen.ribbon, app);
    draw_ruler(frame.buffer_mut(), screen.ruler, app, &viewport, cursor);
    draw_sheets(frame.buffer_mut(), screen.canvas, app, &viewport);
    draw_tables(frame.buffer_mut(), app, &viewport);
    draw_pictures(frame.buffer_mut(), app, &viewport);
    draw_text(frame.buffer_mut(), app, &viewport);
    // The help, when it is open, takes the place of the page: there is
    // no cursor in it.
    if app.help.is_none() {
        draw_cursor(frame, app, &viewport, cursor);
    }
    draw_corrections(frame.buffer_mut(), app, screen.canvas);
    draw_help(frame.buffer_mut(), screen.canvas, app);
    draw_status(frame, screen.status, app, cursor);
}

/// The help, over the whole page view: its lines from the one at the
/// top, headings in bold, and on the last row how to move and leave.
fn draw_help(buf: &mut Buffer, canvas: Rect, app: &App) {
    let Some(top) = app.help else {
        return;
    };
    if canvas.is_empty() {
        return;
    }
    let page = Style::new().fg(PANEL_TEXT).bg(PANEL);
    for y in canvas.top()..canvas.bottom() {
        for x in canvas.left()..canvas.right() {
            buf[(x, y)].reset();
            buf[(x, y)].set_style(page);
        }
    }
    let rows = usize::from(canvas.height.saturating_sub(1));
    // A screen made shorter may leave the top further down than fits.
    let top = top.min(crate::help::count().saturating_sub(rows.max(1)));
    for (row, line) in (canvas.y..).zip(crate::help::TEXT.lines().skip(top).take(rows)) {
        let is_heading = line.starts_with(|first: char| first.is_ascii_uppercase());
        let style = if is_heading {
            page.fg(BRIGHT).add_modifier(Modifier::BOLD)
        } else {
            page
        };
        put(buf, canvas, row, 2, line, style);
    }
    let foot = Style::new().fg(SOFT).bg(PANEL);
    let note = "j k a line   Space b a page   g G the ends   q or :q closes the help";
    put(buf, canvas, canvas.bottom() - 1, 2, note, foot);
}

/// Writes `text` on row `y` of a bar, starting `col` columns from the bar's
/// left edge and cut at its right edge.
fn put(buf: &mut Buffer, bar: Rect, y: u16, col: u16, text: &str, style: Style) {
    if col < bar.width {
        buf.set_stringn(bar.x + col, y, text, usize::from(bar.width - col), style);
    }
}

/// The title bar: the program's name, the tabs of the ribbon and, at the
/// right end, the file being written.
fn draw_title(buf: &mut Buffer, area: Rect, app: &App, has_ribbon: bool) {
    if area.is_empty() {
        return;
    }
    let bar = Style::new().fg(BAR_TEXT).bg(BAR);
    buf.set_style(area, bar);
    let name_style = bar.fg(BRIGHT).add_modifier(Modifier::BOLD);
    put(buf, area, area.y, 0, ribbon::PROGRAM, name_style);
    let mut used = ribbon::PROGRAM.chars().count();
    // The tabs open a ribbon; without one there is nothing for them to open.
    if has_ribbon {
        for tab in Tab::ALL {
            let style = if tab == app.tab {
                Style::new()
                    .fg(BRIGHT)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                bar.fg(SOFT)
            };
            // Where `Tab::at` will look for it when it is clicked.
            put(buf, area, area.y, tab.col(), tab.title(), style);
            used = usize::from(tab.col()) + tab.title().chars().count();

            // While the ribbon waits for a letter, the tab that is not open
            // shows the one that opens it: underlined, as menus have always
            // marked their keys.
            let letter = tab.title().to_ascii_lowercase().find(tab.letter());
            if let (true, Some(index)) = (app.menu && tab != app.tab, letter) {
                let col = tab.col() + index as u16;
                let name: String = tab.title().chars().skip(index).take(1).collect();
                let lit = bar
                    .fg(BRIGHT)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
                put(buf, area, area.y, col, &name, lit);
            }
        }
    }

    let name = match app.file.as_ref().and_then(|path| path.file_name()) {
        Some(name) => name.to_string_lossy().into_owned(),
        None => "untitled".to_string(),
    };
    // `[+]` marks text that has not been saved, as in vim. `[partial]` marks
    // a file that has more in it than the document shows.
    let modified = if app.modified { " [+]" } else { "" };
    let partial = if app.lost.is_empty() {
        ""
    } else {
        " [partial]"
    };
    let file: Vec<char> = format!("{name}{modified}{partial}").chars().collect();
    // Two columns away from the tabs, one from the right edge. A name too
    // long for that loses its beginning: its end and the marks say more.
    let room = usize::from(area.width).saturating_sub(used + 3);
    let shown: String = if file.len() <= room {
        file.iter().collect()
    } else if room >= 4 {
        let tail = &file[file.len() - (room - 1)..];
        std::iter::once('…').chain(tail.iter().copied()).collect()
    } else {
        String::new()
    };
    let width = shown.chars().count() + 1;
    if width > 1 {
        // In range: `width` is at most the width of the bar.
        let col = area.width - width as u16;
        put(buf, area, area.y, col, &shown, bar);
    }
}

/// The ribbon: the buttons of the open tab and, under each one, the key
/// that does the same. A button is lit while what it switches on is on at
/// the cursor, and dimmed while it has nothing to act on.
///
/// After Space the ribbon is a menu: in place of the keys, each button
/// shows the letter that presses it.
fn draw_ribbon(buf: &mut Buffer, area: Rect, app: &App) {
    if area.height < RIBBON_ROWS {
        return;
    }
    let panel = Style::new().fg(PANEL_TEXT).bg(PANEL);
    buf.set_style(area, panel);
    let (labels, keys) = (area.y, area.y + 1);
    // The same layout a click is matched against (see `App::click_ribbon`).
    let strip = Strip::new(app.tab, area.width);

    for &col in &strip.separators {
        for y in [labels, keys] {
            put(buf, area, y, col, "│", panel.fg(RULE));
        }
    }
    for placed in &strip.buttons {
        let command = placed.button.command;
        let is_on = app.is_on(command);
        let is_ready = app.is_ready(command);

        let label_style = if is_on {
            Style::new()
                .fg(BRIGHT)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD)
        } else if is_ready {
            panel
        } else {
            panel.fg(FAINT)
        };
        let label = format!(" {} ", placed.label);
        put(buf, area, labels, placed.col, &label, label_style);

        // Under the button, centered: its key, or its letter in the menu.
        let letter = placed.button.letter.to_string();
        let (key, mut key_style) = if app.menu {
            let style = panel.fg(BRIGHT).add_modifier(Modifier::BOLD);
            (letter.as_str(), style)
        } else {
            (placed.button.key, panel.fg(SOFT))
        };
        if !is_ready {
            key_style = panel.fg(FAINT);
        }
        let key_width = key.chars().count() as u16;
        let key_col = placed.col + placed.width.saturating_sub(key_width) / 2;
        put(buf, area, keys, key_col, key, key_style);
    }
}

/// The ruler: a number at every inch and a dot at every half inch, measured
/// from the left edge of the sheet. Margins are shaded; the cursor's column
/// is highlighted.
fn draw_ruler(buf: &mut Buffer, area: Rect, app: &App, viewport: &Viewport, cursor: PageCell) {
    let text_area = app.document.page.text_area();
    let sheet_cols = i64::from(app.document.page.cols());
    let cursor_col = i64::from(text_area.col) + i64::from(cursor.col);

    for x in area.left()..area.right() {
        let col = viewport.sheet_col_at(x);

        let (symbol, style) = if !(0..sheet_cols).contains(&col) {
            (' ', Style::new().bg(DESK))
        } else {
            let symbol = if col % 10 == 0 {
                // One inch is 10 columns. `col / 10 % 10` is always a single digit.
                char::from_digit((col / 10 % 10) as u32, 10).unwrap_or(' ')
            } else if col % 5 == 0 {
                '·'
            } else {
                ' '
            };
            let in_text = col >= i64::from(text_area.col) && col < i64::from(text_area.right());
            let style = if col == cursor_col {
                Style::new().fg(INK).bg(MARKER)
            } else if in_text {
                Style::new().fg(BAR_TEXT).bg(RULER)
            } else {
                Style::new().fg(RULER_MARGIN_TEXT).bg(BAR)
            };
            (symbol, style)
        };

        for y in area.top()..area.bottom() {
            buf[(x, y)].set_char(symbol).set_style(style);
        }
    }
}

/// The desk and, on it, every sheet with its shadow and its corner marks.
fn draw_sheets(buf: &mut Buffer, canvas: Rect, app: &App, viewport: &Viewport) {
    for y in canvas.top()..canvas.bottom() {
        for x in canvas.left()..canvas.right() {
            let background = match viewport.spot_at(x, y) {
                Spot::Sheet { .. } => PAPER,
                Spot::Shadow => SHADOW,
                Spot::Desk => DESK,
            };
            buf[(x, y)]
                .set_char(' ')
                .set_style(Style::new().fg(INK).bg(background));
        }
    }

    // Corner marks just outside the text area, like the crop marks in Word.
    let area = app.document.page.text_area();
    let (left, right) = (i64::from(area.col) - 1, i64::from(area.right()));
    let (top, bottom) = (i64::from(area.row) - 1, i64::from(area.bottom()));
    let sheet_cols = i64::from(app.document.page.cols());
    let sheet_rows = i64::from(app.document.page.rows());
    for page in 0..app.layout.page_count() {
        for (col, row, mark) in [
            (left, top, '┘'),
            (right, top, '└'),
            (left, bottom, '┐'),
            (right, bottom, '┌'),
        ] {
            // With a margin of zero the mark would fall off the sheet.
            let on_sheet = (0..sheet_cols).contains(&col) && (0..sheet_rows).contains(&row);
            if on_sheet && let Some(position) = viewport.to_screen(page, col, row) {
                buf[position].set_char(mark).set_fg(GUIDE);
            }
        }
    }
}

/// How a format is shown on screen: the terminal's own bold, italic and
/// underline.
fn modifier_of(format: Format) -> Modifier {
    let mut modifier = Modifier::empty();
    if format.bold {
        modifier |= Modifier::BOLD;
    }
    if format.italic {
        modifier |= Modifier::ITALIC;
    }
    if format.underline {
        modifier |= Modifier::UNDERLINED;
    }
    modifier
}

/// The rules of the tables: one above every row, one down each side of
/// every cell, and one that closes the table.
///
/// ```text
/// ┌───────┬───────┐
/// │       │       │
/// ├───────┼───────┤
/// │       │       │
/// └───────┴───────┘
/// ```
fn draw_tables(buf: &mut Buffer, app: &App, viewport: &Viewport) {
    let area = app.document.page.text_area();
    let per_page = usize::from(app.layout.lines_per_page());
    let rule = Style::new().fg(TABLE_RULE);
    // Draws one character of a rule, if that cell of paper is on screen.
    let mut put = |paper_row: usize, col: u16, character: char| {
        let page = paper_row / per_page;
        let row = i64::from(area.row) + to_i64(paper_row % per_page);
        let col = i64::from(area.col) + i64::from(col);
        if let Some(position) = viewport.to_screen(page, col, row) {
            buf[position].set_char(character).set_style(rule);
        }
    };
    for table_row in app.layout.table_rows() {
        let cols = table_row.rule_cols();
        let (Some(&left), Some(&right)) = (cols.first(), cols.last()) else {
            continue;
        };
        // A rule across: its two ends, a crossing at every rule that goes
        // down, and a line between them.
        let mut across = |paper_row: usize, ends: (char, char), crossing: char| {
            for col in left..=right {
                let character = match col {
                    _ if col == left => ends.0,
                    _ if col == right => ends.1,
                    _ if cols.contains(&col) => crossing,
                    _ => '─',
                };
                put(paper_row, col, character);
            }
        };
        if table_row.joined {
            across(table_row.top, ('├', '┤'), '┼');
        } else {
            across(table_row.top, ('┌', '┐'), '┬');
        }
        let after_text = table_row.top + 1 + table_row.height;
        if table_row.closed {
            across(after_text, ('└', '┘'), '┴');
        }
        for paper_row in table_row.top + 1..after_text {
            for &col in &cols {
                put(paper_row, col, '│');
            }
        }
    }
}

/// The command line as it is drawn: a colon, what has been typed, and
/// its own cursor, a light block on the character the next one goes
/// before (or after the last). When the line is longer than `room`
/// cells, only the part around the cursor shows, with `…` where it is
/// cut.
fn command_line(
    line: &str,
    cursor: usize,
    room: usize,
    lead: char,
    bar: Style,
) -> Vec<Span<'static>> {
    // The line and one more cell, where the cursor is when it is at the end.
    let mut cells: Vec<char> = line.chars().collect();
    let cursor = cursor.min(cells.len());
    cells.push(' ');
    let room = room.max(1);
    // The first cell shown: none is skipped while the cursor fits.
    let first = (cursor + 1).saturating_sub(room);
    let last = (first + room).min(cells.len());
    let shows = |index: usize| -> char {
        let is_cut = (index == first && first > 0) || (index + 1 == last && last < cells.len());
        if is_cut && index != cursor {
            '…'
        } else {
            cells[index]
        }
    };
    let before: String = (first..cursor).map(shows).collect();
    let after: String = (cursor + 1..last).map(shows).collect();
    vec![
        Span::styled(format!(" {lead}{before}"), bar),
        Span::styled(shows(cursor).to_string(), Style::new().fg(BAR).bg(BAR_TEXT)),
        Span::styled(after, bar),
    ]
}

/// A text cut to fit in `room` cells, with `…` where it was cut.
fn clipped(text: &str, room: usize) -> String {
    if text.chars().count() <= room {
        return text.to_string();
    }
    let kept: String = text.chars().take(room.saturating_sub(1)).collect();
    if room == 0 {
        kept
    } else {
        format!("{kept}…")
    }
}

/// The file names Tab found, to show after the command line: as many as
/// fit in `room` cells, with the one that is in the line now brighter.
/// When they do not all fit, the list starts with that one.
fn file_names(
    names: &[&str],
    chosen: Option<usize>,
    room: usize,
    bar: Style,
) -> Vec<Span<'static>> {
    const NONE: &str = "   no file starts with that";
    if names.is_empty() {
        let note = if NONE.len() <= room { NONE } else { "" };
        return vec![Span::styled(note, bar.fg(SOFT))];
    }
    // Each name takes its letters and the blanks before it.
    const GAP: usize = 3;
    let width = |name: &str| name.chars().count() + GAP;
    // How many fit, counting from one of them: with room left for the
    // mark that says there are more.
    let fit_from = |first: usize| -> usize {
        let mut used = 0;
        let mut count = 0;
        for (index, name) in names.iter().enumerate().skip(first) {
            let is_last = index + 1 == names.len();
            let more = if is_last { 0 } else { GAP + 1 };
            if used + width(name) + more > room {
                break;
            }
            used += width(name);
            count += 1;
        }
        count
    };
    let first = match chosen {
        Some(chosen) if chosen >= fit_from(0) => chosen,
        _ => 0,
    };
    let count = fit_from(first);
    let mut spans = Vec::new();
    for (index, name) in names.iter().enumerate().skip(first).take(count) {
        let style = if chosen == Some(index) {
            bar.fg(BRIGHT).add_modifier(Modifier::BOLD)
        } else {
            bar.fg(SOFT)
        };
        spans.push(Span::styled(" ".repeat(GAP), bar));
        spans.push(Span::styled(name.to_string(), style));
    }
    if first + count < names.len() && room > GAP {
        spans.push(Span::styled(format!("{}…", " ".repeat(GAP)), bar.fg(SOFT)));
    }
    spans
}

/// The cells of a picture that are on screen: where each one is, and
/// which cell of the picture it is, as its column and row counted from
/// the top left of the picture.
fn picture_cells<'a>(
    app: &'a App,
    viewport: &'a Viewport,
    placed: &'a PictureBox,
) -> impl Iterator<Item = ((u16, u16), (u8, u8))> + 'a {
    let area = app.document.page.text_area();
    let per_page = usize::from(app.layout.lines_per_page());
    let sheet_cols = i64::from(app.document.page.cols());
    (0..placed.picture.rows)
        .filter_map(move |down| {
            let paper_row = placed.top + usize::from(down);
            let page = paper_row / per_page;
            let row = i64::from(area.row) + to_i64(paper_row % per_page);
            // Most of a large picture may be scrolled out of view.
            Some((down, viewport.screen_y(page, row)?))
        })
        .flat_map(move |(down, y)| {
            (0..placed.picture.cols).filter_map(move |across| {
                let col = i64::from(area.col) + i64::from(placed.col) + i64::from(across);
                // One wider than the text runs into the margin, but
                // never off the sheet.
                let x = viewport.screen_x(col).filter(|_| col < sheet_cols)?;
                Some(((x, y), (across, down)))
            })
        })
}

/// Whether any part of a picture is on screen.
pub fn is_picture_in_view(app: &App, viewport: &Viewport, placed: &PictureBox) -> bool {
    picture_cells(app, viewport, placed).next().is_some()
}

/// The pictures, each in the cells it takes on its sheet.
///
/// There are two ways to draw one. Where the terminal draws pictures
/// itself and has been handed this one (see `graphics.rs`), each of its
/// cells holds a character that only says "this part of that picture
/// goes here", and the terminal puts the real pixels in its place.
///
/// Everywhere else a cell shows two colors of the picture, one over the
/// other: it holds the lower half block, `▄`, whose own color fills the
/// bottom half of the cell and leaves the top half to the background. A
/// terminal cell is about twice as tall as it is wide, so those halves
/// are close to square pixels. (This is how `catimg` draws.)
///
/// A picture that could not be read shows as a gray block, so that the
/// room it takes can still be seen.
///
/// A formula is a picture too, of another kind: it comes already drawn
/// with characters (see the `retro-math` crate), and each goes in its
/// cell.
fn draw_pictures(buf: &mut Buffer, app: &App, viewport: &Viewport) {
    let color = |[red, green, blue]: [u8; 3]| Color::Rgb(red, green, blue);
    // A selected picture is tinted with the color of the selection.
    let tinted = |from: [u8; 3]| {
        // In range: the average of two bytes.
        let halfway = |from: u8, to: u8| ((u16::from(from) + u16::from(to)) / 2) as u8;
        Color::Rgb(
            halfway(from[0], SELECTION_RGB[0]),
            halfway(from[1], SELECTION_RGB[1]),
            halfway(from[2], SELECTION_RGB[2]),
        )
    };

    for placed in app.layout.pictures() {
        let preview = app.preview(placed.picture);
        let is_selected = app.is_picture_selected(placed.paragraph);
        // A formula is characters, written in ink on the paper.
        if let Some(drawing) = app.formula_drawing(placed.picture) {
            let ground = if is_selected { SELECTION } else { PAPER };
            for ((x, y), (across, down)) in picture_cells(app, viewport, placed) {
                let row = drawing.rows().get(usize::from(down));
                // A letter and its mark go to the terminal together: it
                // draws the one over the other, in the one cell.
                let cell = row.and_then(|row| row.get(usize::from(across)));
                let symbol = cell.map_or(" ".to_string(), ToString::to_string);
                buf[(x, y)].set_symbol(&symbol).set_fg(INK).set_bg(ground);
            }
            continue;
        }
        // The number the terminal knows the picture by, if it has it:
        // the tinted one while it is selected.
        let number = app.images.number_of(placed.picture, is_selected);
        for ((x, y), (across, down)) in picture_cells(app, viewport, placed) {
            let cell = &mut buf[(x, y)];
            if let Some(number) = number {
                // The mat behind it shows if the terminal's cells turn
                // out not to be the size the picture was made for.
                cell.set_symbol(&graphics::cell(down, across))
                    .set_fg(color(graphics::color_of(number)))
                    .set_bg(color(MAT_RGB));
                continue;
            }
            match preview.and_then(|preview| preview.cell(across.into(), down.into())) {
                Some((top, bottom)) if is_selected => {
                    cell.set_char('▄')
                        .set_fg(tinted(bottom))
                        .set_bg(tinted(top));
                }
                Some((top, bottom)) => {
                    cell.set_char('▄').set_fg(color(bottom)).set_bg(color(top));
                }
                None => {
                    cell.set_char('░').set_fg(GUIDE);
                    if is_selected {
                        cell.set_bg(SELECTION);
                    }
                }
            }
        }
    }
}

/// The text of the document, line by line, inside the margins of each sheet:
/// each line where its paragraph's alignment puts it, each character in its
/// format, and the selected part on a colored background.
fn draw_text(buf: &mut Buffer, app: &App, viewport: &Viewport) {
    let area = app.document.page.text_area();
    let lines_per_page = usize::from(app.layout.lines_per_page());
    let paragraphs = app.document.paragraphs();
    let selection = app.highlight();
    // The wrong words of each paragraph on screen, worked out once a frame.
    let mut wrong: HashMap<usize, Vec<Range<usize>>> = HashMap::new();

    for line in app.layout.lines() {
        let page = line.row() / lines_per_page;
        let row = i64::from(area.row) + to_i64(line.row() % lines_per_page);
        // Most lines of a long document are scrolled out of view: skip them.
        let Some(y) = viewport.screen_y(page, row) else {
            continue;
        };
        let paragraph = &paragraphs[line.paragraph];
        let characters = &paragraph.chars()[line.start..line.end];
        let formats = paragraph.formats();
        let is_selected = |offset: usize| {
            let position = TextPosition::new(line.paragraph, offset);
            selection.is_some_and(|(start, end)| start <= position && position < end)
        };
        let misspelled = wrong
            .entry(line.paragraph)
            .or_insert_with(|| app.misspelled(line.paragraph));
        let is_wrong = |offset: usize| misspelled.iter().any(|word| word.contains(&offset));

        // The bullet or the number of a list item, just before its text.
        for (col, character) in (line.label_col()..area.cols).zip(line.label().chars()) {
            if let Some(x) = viewport.screen_x(i64::from(area.col) + i64::from(col)) {
                buf[(x, y)].set_char(character);
            }
        }

        for (offset, &character) in (line.start..).zip(characters) {
            // A character takes one cell, except the spaces that a justified
            // line stretches: those take several, and all of them look like
            // the space (underlined, selected).
            let first = line.col_of(offset);
            let after = first.saturating_add(line.cells_of(offset));
            // Spaces that hang past the right margin, or past the side of
            // a table cell, are not drawn.
            for col in first..after.min(line.end_col()) {
                if let Some(x) = viewport.screen_x(i64::from(area.col) + i64::from(col)) {
                    let cell = &mut buf[(x, y)];
                    cell.set_char(character);
                    cell.modifier = modifier_of(formats[offset]);
                    if is_wrong(offset) {
                        // A red line under the word, as word processors
                        // mark them. On a terminal that cannot color
                        // underlines it is a plain one.
                        cell.modifier |= Modifier::UNDERLINED;
                        cell.underline_color = WRONG;
                    }
                    if is_selected(offset) {
                        cell.set_bg(SELECTION);
                    }
                }
            }
        }

        // A selected paragraph break shows as one more cell after the text,
        // so that selected empty paragraphs can be seen.
        let ends_paragraph = line.end == paragraph.len();
        let after_text = line.col_of(line.end);
        if ends_paragraph
            && is_selected(line.end)
            && after_text <= line.end_col()
            && let Some(x) = viewport.screen_x(i64::from(area.col) + i64::from(after_text))
        {
            buf[(x, y)].set_bg(SELECTION);
        }
    }
}

/// The cursor on the page. While typing (Insert mode) it is the terminal's
/// own cursor, which `main.rs` has set up as a thin bar. Otherwise it is a
/// block painted over the character, in colors we control.
fn draw_cursor(frame: &mut Frame, app: &App, viewport: &Viewport, cursor: PageCell) {
    let area = app.document.page.text_area();
    let col = i64::from(area.col) + i64::from(cursor.col);
    let row = i64::from(area.row) + i64::from(cursor.row);
    // Nothing to draw while the cursor is scrolled out of view.
    let Some(position) = viewport.to_screen(cursor.page, col, row) else {
        return;
    };

    match app.mode {
        Mode::Insert => frame.set_cursor_position(position),
        Mode::Normal | Mode::Visual | Mode::Command => {
            frame.buffer_mut()[position].set_style(Style::new().fg(PAPER).bg(INK));
        }
    }
}

/// The list of corrections for a wrong word, while it is open: a small
/// panel that hangs from the word, each correction after the number that
/// chooses it, and a last row that takes the word as right.
fn draw_corrections(buf: &mut Buffer, app: &App, canvas: Rect) {
    let (Some(corrections), Some(menu)) = (&app.corrections, app.corrections_box(canvas)) else {
        return;
    };
    let panel = Style::new().fg(PANEL_TEXT).bg(PANEL);
    let key = panel.fg(MARKER).add_modifier(Modifier::BOLD);
    // Each row: the key that chooses it, what it says, and its color.
    let numbered = (1u32..)
        .zip(&corrections.options)
        .map(|(number, option)| (number.to_string(), option.as_str(), panel));
    let adding = [(ADD_WORD_KEY.to_string(), ADD_WORD, panel.fg(SOFT))];
    let rows = numbered.chain(adding);
    for (y, (chosen_by, text, style)) in (menu.top()..menu.bottom()).zip(rows) {
        // The panel covers the text under it, formats and all.
        for x in menu.left()..menu.right() {
            buf[(x, y)].reset();
            buf[(x, y)].set_style(panel);
        }
        put(buf, menu, y, 1, &chosen_by, key);
        put(buf, menu, y, 3, text, style);
    }
}

/// The status bar: the mode, then a note or the cursor's position, and on the
/// right the keys of a half-typed command and a reminder of useful keys. In
/// Command mode the bar becomes the `:` command line.
fn draw_status(frame: &mut Frame, area: Rect, app: &App, cursor: PageCell) {
    let bar = Style::new().fg(BAR_TEXT).bg(BAR);
    // The badge of the mode, and a reminder of useful keys: each key and
    // what it does.
    let (mode, color, hints): (&str, Color, &[(&str, &str)]) = match app.mode {
        // On a formula, the reminder is the one key that opens it: the
        // rest of the bar is for the formula itself.
        Mode::Normal if app.formula_at_cursor().is_some() => {
            (" NORMAL ", AMBER, &[("Enter", "edit formula")])
        }
        Mode::Normal => (
            " NORMAL ",
            AMBER,
            &[
                ("i", "insert"),
                ("v", "select"),
                (":w", "save"),
                (":q", "quit"),
            ],
        ),
        Mode::Insert => (" INSERT ", GREEN, &[("Esc", "normal"), ("Ctrl+S", "save")]),
        // Selecting whole paragraphs has its own name, as in vim.
        Mode::Visual => (
            if app.lines { " V-LINE " } else { " VISUAL " },
            BLUE,
            &[("y", "copy"), ("d", "cut"), ("Esc", "cancel")],
        ),
        // The line of a formula has its own name.
        Mode::Command if app.prompt != Prompt::Command => (
            " FORMULA ",
            BAR_TEXT,
            &[("Enter", "apply"), ("Esc", "cancel")],
        ),
        // A command that takes a file says that Tab finishes its name.
        Mode::Command if app.completes_file_names() => (
            " COMMAND ",
            BAR_TEXT,
            &[("Tab", "files"), ("Enter", "run"), ("Esc", "cancel")],
        ),
        Mode::Command => (
            " COMMAND ",
            BAR_TEXT,
            &[("Enter", "run"), ("Esc", "cancel")],
        ),
    };
    // While corrections are on offer, the reminder is about choosing one.
    const NUMBERS: [&str; 9] = ["1", "1-2", "1-3", "1-4", "1-5", "1-6", "1-7", "1-8", "1-9"];
    let choosing = app.corrections.as_ref().map(|corrections| {
        let mut keys = vec![("a", "add"), ("F7", "next"), ("Esc", "cancel")];
        if let Some(last) = corrections.options.len().checked_sub(1) {
            keys.insert(0, (NUMBERS[last.min(NUMBERS.len() - 1)], "choose"));
        }
        keys
    });
    let hints = choosing.as_deref().unwrap_or(hints);
    // While the ribbon waits for a letter, the reminder is about that.
    let hints = match (app.menu, app.tab) {
        (false, _) => hints,
        (true, Tab::Home) => &[
            ("letter", "press"),
            ("f", "file"),
            ("n", "insert"),
            ("Esc", "cancel"),
        ],
        (true, Tab::File) => &[
            ("letter", "press"),
            ("h", "home"),
            ("n", "insert"),
            ("Esc", "cancel"),
        ],
        (true, Tab::Insert) => &[
            ("letter", "press"),
            ("h", "home"),
            ("f", "file"),
            ("Esc", "cancel"),
        ],
    };
    let badge = Span::styled(
        mode,
        Style::new().fg(INK).bg(color).add_modifier(Modifier::BOLD),
    );
    // How many cells the reminder takes at the right of the bar.
    let hints_width: usize = hints
        .iter()
        .map(|(key, what)| key.chars().count() + what.chars().count() + 3)
        .sum();

    let middle = if let Some(corrections) = &app.corrections {
        // The list of corrections is open under the word.
        let what = if corrections.options.is_empty() {
            "No suggestions"
        } else {
            "Corrections"
        };
        let note = format!(" {what} for \"{}\"", corrections.word);
        vec![Span::styled(note, bar)]
    } else if app.mode == Mode::Command {
        // What fits of the line after the badge and the colon. A longer
        // line shows the part around its cursor.
        let room = usize::from(area.width).saturating_sub(mode.len() + 2);
        // A command comes after a colon; a formula is what is typed and
        // nothing else.
        let lead = match app.prompt {
            Prompt::Command => ':',
            Prompt::Formula { .. } => ' ',
        };
        let mut spans = command_line(&app.command_line, app.command_cursor, room, lead, bar);
        // What is wrong with the formula, beside it.
        if let Some(note) = &app.prompt_note {
            let line = app.command_line.chars().count() + 1;
            let note = clipped(&format!("   {note}"), room.saturating_sub(line));
            spans.push(Span::styled(note, bar.fg(ERROR)));
        }
        // The file names Tab found, in what is left of the bar.
        if let Some((names, chosen)) = app.completions() {
            let line = app.command_line.chars().count() + 1;
            spans.extend(file_names(&names, chosen, room.saturating_sub(line), bar));
        }
        spans
    } else if let Some(message) = &app.message {
        let color = if message.is_error { ERROR } else { BAR_TEXT };
        vec![Span::styled(format!(" {}", message.text), bar.fg(color))]
    } else {
        // Page, line and column are counted from 1, as people do.
        let mut position = format!(
            " Page {}/{} │ Ln {}, Col {} │ Letter",
            cursor.page + 1,
            app.layout.page_count(),
            cursor.row + 1,
            cursor.col + 1
        );
        // How much is selected: whole paragraphs, or characters with the
        // paragraph breaks among them.
        if let Some((first, last)) = app.selected_paragraphs() {
            let count = last - first + 1;
            let noun = if count == 1 {
                "paragraph"
            } else {
                "paragraphs"
            };
            position.push_str(&format!(" │ {count} {noun} selected"));
        } else if let Some((start, end)) = app.selection() {
            let count = app.document.fragment_between(start, end).len();
            position.push_str(&format!(" │ {count} selected"));
        }
        // How the paragraph of the cursor is aligned, unless it is the
        // ordinary way.
        let alignment = match app.alignment_at_cursor() {
            Alignment::Left => None,
            Alignment::Center => Some("Center"),
            Alignment::Right => Some("Right"),
            Alignment::Justified => Some("Justified"),
        };
        if let Some(name) = alignment {
            position.push_str(&format!(" │ {name}"));
        }
        // In a caption: the size of the picture above it, in cells.
        if let Some(picture) = app.document.paragraphs()[app.cursor.paragraph].picture() {
            let what = if app.formula_drawing(picture).is_some() {
                "Formula"
            } else {
                "Image"
            };
            position.push_str(&format!(" │ {what} {}x{}", picture.cols, picture.rows));
        }
        // In a table: which cell this is, and of how many.
        if let Some(table) = app.document.table_of(app.cursor.paragraph) {
            let (row, column) = table.place_of(app.cursor.paragraph);
            position.push_str(&format!(
                " │ Row {}/{} Col {}/{}",
                row + 1,
                table.rows,
                column + 1,
                table.columns()
            ));
        }
        let mut spans = vec![Span::styled(position, bar)];
        // The formats at the cursor, each letter drawn in its own format:
        // what is about to be typed, or the character under the cursor.
        let format = app.format_at_cursor();
        if !format.is_plain() {
            spans.push(Span::styled(" │ ", bar));
            for (letter, is_on, modifier) in [
                ("B", format.bold, Modifier::BOLD),
                ("I", format.italic, Modifier::ITALIC),
                ("U", format.underline, Modifier::UNDERLINED),
            ] {
                if is_on {
                    spans.push(Span::styled(letter, bar.fg(BRIGHT).add_modifier(modifier)));
                }
            }
        }
        // On a formula: the formula as it was written, in what is left of
        // the bar before the reminder.
        if let Some(source) = app.formula_at_cursor() {
            let used: usize = spans.iter().map(Span::width).sum::<usize>() + mode.len();
            let room = usize::from(area.width).saturating_sub(used + hints_width + 5);
            if room >= 4 {
                spans.push(Span::styled(" │ ", bar));
                spans.push(Span::styled(clipped(&source, room), bar.fg(BRIGHT)));
            }
        }
        spans
    };

    let mut left = vec![badge];
    left.extend(middle);
    let left = Line::from(left);
    let used = left.width();
    frame.render_widget(Paragraph::new(left).style(bar), area);

    // Styled span by span, not as a whole line: a line style would repaint
    // the entire bar and erase the mode badge's color.
    let mut right = Vec::new();
    // The keys typed so far of a command such as `gg`, as vim shows them.
    // An operator that waits for its movement shows its key the same way.
    let operator = app.operator.map(|operator| operator.key());
    let pending: String = operator
        .into_iter()
        .chain(app.pending.iter().filter_map(|key| key.text()))
        .collect();
    if !pending.is_empty() {
        right.push(Span::styled(format!("{pending}   "), bar.fg(BRIGHT)));
    }
    for (index, (key, what)) in hints.iter().enumerate() {
        if index > 0 {
            right.push(Span::styled("  ", bar));
        }
        right.push(Span::styled(*key, bar.fg(BRIGHT)));
        right.push(Span::styled(format!(" {what}"), bar.fg(SOFT)));
    }
    right.push(Span::styled(" ", bar));
    let right = Line::from(right);
    // A long note or command line needs the room: the reminder gives way.
    if used + right.width() < usize::from(area.width) {
        frame.render_widget(right.right_aligned(), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::Position;
    use retro_core::document::Document;

    /// A fake terminal with the app drawn on it.
    fn terminal_with(width: u16, height: u16, app: &App) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal
    }

    /// Draws the app on a fake terminal and returns each screen row as text.
    fn render(width: u16, height: u16, app: &App) -> Vec<String> {
        let terminal = terminal_with(width, height, app);
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    /// The text of a screen row starting at column `x`.
    fn from_column(row: &str, x: usize) -> String {
        row.chars().skip(x).collect()
    }

    fn app_with(text: &str) -> App {
        App::with_document(Document::from_text(PageSetup::letter(), text))
    }

    fn press(app: &mut App, code: KeyCode, width: u16, height: u16) {
        let canvas = screen(Rect::new(0, 0, width, height)).canvas;
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE), canvas);
    }

    // On a 120-column terminal the desk (85 + 2 x 2 = 89 columns) is centered:
    // 15 columns of padding, 2 of desk, so the sheets start at x = 17. Under
    // the title bar come the two rows of the ribbon and the ruler, at y = 3;
    // the canvas starts at y = 4 and the first sheet one row below, at y = 5.
    const SHEET_X: usize = 17;
    const RULER_Y: usize = 3;
    const SHEET_Y: usize = 5;
    /// The first cell inside the margins of the first sheet.
    const TEXT_X: usize = SHEET_X + 10;
    const TEXT_Y: usize = SHEET_Y + 6;

    #[test]
    fn text_is_drawn_inside_the_margins() {
        let rows = render(120, 40, &app_with("Primera linea\n\nTercera"));
        assert!(from_column(&rows[TEXT_Y], TEXT_X).starts_with("Primera linea "));
        assert!(from_column(&rows[TEXT_Y + 2], TEXT_X).starts_with("Tercera "));
        // Nothing is written in the left margin.
        let margin: String = rows[TEXT_Y].chars().skip(SHEET_X).take(10).collect();
        assert_eq!(margin, " ".repeat(10));
    }

    #[test]
    fn long_paragraphs_wrap_at_the_right_margin() {
        let rows = render(120, 40, &app_with(&"abcd ".repeat(20)));
        let first: String = rows[TEXT_Y].chars().skip(TEXT_X).take(65).collect();
        let second: String = rows[TEXT_Y + 1].chars().skip(TEXT_X).take(65).collect();
        assert_eq!(first, "abcd ".repeat(13));
        assert_eq!(second.trim_end(), "abcd ".repeat(7).trim_end());
        // The right margin stays empty.
        let margin: String = rows[TEXT_Y].chars().skip(TEXT_X + 65).take(10).collect();
        assert_eq!(margin, " ".repeat(10));
    }

    #[test]
    fn the_ruler_marks_inches_and_half_inches() {
        let rows = render(120, 40, &App::new());
        let ruler: Vec<char> = rows[RULER_Y].chars().collect();
        assert_eq!(ruler[SHEET_X], '0');
        assert_eq!(ruler[SHEET_X + 5], '·');
        assert_eq!(ruler[SHEET_X + 10], '1');
        assert_eq!(ruler[SHEET_X + 80], '8');
        // The ruler is exactly as wide as the sheet.
        assert_eq!(ruler[SHEET_X - 1], ' ');
        assert_eq!(ruler[SHEET_X + 85], ' ');
    }

    #[test]
    fn corner_marks_frame_the_text_area() {
        let rows = render(120, 80, &App::new());
        let at = |col: usize, row: usize| rows[SHEET_Y + row].chars().nth(SHEET_X + col).unwrap();
        assert_eq!(at(9, 5), '┘');
        assert_eq!(at(75, 5), '└');
        assert_eq!(at(9, 60), '┐');
        assert_eq!(at(75, 60), '┌');
    }

    #[test]
    fn colors_follow_the_palette() {
        let terminal = terminal_with(120, 40, &App::new());
        let buffer = terminal.backend().buffer();
        let (sheet_x, sheet_y) = (SHEET_X as u16, SHEET_Y as u16);
        // Mode badge, paper, desk, and the sheet's shadow one cell outside it.
        assert_eq!(buffer[(1, 39)].bg, AMBER);
        assert_eq!(buffer[(sheet_x, sheet_y)].bg, PAPER);
        assert_eq!(buffer[(sheet_x - 1, sheet_y)].bg, DESK);
        assert_eq!(buffer[(sheet_x + 85, sheet_y + 1)].bg, SHADOW);
        // On the ruler: margin, text area, and the cursor's column.
        let ruler_y = RULER_Y as u16;
        assert_eq!(buffer[(sheet_x - 1, ruler_y)].bg, DESK);
        assert_eq!(buffer[(sheet_x, ruler_y)].bg, BAR);
        assert_eq!(buffer[(sheet_x + 11, ruler_y)].bg, RULER);
        assert_eq!(buffer[(sheet_x + 10, ruler_y)].bg, MARKER);
        // The bars at the top and bottom, and the ribbon between them.
        assert_eq!(buffer[(60, 0)].bg, BAR);
        assert_eq!(buffer[(110, 1)].bg, PANEL);
        assert_eq!(buffer[(110, 2)].bg, PANEL);
        assert_eq!(buffer[(60, 39)].bg, BAR);
    }

    #[test]
    fn normal_mode_paints_a_block_cursor_instead_of_the_terminal_one() {
        let mut app = app_with("hola");
        press(&mut app, KeyCode::Char('l'), 120, 40);

        let mut terminal = terminal_with(120, 40, &app);
        let cell = &terminal.backend().buffer()[(TEXT_X as u16 + 1, TEXT_Y as u16)];
        assert_eq!((cell.symbol(), cell.bg, cell.fg), ("o", INK, PAPER));
        // Its neighbour keeps the paper colors.
        assert_eq!(
            terminal.backend().buffer()[(TEXT_X as u16, TEXT_Y as u16)].bg,
            PAPER
        );
        // The terminal's cursor was never placed on the page.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::ORIGIN);
    }

    #[test]
    fn insert_mode_puts_the_terminal_cursor_where_typing_happens() {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('i'), 120, 40);
        for character in "hola".chars() {
            press(&mut app, KeyCode::Char(character), 120, 40);
        }

        let mut terminal = terminal_with(120, 40, &app);
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(TEXT_X as u16 + 4, TEXT_Y as u16));
        // No painted block in this mode.
        assert_eq!(
            terminal.backend().buffer()[(TEXT_X as u16 + 4, TEXT_Y as u16)].bg,
            PAPER
        );
    }

    #[test]
    fn the_bars_show_mode_position_and_unsaved_changes() {
        let mut app = App::new();
        let rows = render(120, 40, &app);
        assert!(rows[0].starts_with(" RETRO WRITER   FILE   HOME  "));
        assert!(rows[0].ends_with("  untitled "));
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 │ Ln 1, Col 1 │ Letter"));
        assert!(rows[39].ends_with("i insert  v select  :w save  :q quit "));

        press(&mut app, KeyCode::Char('i'), 120, 40);
        for code in [
            KeyCode::Char('a'),
            KeyCode::Enter,
            KeyCode::Char('b'),
            KeyCode::Char('c'),
        ] {
            press(&mut app, code, 120, 40);
        }
        let terminal = terminal_with(120, 40, &app);
        assert_eq!(terminal.backend().buffer()[(1, 39)].bg, GREEN);
        let rows = render(120, 40, &app);
        assert!(rows[0].ends_with("  untitled [+] "));
        assert!(rows[39].starts_with(" INSERT  Page 1/1 │ Ln 2, Col 3 │ Letter"));
        assert!(rows[39].ends_with("Esc normal  Ctrl+S save "));
    }

    #[test]
    fn the_title_shows_the_file_name_once_there_is_one() {
        let mut app = app_with("hola");
        app.file = Some("/home/omar/docs/carta.fodt".into());
        let rows = render(120, 40, &app);
        assert!(rows[0].ends_with("  carta.fodt "));
        app.modified = true;
        let rows = render(120, 40, &app);
        assert!(rows[0].ends_with("  carta.fodt [+] "));
        // A file opened without everything that was in it.
        app.lost = vec!["tables".to_string()];
        let rows = render(120, 40, &app);
        assert!(rows[0].ends_with("  carta.fodt [+] [partial] "));
    }

    #[test]
    fn a_name_too_long_for_the_title_bar_loses_its_beginning() {
        let mut app = app_with("hola");
        app.file = Some("/tmp/informe-de-avance-del-proyecto.fodt".into());
        app.modified = true;
        // 59 columns: the tabs end at column 37, two columns are left empty
        // after them and one at the end, so the name has 59 - 37 - 3 = 19.
        let rows = render(59, 40, &app);
        assert_eq!(
            rows[0],
            " RETRO WRITER   FILE   HOME   INSERT   …-proyecto.fodt [+] "
        );
        // With no room worth using, the tabs stay and the name goes.
        let rows = render(42, 40, &app);
        assert_eq!(rows[0], " RETRO WRITER   FILE   HOME   INSERT      ");
        // One column more is enough for the mark of unsaved changes.
        let rows = render(44, 40, &app);
        assert_eq!(rows[0], " RETRO WRITER   FILE   HOME   INSERT   …[+] ");
    }

    // ----- The ribbon -----

    const HOME_BUTTONS: &str = "  Undo  Redo │ Cut  Copy  Paste │ Bold  Italic  Underline │ Left  \
                                Center  Right  Justify │ Bullets  Numbers ";
    const HOME_KEYS: &str = "   ^Z    ^Y  │ ^X    ^C    ^V   │  ^B     ^I       ^U     │  ^L     \
                             ^E     ^R      ^J    │    -       1.";

    /// The style of the first cell of a word on a screen row.
    fn style_of(app: &App, width: u16, row: u16, word: &str) -> (Color, Color) {
        let terminal = terminal_with(width, 40, app);
        let buffer = terminal.backend().buffer();
        let text: String = (0..width).map(|x| buffer[(x, row)].symbol()).collect();
        let at = text
            .find(word)
            .unwrap_or_else(|| panic!("no {word:?} in {text:?}"));
        // `find` counts bytes; the rows hold `│`, which is three of them.
        let x = text[..at].chars().count() as u16;
        (buffer[(x, row)].fg, buffer[(x, row)].bg)
    }

    #[test]
    fn the_ribbon_shows_the_buttons_of_the_open_tab_and_their_keys() {
        let mut app = App::new();
        let rows = render(120, 40, &app);
        assert_eq!(rows[1].trim_end(), HOME_BUTTONS.trim_end());
        assert_eq!(rows[2].trim_end(), HOME_KEYS.trim_end());
        // The open tab is lit; the other one waits in the color of the bar.
        assert_eq!(style_of(&app, 120, 0, "HOME"), (BRIGHT, ACCENT));
        assert_eq!(style_of(&app, 120, 0, "FILE"), (SOFT, BAR));

        app.tab = Tab::File;
        let rows = render(120, 40, &app);
        assert_eq!(rows[1].trim_end(), "  Open  Save  Save as │ To PDF │ Quit");
        assert_eq!(rows[2].trim_end(), "   ^O    ^S     :w    │  :pdf  │  ^Q");
        assert_eq!(style_of(&app, 120, 0, "FILE"), (BRIGHT, ACCENT));
        assert_eq!(style_of(&app, 120, 0, "HOME"), (SOFT, BAR));
    }

    #[test]
    fn a_button_is_lit_while_what_it_switches_on_is_on_at_the_cursor() {
        let lit = (BRIGHT, ACCENT);
        let plain = (PANEL_TEXT, PANEL);
        let mut app = app_with("uno dos");
        // An ordinary paragraph: aligned left, nothing else.
        for (word, expected) in [("Bold", plain), ("Left", lit), ("Center", plain)] {
            assert_eq!(style_of(&app, 120, 1, word), expected, "{word}");
        }
        assert_eq!(style_of(&app, 120, 1, "Bullets"), plain);

        ctrl(&mut app, 'b');
        ctrl(&mut app, 'e');
        press_keys(&mut app, ":bullets");
        press(&mut app, KeyCode::Enter, 120, 40);
        for (word, expected) in [
            ("Bold", lit),
            ("Italic", plain),
            ("Left", plain),
            ("Center", lit),
            ("Bullets", lit),
            ("Numbers", plain),
        ] {
            assert_eq!(style_of(&app, 120, 1, word), expected, "{word}");
        }
        // The cursor is on "uno", which is bold; "dos" is not.
        press_keys(&mut app, "w");
        assert_eq!(style_of(&app, 120, 1, "Bold"), plain);
    }

    #[test]
    fn a_button_with_nothing_to_act_on_is_dimmed() {
        let dim = (FAINT, PANEL);
        let plain = (PANEL_TEXT, PANEL);
        let mut app = app_with("uno dos");
        for word in ["Undo", "Redo", "Cut", "Copy"] {
            assert_eq!(style_of(&app, 120, 1, word), dim, "{word}");
        }
        assert_eq!(style_of(&app, 120, 1, "Paste"), plain);
        // Its key is dimmed with it.
        assert_eq!(style_of(&app, 120, 2, "^Z"), dim);
        assert_eq!(style_of(&app, 120, 2, "^V"), (SOFT, PANEL));

        // Something selected, then something done, then something undone.
        press_keys(&mut app, "v");
        assert_eq!(style_of(&app, 120, 1, "Cut"), plain);
        assert_eq!(style_of(&app, 120, 1, "Copy"), plain);
        press_keys(&mut app, "d");
        assert_eq!(style_of(&app, 120, 1, "Undo"), plain);
        assert_eq!(style_of(&app, 120, 1, "Redo"), dim);
        press_keys(&mut app, "u");
        assert_eq!(style_of(&app, 120, 1, "Undo"), dim);
        assert_eq!(style_of(&app, 120, 1, "Redo"), plain);

        // The buttons of the File tab always have something to act on.
        app.tab = Tab::File;
        assert_eq!(style_of(&app, 120, 1, "To PDF"), plain);
        assert_eq!(style_of(&app, 120, 1, "Save as"), plain);
    }

    /// A screen row that is empty but for the given characters.
    fn row_with(width: usize, marks: &[(usize, char)]) -> String {
        let mut row = vec![' '; width];
        for &(x, mark) in marks {
            row[x] = mark;
        }
        row.into_iter().collect()
    }

    #[test]
    fn after_space_each_button_shows_the_letter_that_presses_it() {
        let mut app = app_with("uno dos");
        press_keys(&mut app, " ");
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let rows = render(120, 40, &app);
        // The buttons stay; under each, centered, its letter instead of its key.
        assert_eq!(rows[1].trim_end(), HOME_BUTTONS.trim_end());
        let home = [
            (3, 'z'),
            (9, 'y'),
            (13, '│'),
            (16, 'x'),
            (21, 'c'),
            (28, 'v'),
            (32, '│'),
            (35, 'b'),
            (42, 'i'),
            (52, 'u'),
            (58, '│'),
            (61, 'l'),
            (68, 'e'),
            (76, 'r'),
            (84, 'j'),
            (89, '│'),
            (94, '-'),
            (103, '1'),
        ];
        assert_eq!(rows[2], row_with(120, &home));
        assert_eq!(buffer[(35, 2)].fg, BRIGHT);
        assert!(buffer[(35, 2)].modifier.contains(Modifier::BOLD));
        // A button with nothing to act on keeps its letter dimmed.
        assert_eq!(buffer[(3, 2)].fg, FAINT);
        // The tab that is not open shows its letter underlined.
        assert_eq!(buffer[(16, 0)].symbol(), "F");
        assert_eq!(buffer[(16, 0)].fg, BRIGHT);
        assert!(buffer[(16, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(!buffer[(23, 0)].modifier.contains(Modifier::UNDERLINED));
        assert_eq!(buffer[(31, 0)].symbol(), "N");
        assert!(buffer[(31, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(rows[39].ends_with("  letter press  f file  n insert  Esc cancel "));
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 "));

        // `f` opens the File tab, and now its buttons show their letters.
        press_keys(&mut app, "f");
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let rows = render(120, 40, &app);
        assert_eq!(rows[1].trim_end(), "  Open  Save  Save as │ To PDF │ Quit");
        let file = [
            (3, 'o'),
            (9, 's'),
            (17, 'a'),
            (22, '│'),
            (26, 'p'),
            (31, '│'),
            (34, 'q'),
        ];
        assert_eq!(rows[2], row_with(120, &file));
        assert_eq!(style_of(&app, 120, 0, "FILE"), (BRIGHT, ACCENT));
        assert!(buffer[(23, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(!buffer[(16, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(rows[39].ends_with("  letter press  h home  n insert  Esc cancel "));

        // `n` opens the Insert tab, from any other.
        press_keys(&mut app, "n");
        let rows = render(120, 40, &app);
        assert_eq!(
            rows[1].trim_end(),
            "  Table  Image  Math │ Row  Column │ Del row  Del column"
        );
        let insert = [
            (4, 't'),
            (11, 'i'),
            (17, 'm'),
            (21, '│'),
            (24, 'r'),
            (30, 'c'),
            (35, '│'),
            (40, 'd'),
            (50, 'x'),
        ];
        assert_eq!(rows[2], row_with(120, &insert));
        assert_eq!(style_of(&app, 120, 0, "INSERT"), (BRIGHT, ACCENT));
        assert!(rows[39].ends_with("  letter press  h home  f file  Esc cancel "));

        // Esc: the keys are back, on the Home tab, and nothing is underlined.
        press(&mut app, KeyCode::Esc, 120, 40);
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let rows = render(120, 40, &app);
        assert_eq!(rows[2].trim_end(), HOME_KEYS.trim_end());
        assert!(!buffer[(16, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(rows[39].ends_with("i insert  v select  :w save  :q quit "));
    }

    #[test]
    fn a_narrow_terminal_gets_short_labels_and_a_short_one_no_ribbon() {
        let app = App::new();
        let rows = render(80, 30, &app);
        assert_eq!(
            rows[1].trim_end(),
            "  Undo  Redo │ Cut  Copy  Paste │ B  I  U │ Left  Ctr  Right  Just │ •  1."
        );
        assert_eq!(
            rows[2].trim_end(),
            "   ^Z    ^Y  │ ^X    ^C    ^V   │^B ^I ^U │  ^L   ^E    ^R     ^J  │ -  1."
        );

        // Fewer than 16 rows: the title, then the ruler straight away.
        let rows = render(120, 15, &app);
        assert!(rows[0].starts_with(" RETRO WRITER    "));
        assert!(!rows[0].contains("HOME"));
        assert!(rows[1].contains("1    ·    2"));
        assert!(rows[14].starts_with(" NORMAL "));
        let rows = render(120, 16, &app);
        assert!(rows[0].contains("HOME"));
        assert!(rows[1].starts_with("  Undo  Redo "));
        assert!(rows[3].contains("1    ·    2"));
    }

    #[test]
    fn the_status_bar_becomes_the_command_line() {
        let mut app = app_with("hola");
        for character in ":w carta".chars() {
            press(&mut app, KeyCode::Char(character), 120, 40);
        }
        let mut terminal = terminal_with(120, 40, &app);
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" COMMAND  :w carta "));
        assert!(rows[39].ends_with("Enter run  Esc cancel "));

        // Its cursor is a light block right after the text...
        let after_text = " COMMAND  :w carta".chars().count() as u16;
        assert_eq!(terminal.backend().buffer()[(after_text, 39)].bg, BAR_TEXT);
        // ...and the page keeps its own block, with no terminal cursor at all.
        assert_eq!(
            terminal.backend().buffer()[(TEXT_X as u16, TEXT_Y as u16)].bg,
            INK
        );
        terminal
            .backend_mut()
            .assert_cursor_position(Position::ORIGIN);
    }

    #[test]
    fn notes_replace_the_position_until_the_next_key() {
        let mut app = app_with("hola");
        for character in ":nada".chars() {
            press(&mut app, KeyCode::Char(character), 120, 40);
        }
        press(&mut app, KeyCode::Enter, 120, 40);

        let terminal = terminal_with(120, 40, &app);
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" NORMAL  Unknown command: nada "));
        assert_eq!(terminal.backend().buffer()[(10, 39)].fg, ERROR);

        press(&mut app, KeyCode::Char('l'), 120, 40);
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 │ Ln 1, Col 2 │ Letter"));
    }

    #[test]
    fn a_long_note_is_not_covered_by_the_reminder() {
        let mut app = app_with("hola");
        app.modified = true;
        for character in ":q".chars() {
            press(&mut app, KeyCode::Char(character), 80, 30);
        }
        press(&mut app, KeyCode::Enter, 80, 30);
        let note = " NORMAL  Unsaved changes. :wq saves and quits, :q! quits without saving";
        // 80 columns cannot hold the note and the reminder: the note wins.
        let rows = render(80, 30, &app);
        assert_eq!(rows[29].trim_end(), note);
        // On a wider terminal there is room for both.
        let rows = render(140, 30, &app);
        assert!(
            rows[29].starts_with(note)
                && rows[29].ends_with("i insert  v select  :w save  :q quit ")
        );
    }

    #[test]
    fn a_half_typed_command_is_shown_while_it_waits() {
        let mut app = app_with("hola");
        press(&mut app, KeyCode::Char('g'), 120, 40);
        let rows = render(120, 40, &app);
        assert!(rows[39].ends_with("g   i insert  v select  :w save  :q quit "));
        press(&mut app, KeyCode::Char('g'), 120, 40);
        let rows = render(120, 40, &app);
        assert!(!rows[39].contains("g   i insert"));
    }

    #[test]
    fn a_second_sheet_appears_below_the_first() {
        // 55 one-line paragraphs: one more than fits on a sheet.
        let lines: Vec<String> = (1..=55).map(|number| format!("linea {number}")).collect();
        let app = app_with(&lines.join("\n"));
        assert_eq!(app.layout.page_count(), 2);

        let terminal = terminal_with(120, 160, &app);
        let buffer = terminal.backend().buffer();
        let x = SHEET_X as u16;
        // The first sheet ends at row 66. Then its shadow, a row of desk, and
        // the second sheet.
        let below = SHEET_Y as u16 + 66;
        assert_eq!(buffer[(x, below - 1)].bg, PAPER);
        assert_eq!(buffer[(x + 1, below)].bg, SHADOW);
        assert_eq!(buffer[(x, below + 1)].bg, DESK);
        assert_eq!(buffer[(x, below + 2)].bg, PAPER);

        let rows = render(120, 160, &app);
        assert!(from_column(&rows[TEXT_Y + 53], TEXT_X).starts_with("linea 54 "));
        let second_sheet_text = TEXT_Y + 66 + 2;
        assert!(from_column(&rows[second_sheet_text], TEXT_X).starts_with("linea 55 "));
        // Each sheet has its own corner marks.
        assert_eq!(
            rows[second_sheet_text - 1].chars().nth(SHEET_X + 9),
            Some('┘')
        );
        assert!(rows[159].contains("Page 1/2"));
    }

    #[test]
    fn a_narrow_terminal_scrolls_to_follow_the_cursor() {
        let mut app = app_with(&"abcd ".repeat(13));
        press(&mut app, KeyCode::End, 60, 20);
        let canvas = screen(Rect::new(0, 0, 60, 20)).canvas;
        app.clamp_scroll(canvas);
        assert!(app.scroll_col > 0);

        // The end of the line is on screen and its beginning is not.
        let rows = render(60, 20, &app);
        let text_row = rows.iter().find(|row| row.contains("abcd")).unwrap();
        assert!(text_row.trim_end().ends_with("abcd"));
        assert!(text_row.matches("abcd").count() < 13);
    }

    #[test]
    fn sheet_and_screen_positions_convert_both_ways() {
        let app = App::new();
        let canvas = screen(Rect::new(0, 0, 100, 30)).canvas;
        let viewport = app.viewport(canvas);
        let (x, y) = viewport.to_screen(0, 42, 7).unwrap();
        assert_eq!(
            viewport.spot_at(x, y),
            Spot::Sheet {
                page: 0,
                col: 42,
                row: 7
            }
        );
        // Row 65 of the sheet is far below a 27-row canvas.
        assert_eq!(viewport.to_screen(0, 42, 65), None);
        // The corner of the canvas is desk.
        assert_eq!(viewport.spot_at(canvas.x, canvas.y), Spot::Desk);
    }

    #[test]
    fn any_terminal_size_can_be_drawn() {
        let app = app_with(&"palabra ".repeat(600));
        for (width, height) in [(1, 1), (3, 2), (10, 4), (40, 10), (89, 71), (300, 100)] {
            render(width, height, &app);
        }
    }

    // ----- The selection -----

    fn press_keys(app: &mut App, keys: &str) {
        for character in keys.chars() {
            press(app, KeyCode::Char(character), 120, 40);
        }
    }

    /// The background color of each of the first `count` cells of a text row.
    fn backgrounds(terminal: &Terminal<TestBackend>, row: usize, count: usize) -> Vec<Color> {
        let buffer = terminal.backend().buffer();
        (0..count)
            .map(|col| buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)].bg)
            .collect()
    }

    #[test]
    fn selected_text_has_its_own_background_and_the_cursor_stays_a_block() {
        let mut app = app_with("uno dos tres");
        press_keys(&mut app, "wve");
        let terminal = terminal_with(120, 40, &app);
        // "dos" is selected; the cursor is the block on its last letter.
        assert_eq!(
            backgrounds(&terminal, 0, 8),
            [PAPER, PAPER, PAPER, PAPER, SELECTION, SELECTION, INK, PAPER]
        );
    }

    #[test]
    fn a_table_is_drawn_with_its_rules_around_the_text_of_its_cells() {
        let mut app = app_with("uno");
        press_keys(&mut app, ":table 2x2");
        press(&mut app, KeyCode::Enter, 120, 40);
        press_keys(&mut app, "ia");
        press(&mut app, KeyCode::Tab, 120, 40);
        press_keys(&mut app, "b");
        press(&mut app, KeyCode::Tab, 120, 40);
        press(&mut app, KeyCode::Tab, 120, 40);
        press_keys(&mut app, "d");
        press(&mut app, KeyCode::Esc, 120, 40);
        let rows = render(120, 40, &app);
        // 65 columns: three rules, and two cells of 29 characters with a
        // blank on each side.
        let line = "─".repeat(31);
        let cells = |left: &str, right: &str| format!("│ {left:<29} │ {right:<29} │");
        assert_eq!(text_row(&rows, 0), format!("┌{line}┬{line}┐"));
        assert_eq!(text_row(&rows, 1), cells("a", "b"));
        assert_eq!(text_row(&rows, 2), format!("├{line}┼{line}┤"));
        assert_eq!(text_row(&rows, 3), cells("", "d"));
        assert_eq!(text_row(&rows, 4), format!("└{line}┴{line}┘"));
        assert_eq!(text_row(&rows, 5).trim_end(), "uno");
        // The rules are lighter than the text they frame.
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        assert_eq!(at(0, 0).fg, TABLE_RULE);
        assert_eq!(at(32, 1).fg, TABLE_RULE);
        assert_eq!(at(2, 1).fg, INK);
        // The status bar says which cell the cursor is in.
        assert!(rows[39].contains(" │ Row 2/2 Col 2/2 "), "{}", rows[39]);

        // Selected text is marked inside its cell; the rules stay as they are.
        press_keys(&mut app, "ggV");
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        // (The cursor itself is on the "a".)
        assert_eq!(at(3, 1).bg, SELECTION);
        assert_eq!(at(34, 1).bg, SELECTION);
        assert_ne!(at(32, 1).bg, SELECTION);
        assert_eq!(at(32, 1).symbol(), "│");
        assert!(rows[39].starts_with(" NORMAL "));
    }

    #[test]
    fn spaces_that_do_not_fit_in_a_cell_do_not_rub_out_its_rule() {
        let mut app = app_with("");
        press_keys(&mut app, ":table 16");
        press(&mut app, KeyCode::Enter, 120, 40);
        // Cells one character wide. A letter and three spaces: the spaces
        // hang past the cell, over its blank and the rule.
        press_keys(&mut app, "ia   b");
        ctrl(&mut app, 'a');
        ctrl(&mut app, 'u');
        press(&mut app, KeyCode::Esc, 120, 40);
        let rows = render(120, 40, &app);
        assert!(
            text_row(&rows, 1).starts_with("│ a │   │"),
            "{}",
            text_row(&rows, 1)
        );
        assert!(
            text_row(&rows, 2).starts_with("│ b │   │"),
            "{}",
            text_row(&rows, 2)
        );
    }

    #[test]
    fn wrong_words_are_underlined_in_red() {
        let mut app = app_with("hola hla mundo");
        app.load_speller = crate::app::tests::tiny_speller;
        app.start_spelling();
        // An underlined word that is right keeps its ordinary underline.
        press_keys(&mut app, "ww");
        ctrl(&mut app, 'u');
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let cell = |col: usize| &buffer[((SHEET_X + 10 + col) as u16, TEXT_Y as u16)];
        // "hola" is right; "hla" is not.
        assert!(!cell(0).modifier.contains(Modifier::UNDERLINED));
        for col in 5..8 {
            assert!(cell(col).modifier.contains(Modifier::UNDERLINED), "{col}");
            assert_eq!(cell(col).underline_color, WRONG, "{col}");
        }
        assert!(!cell(4).modifier.contains(Modifier::UNDERLINED));
        assert!(cell(9).modifier.contains(Modifier::UNDERLINED));
        assert_ne!(cell(9).underline_color, WRONG);

        // With spelling off nothing is marked.
        app.set_spelling("off");
        let terminal = terminal_with(120, 40, &app);
        let x = (SHEET_X + 10 + 5) as u16;
        let cell = &terminal.backend().buffer()[(x, TEXT_Y as u16)];
        assert!(!cell.modifier.contains(Modifier::UNDERLINED));
    }

    #[test]
    fn the_corrections_for_a_word_are_listed_under_it() {
        // The second line is all wrong words: marks the list must cover.
        let mut app = app_with("hola hla mundo\nhla hla hla hla");
        app.load_speller = crate::app::tests::tiny_speller;
        app.start_spelling();
        press_keys(&mut app, "ggwz=");
        let options = app.corrections.clone().unwrap().options;
        assert_eq!(options[0], "hola");
        let rows = render(120, 40, &app);
        // Each correction after its number, lined up with the word.
        let word_x = SHEET_X + 10 + 5;
        for (index, option) in options.iter().enumerate() {
            let row: Vec<char> = rows[TEXT_Y + 1 + index].chars().collect();
            let shown: String = row[word_x - 3..word_x + option.chars().count() + 1]
                .iter()
                .collect();
            assert_eq!(shown, format!(" {} {option} ", index + 1));
        }
        // And after them the row that takes the word as right.
        let last: Vec<char> = rows[TEXT_Y + 1 + options.len()].chars().collect();
        let shown: String = last[word_x - 3..word_x + ADD_WORD.len() + 1]
            .iter()
            .collect();
        assert_eq!(shown, " a Add to my words ");
        assert_eq!(text_row(&rows, 2 + options.len()).trim_end(), "");
        assert_eq!(text_row(&rows, 0).trim_end(), "hola hla mundo");
        // The status bar says what the list is and how to use it.
        let numbers = format!("1-{}", options.len());
        assert!(
            rows[39].starts_with(" NORMAL  Corrections for \"hla\" "),
            "{}",
            rows[39]
        );
        assert!(
            rows[39].ends_with(&format!("  {numbers} choose  a add  F7 next  Esc cancel ")),
            "{}",
            rows[39]
        );

        // The list is a panel over the page: none of the marks of the
        // text under it show through.
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        for x in word_x - 3..word_x + 5 {
            let cell = &buffer[(x as u16, (TEXT_Y + 1) as u16)];
            assert_eq!(cell.bg, PANEL, "{x}");
            assert!(!cell.modifier.contains(Modifier::UNDERLINED), "{x}");
        }
        assert_eq!(
            buffer[((word_x - 2) as u16, (TEXT_Y + 1) as u16)].fg,
            MARKER
        );
        // Beside the list the page is as always.
        let beside = &buffer[((word_x - 4) as u16, (TEXT_Y + 1) as u16)];
        assert_eq!(beside.bg, PAPER);

        // Choosing puts the list away.
        press_keys(&mut app, "1");
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 "));
        assert_eq!(text_row(&rows, 0).trim_end(), "hola hola mundo");
        assert_eq!(text_row(&rows, 1).trim_end(), "hla hla hla hla");

        // A word with nothing like it: the list is its last row alone,
        // and the status bar says why.
        let mut app = app_with("qqqqqqqqqq");
        app.load_speller = crate::app::tests::tiny_speller;
        app.start_spelling();
        press_keys(&mut app, "z=");
        let rows = render(120, 40, &app);
        assert_eq!(
            from_column(&rows[TEXT_Y + 1], TEXT_X - 3).trim_end(),
            " a Add to my words"
        );
        assert!(rows[39].starts_with(" NORMAL  No suggestions for \"qqqqqqqqqq\" "));
        assert!(rows[39].ends_with("  a add  F7 next  Esc cancel "));
    }

    #[test]
    fn an_operator_that_waits_shows_its_key_in_the_status_bar() {
        let mut app = app_with("uno dos");
        press_keys(&mut app, "d");
        let rows = render(120, 40, &app);
        assert!(rows[39].ends_with("  d   i insert  v select  :w save  :q quit "));
        press_keys(&mut app, "g");
        let rows = render(120, 40, &app);
        assert!(rows[39].ends_with("  dg   i insert  v select  :w save  :q quit "));
        press_keys(&mut app, "g");
        let rows = render(120, 40, &app);
        assert!(rows[39].ends_with("     i insert  v select  :w save  :q quit "));
        assert!(rows[39].contains("Cut 1 paragraph"));
    }

    #[test]
    fn paragraphs_selected_whole_are_drawn_whole_and_named_in_the_status_bar() {
        let mut app = app_with("ab\n\ncd ef\ngh");
        // From the middle of "cd ef": V, then up to the empty paragraph.
        press_keys(&mut app, "jjlVk");
        let terminal = terminal_with(120, 40, &app);
        assert_eq!(backgrounds(&terminal, 0, 3), [PAPER, PAPER, PAPER]);
        // The empty paragraph shows its break; the cursor is the block on it.
        assert_eq!(backgrounds(&terminal, 1, 2), [INK, PAPER]);
        // All of "cd ef" and the break after it, wherever V was pressed.
        assert_eq!(
            backgrounds(&terminal, 2, 7),
            [
                SELECTION, SELECTION, SELECTION, SELECTION, SELECTION, SELECTION, PAPER
            ]
        );
        assert_eq!(backgrounds(&terminal, 3, 2), [PAPER, PAPER]);

        let rows = render(120, 40, &app);
        assert!(
            rows[39]
                .starts_with(" V-LINE  Page 1/1 │ Ln 2, Col 1 │ Letter │ 2 paragraphs selected")
        );
        assert!(rows[39].ends_with("y copy  d cut  Esc cancel "));
        // The ribbon has something to cut and copy.
        assert_eq!(style_of(&app, 120, 1, "Cut"), (PANEL_TEXT, PANEL));

        // One paragraph, the last of the document. `G` leaves the cursor
        // after its text, on the cell of its break.
        press_keys(&mut app, "VGV");
        let terminal = terminal_with(120, 40, &app);
        assert_eq!(
            backgrounds(&terminal, 3, 4),
            [SELECTION, SELECTION, INK, PAPER]
        );
        let rows = render(120, 40, &app);
        assert!(rows[39].contains("│ 1 paragraph selected"));
        // With `v` it is an ordinary selection again.
        press_keys(&mut app, "v");
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" VISUAL  "));
        assert!(!rows[39].contains("paragraph"));
    }

    #[test]
    fn a_selected_paragraph_break_is_shown_after_the_text() {
        let mut app = app_with("ab\n\ncd");
        press_keys(&mut app, "vjj");
        let terminal = terminal_with(120, 40, &app);
        // First line: both letters and the break after them.
        assert_eq!(
            backgrounds(&terminal, 0, 4),
            [SELECTION, SELECTION, SELECTION, PAPER]
        );
        // The empty paragraph shows its break, so it can be seen selected.
        assert_eq!(backgrounds(&terminal, 1, 2), [SELECTION, PAPER]);
        // Last line: only the letter under the cursor.
        assert_eq!(backgrounds(&terminal, 2, 2), [INK, PAPER]);
    }

    #[test]
    fn a_selection_made_while_typing_stops_at_the_bar_cursor() {
        let mut app = app_with("uno dos");
        press_keys(&mut app, "i");
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        for _ in 0..3 {
            app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT), canvas);
        }
        let mut terminal = terminal_with(120, 40, &app);
        assert_eq!(
            backgrounds(&terminal, 0, 4),
            [SELECTION, SELECTION, SELECTION, PAPER]
        );
        // The terminal's own cursor is right after the selection.
        let expected = Position::new((TEXT_X + 3) as u16, TEXT_Y as u16);
        assert_eq!(terminal.get_cursor_position().unwrap(), expected);
    }

    #[test]
    fn the_status_bar_shows_visual_mode_and_how_much_is_selected() {
        let mut app = app_with("uno dos\ntres");
        press_keys(&mut app, "vj");
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let status: String = (0..120).map(|x| buffer[(x, 39)].symbol()).collect();
        assert!(status.starts_with(" VISUAL  Page 1/1 │ Ln 2, Col 1 │ Letter │ 9 selected"));
        assert!(status.ends_with("y copy  d cut  Esc cancel "));
        assert_eq!(buffer[(1, 39)].bg, BLUE);

        // Nothing selected, nothing said about it.
        press(&mut app, KeyCode::Esc, 120, 40);
        let rows = render(120, 40, &app);
        assert!(!rows[39].contains("selected"));
    }

    // ----- Formats -----

    #[test]
    fn formats_are_drawn_with_the_terminal_s_own_bold_italic_and_underline() {
        let mut app = app_with("uno dos tres");
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        let ctrl = |app: &mut App, letter: char| {
            app.on_key(
                KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL),
                canvas,
            );
        };
        // "dos" bold, then "tres" italic and underlined.
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc, 120, 40);
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'i');
        ctrl(&mut app, 'u');
        press(&mut app, KeyCode::Esc, 120, 40);
        press_keys(&mut app, "0");

        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let modifier = |col: usize| buffer[((TEXT_X + col) as u16, TEXT_Y as u16)].modifier;
        assert_eq!(modifier(0), Modifier::empty());
        assert_eq!(modifier(3), Modifier::empty());
        assert_eq!(modifier(4), Modifier::BOLD);
        assert_eq!(modifier(6), Modifier::BOLD);
        assert_eq!(modifier(7), Modifier::empty());
        assert_eq!(modifier(8), Modifier::ITALIC | Modifier::UNDERLINED);
        // The text is where it was: formats do not move anything.
        let rows = render(120, 40, &app);
        assert!(from_column(&rows[TEXT_Y], TEXT_X).starts_with("uno dos tres "));
    }

    #[test]
    fn the_status_bar_shows_the_formats_at_the_cursor() {
        let mut app = app_with("uno dos");
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        press_keys(&mut app, "wve");
        for letter in ['b', 'u'] {
            app.on_key(
                KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL),
                canvas,
            );
        }
        press(&mut app, KeyCode::Esc, 120, 40);

        // On the bold, underlined word: its letters, each in its format.
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let status: String = (0..120).map(|x| buffer[(x, 39)].symbol()).collect();
        let start = " NORMAL  Page 1/1 │ Ln 1, Col 7 │ Letter │ BU";
        assert!(status.starts_with(start), "{status}");
        let b = start.chars().count() as u16 - 2;
        assert_eq!(buffer[(b, 39)].modifier, Modifier::BOLD);
        assert_eq!(buffer[(b + 1, 39)].modifier, Modifier::UNDERLINED);

        // On plain text nothing is shown.
        press_keys(&mut app, "0");
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 │ Ln 1, Col 1 │ Letter  "));
    }

    // ----- Alignment -----

    /// Presses Ctrl plus a letter.
    fn ctrl(app: &mut App, letter: char) {
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        app.on_key(
            KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL),
            canvas,
        );
    }

    /// One row of text as it is drawn inside the margins: 65 cells.
    fn text_row(rows: &[String], row: usize) -> String {
        from_column(&rows[TEXT_Y + row], TEXT_X)
            .chars()
            .take(65)
            .collect()
    }

    #[test]
    fn each_alignment_draws_the_line_in_its_place() {
        let mut app = app_with("uno\ndos\ntres");
        ctrl(&mut app, 'r');
        press_keys(&mut app, "j");
        ctrl(&mut app, 'e');
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0), format!("{:>65}", "uno"));
        // 62 cells of room: 31 on each side.
        assert_eq!(
            text_row(&rows, 1),
            format!("{}dos{}", " ".repeat(31), " ".repeat(31))
        );
        assert_eq!(text_row(&rows, 2), format!("{:<65}", "tres"));
    }

    #[test]
    fn a_justified_paragraph_fills_every_line_but_the_last() {
        // The first twelve words take 62 cells: three are left to share out.
        let first_words = "uno dos tres cuatro cinco seis siete ocho nueve diez once doce";
        let mut app = app_with(&format!("{first_words} trece catorce quince"));
        ctrl(&mut app, 'j');
        let rows = render(120, 40, &app);
        let first = text_row(&rows, 0);
        // The first line runs from the first cell to the last one, with
        // the same words and three more blank cells between them.
        assert!(
            first.starts_with("uno") && first.ends_with("doce"),
            "{first:?}"
        );
        assert_eq!(
            first.split_whitespace().collect::<Vec<_>>().join(" "),
            first_words
        );
        assert_eq!(
            first.matches(' ').count(),
            first_words.matches(' ').count() + 3
        );
        // The last line is left as it is.
        assert_eq!(
            text_row(&rows, 1),
            format!("{:<65}", "trece catorce quince")
        );
    }

    #[test]
    fn a_stretched_space_is_underlined_and_selected_all_along() {
        let text =
            "uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince";
        let mut app = app_with(text);
        ctrl(&mut app, 'j');
        // Select the whole first line and underline it.
        press_keys(&mut app, "v$");
        ctrl(&mut app, 'u');
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let cell = |col: usize| &buffer[((TEXT_X + col) as u16, TEXT_Y as u16)];
        let line = &app.layout.lines()[0];
        // The space before "doce" is one of those that were stretched: every
        // one of its cells is blank, underlined and colored as selected.
        let space = text.find(" doce").unwrap();
        let (first, cells) = (
            usize::from(line.col_of(space)),
            usize::from(line.cells_of(space)),
        );
        assert_eq!(cells, 2);
        for col in first..first + cells {
            assert_eq!(cell(col).symbol(), " ");
            assert_eq!(cell(col).modifier, Modifier::UNDERLINED);
            assert_eq!(cell(col).bg, SELECTION);
        }
        // The space after "uno" was not, and takes one cell.
        assert_eq!(line.cells_of(3), 1);
    }

    #[test]
    fn the_cursor_of_an_empty_right_aligned_paragraph_is_at_the_right_margin() {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('i'), 120, 40);
        ctrl(&mut app, 'r');
        let mut terminal = terminal_with(120, 40, &app);
        let expected = Position::new((TEXT_X + 65) as u16, TEXT_Y as u16);
        assert_eq!(terminal.get_cursor_position().unwrap(), expected);
        // And typing grows the line to the left of it.
        press(&mut app, KeyCode::Char('a'), 120, 40);
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0), format!("{:>65}", "a"));
    }

    #[test]
    fn the_status_bar_names_an_alignment_other_than_left() {
        let mut app = app_with("uno");
        let rows = render(120, 40, &app);
        assert!(rows[39].starts_with(" NORMAL  Page 1/1 │ Ln 1, Col 1 │ Letter  "));
        for (key, name) in [('e', "Center"), ('r', "Right"), ('j', "Justified")] {
            ctrl(&mut app, key);
            let rows = render(120, 40, &app);
            assert!(
                rows[39].contains(&format!("│ Letter │ {name}  ")),
                "{}",
                rows[39]
            );
        }
    }

    // ----- Lists -----

    /// Types text in Insert mode and goes back to Normal mode.
    fn typed(text: &str) -> App {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('i'), 120, 40);
        for character in text.chars() {
            let code = if character == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(character)
            };
            press(&mut app, code, 120, 40);
        }
        press(&mut app, KeyCode::Esc, 120, 40);
        app
    }

    #[test]
    fn items_are_drawn_pushed_in_with_their_bullet_before_them() {
        let app = typed("antes\n- uno\ndos");
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0), format!("{:<65}", "antes"));
        assert_eq!(text_row(&rows, 1), format!("{:<65}", "   • uno"));
        assert_eq!(text_row(&rows, 2), format!("{:<65}", "   • dos"));
    }

    #[test]
    fn numbers_are_drawn_with_their_dots_in_one_column() {
        let app = typed("1. a\nb\nc\nd\ne\nf\ng\nh\ni\nj");
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0), format!("{:<65}", "  1. a"));
        assert_eq!(text_row(&rows, 8), format!("{:<65}", "  9. i"));
        assert_eq!(text_row(&rows, 9), format!("{:<65}", " 10. j"));
    }

    #[test]
    fn the_lines_of_a_long_item_start_under_its_text() {
        let words = "palabra ".repeat(12);
        let app = typed(&format!("- {}", words.trim_end()));
        let rows = render(120, 40, &app);
        // 60 cells of room: seven words on the first line.
        assert_eq!(
            text_row(&rows, 0),
            format!(
                "{:<65}",
                format!("   • {}", "palabra ".repeat(7).trim_end())
            )
        );
        assert_eq!(
            text_row(&rows, 1),
            format!(
                "{:<65}",
                format!("     {}", "palabra ".repeat(5).trim_end())
            )
        );
    }

    // ----- Pictures -----

    #[test]
    fn an_image_is_drawn_with_two_colors_to_a_cell() {
        let folder = crate::app::tests::TestFolder::new("view-image");
        // Redder to the right, greener downwards, and as blue all over.
        let file = crate::app::tests::picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_with("uno");
        press_keys(&mut app, &format!(":image {file}"));
        press(&mut app, KeyCode::Enter, 120, 40);
        // (A key, so that the note about the image leaves the status bar.)
        press(&mut app, KeyCode::Esc, 120, 40);
        let rows = render(120, 40, &app);
        // Ten cells across and six rows, in front of the text that was
        // there; then its caption, still empty, and the text.
        for row in 0..6 {
            assert_eq!(text_row(&rows, row).trim_end(), "▄".repeat(10), "row {row}");
        }
        assert_eq!(text_row(&rows, 6).trim_end(), "");
        assert_eq!(text_row(&rows, 7).trim_end(), "uno");
        assert!(rows[39].contains(" │ Image 10x6 "), "{}", rows[39]);

        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        let parts = |color: Color| match color {
            Color::Rgb(red, green, blue) => (red, green, blue),
            other => panic!("not a color of the picture: {other:?}"),
        };
        // The top half of a cell is its background, the bottom half the
        // color of its character: greener, because it is further down.
        let (top, bottom) = (parts(at(4, 2).bg), parts(at(4, 2).fg));
        assert!(bottom.1 > top.1, "{top:?} {bottom:?}");
        assert_eq!((top.2, bottom.2), (160, 160));
        // Further right it is redder.
        assert!(parts(at(8, 2).bg).0 > top.0 + 60);
        // A square picture is a little short for its room, which is the
        // shape of the paper's cells: the mat shows above and below it.
        let mat = Color::Rgb(MAT_RGB[0], MAT_RGB[1], MAT_RGB[2]);
        assert_eq!(at(4, 0).bg, mat);
        assert_ne!(at(4, 0).fg, mat);
        assert_eq!(at(4, 5).fg, mat);
        // Beside the picture the paper is as it was.
        assert_eq!((at(10, 2).symbol(), at(10, 2).bg), (" ", PAPER));

        // Selected with its paragraph, it is tinted like selected text.
        press_keys(&mut app, "V");
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        let tinted = parts(at(4, 2).bg);
        assert_eq!(u16::from(tinted.2), (160 + 245) / 2);
        assert!(tinted.0 > top.0);
    }

    #[test]
    fn an_image_the_terminal_draws_is_cells_that_say_which_part_goes_where() {
        let folder = crate::app::tests::TestFolder::new("view-image-terminal");
        let file = crate::app::tests::picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_with("uno");
        app.images.found(true);
        press_keys(&mut app, &format!(":image {file}"));
        press(&mut app, KeyCode::Enter, 120, 40);
        press(&mut app, KeyCode::Esc, 120, 40);
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        let mat = Color::Rgb(MAT_RGB[0], MAT_RGB[1], MAT_RGB[2]);

        // Until the terminal has been handed the picture, blocks.
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0).trim_end(), "▄".repeat(10));

        app.prepare_pictures(canvas);
        assert!(!app.images.take_output().is_empty());
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        // Each cell is the placeholder with the marks of its row and of
        // its column in the picture (U+0305 is 0, U+030D 1, U+030E 2 and
        // U+0310 3), in the color that is the number of the picture.
        assert_eq!(at(0, 0).symbol(), "\u{10EEEE}\u{0305}\u{0305}");
        assert_eq!(at(1, 0).symbol(), "\u{10EEEE}\u{0305}\u{030D}");
        assert_eq!(at(0, 1).symbol(), "\u{10EEEE}\u{030D}\u{0305}");
        assert_eq!(at(3, 2).symbol(), "\u{10EEEE}\u{030E}\u{0310}");
        for row in 0..6 {
            for col in 0..10 {
                assert_eq!(at(col, row).symbol(), graphics::cell(row as u8, col as u8));
                assert_eq!(
                    (at(col, row).fg, at(col, row).bg),
                    (Color::Rgb(0, 0, 1), mat)
                );
            }
        }
        // Around the picture everything is as it was.
        assert_eq!((at(10, 2).symbol(), at(10, 2).bg), (" ", PAPER));
        assert_eq!(text_row(&render(120, 40, &app), 7).trim_end(), "uno");

        // Scrolled so that its first two rows are above the screen, the
        // row at the top of the canvas is still the third of the picture.
        app.scroll_row = 9;
        app.prepare_pictures(canvas);
        assert!(app.images.take_output().is_empty());
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let top = usize::from(canvas.y);
        assert_eq!(top, TEXT_Y + 2 - 9);
        assert_eq!(
            buffer[(TEXT_X as u16, top as u16)].symbol(),
            graphics::cell(2, 0)
        );
        assert_eq!(
            buffer[(TEXT_X as u16 + 9, top as u16 + 3)].symbol(),
            graphics::cell(5, 9)
        );
        // Above the canvas is the ruler, which the picture does not touch.
        assert_ne!(
            buffer[(TEXT_X as u16, top as u16 - 1)].fg,
            Color::Rgb(0, 0, 1)
        );
        app.scroll_row = 0;

        // Selected, its cells name the tinted picture, once that one has
        // been handed over; until then, tinted blocks.
        press_keys(&mut app, "V");
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0).trim_end(), "▄".repeat(10));
        app.prepare_pictures(canvas);
        assert!(!app.images.take_output().is_empty());
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize, row: usize| &buffer[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
        assert_eq!(at(3, 2).symbol(), graphics::cell(2, 3));
        assert_eq!(at(3, 2).fg, Color::Rgb(0, 0, 2));
        press(&mut app, KeyCode::Esc, 120, 40);

        // Asked for blocks, it is drawn with blocks again.
        app.images.choose(graphics::Choice::Blocks);
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0).trim_end(), "▄".repeat(10));
    }

    #[test]
    fn the_help_is_drawn_over_the_page_and_hides_what_is_on_it() {
        let folder = crate::app::tests::TestFolder::new("view-help");
        let file = crate::app::tests::picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_with("palabra");
        app.images.found(true);
        press_keys(&mut app, &format!(":image {file}"));
        press(&mut app, KeyCode::Enter, 120, 40);
        press(&mut app, KeyCode::Esc, 120, 40);
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        app.prepare_pictures(canvas);
        let has_picture = |app: &App| {
            let drawn = terminal_with(120, 40, app).backend().buffer().clone();
            drawn
                .content()
                .iter()
                .any(|cell| cell.symbol().starts_with('\u{10EEEE}'))
        };
        assert!(has_picture(&app));

        press_keys(&mut app, ":help");
        press(&mut app, KeyCode::Enter, 120, 40);
        let rows = render(120, 40, &app);
        let first = usize::from(canvas.y);
        assert_eq!(rows[first].trim(), "RETRO WRITER HELP");
        assert!(rows.iter().any(|row| row.trim() == "MODES"));
        // The last row of the page view says how to leave.
        let last = usize::from(canvas.bottom() - 1);
        assert!(
            rows[last].contains("q or :q closes the help"),
            "{:?}",
            rows[last]
        );
        // Nothing of the page shows through, and no cell of the picture
        // is left for the terminal to draw.
        assert!(!rows.iter().any(|row| row.contains("palabra")));
        assert!(!has_picture(&app));
        // The bars around it are the usual ones.
        assert!(rows[0].contains("RETRO WRITER"));
        assert!(rows[39].contains("NORMAL"));

        // Further down, the heading asked for is at the top.
        press_keys(&mut app, ":help math");
        press(&mut app, KeyCode::Enter, 120, 40);
        let rows = render(120, 40, &app);
        // The help is longer than this screen, and `G` leaves its end in
        // view: the top cannot be the heading itself if it is too near
        // the end, so it is looked for on screen.
        assert!(rows.iter().any(|row| row.trim() == "MATH"));

        press(&mut app, KeyCode::Char('q'), 120, 40);
        let rows = render(120, 40, &app);
        assert!(rows.iter().any(|row| row.contains("palabra")));
        assert!(has_picture(&app));
    }

    #[test]
    fn the_screen_drawn_for_a_terminal_that_places_images_says_where_they_go() {
        let folder = crate::app::tests::TestFolder::new("view-image-placed");
        let file = crate::app::tests::picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_with("uno");
        app.images.found_way(graphics::Way::Placed);
        press_keys(&mut app, &format!(":image {file}"));
        press(&mut app, KeyCode::Enter, 120, 40);
        press(&mut app, KeyCode::Esc, 120, 40);
        let canvas = screen(Rect::new(0, 0, 120, 40)).canvas;
        app.prepare_pictures(canvas);
        // The picture is handed over to be kept, not shown.
        let sent = String::from_utf8(app.images.take_output()).unwrap();
        assert!(sent.starts_with("\x1b_Ga=t,q=2,f=24,"), "{sent:?}");

        // The view draws the same cells as for kitty, and reading them
        // back gives the one rectangle the picture takes on the sheet.
        let mut drawn = terminal_with(120, 40, &app).backend().buffer().clone();
        let (x, y) = (TEXT_X as u16, TEXT_Y as u16);
        assert_eq!(drawn[(x, y)].symbol(), graphics::cell(0, 0));
        let placements = graphics::take_placements(&mut drawn);
        assert_eq!(
            placements,
            [graphics::Placement {
                number: 1,
                x,
                y,
                cols: 10,
                rows: 6,
                from_col: 0,
                from_row: 0,
            }]
        );
        // What goes to the terminal in those cells is the mat, blank.
        let mat = Color::Rgb(MAT_RGB[0], MAT_RGB[1], MAT_RGB[2]);
        for row in 0..6 {
            for col in 0..10 {
                let cell = &drawn[(x + col, y + row)];
                assert_eq!((cell.symbol(), cell.bg), (" ", mat), "{col},{row}");
            }
        }
        // And the terminal is told: the whole picture, 10 by 6 cells, at
        // that place.
        app.images.place(placements);
        let told = String::from_utf8(app.images.take_output()).unwrap();
        assert!(
            told.starts_with(&format!(
                "\x1b7\x1b[{};{}H\x1b_Ga=p,i=1,p=1,x=0,y=0,",
                y + 1,
                x + 1
            )),
            "{told:?}"
        );
        assert!(told.ends_with(",c=10,r=6,C=1,q=2\x1b\\\x1b8"), "{told:?}");
    }

    #[test]
    fn a_letter_with_a_mark_is_one_cell_of_the_screen() {
        let mut app = app_with("uno");
        press_keys(&mut app, ":math \\dot{q} = \\omega_n^2");
        press(&mut app, KeyCode::Enter, 120, 40);
        let terminal = terminal_with(120, 40, &app);
        let buffer = terminal.backend().buffer();
        let at = |col: usize| buffer[((TEXT_X + col) as u16, TEXT_Y as u16)].symbol();
        // The letter and the dot over it, together; then the rest, each
        // small character in a cell of its own.
        assert_eq!(at(0), "q\u{307}");
        let rest: Vec<&str> = (1..7).map(at).collect();
        assert_eq!(rest, [" ", "=", " ", "ω", "ₙ", "²"]);
        press(&mut app, KeyCode::Esc, 120, 40);
        assert!(render(120, 40, &app)[39].contains(" │ Formula 7x1 "));
    }

    #[test]
    fn the_bar_shows_the_formula_of_the_cursor_and_its_line_has_a_name() {
        let mut app = app_with("uno");
        press_keys(&mut app, ":math x = \\frac{a}{b}");
        press(&mut app, KeyCode::Enter, 120, 40);
        press(&mut app, KeyCode::Esc, 120, 40);
        // On the formula: its size, the formula as it was written, and
        // the key that opens it.
        let bar = &render(120, 40, &app)[39];
        assert!(bar.contains(" │ Formula 5x3 │ x = \\frac{a}{b} "), "{bar}");
        assert!(bar.ends_with("  Enter edit formula "), "{bar}");
        // In less room the formula is cut, and in too little it is left
        // out: the reminder stays.
        let bar = &render(90, 40, &app)[39];
        assert!(bar.contains(" │ Formula 5x3 │ x = \\frac{… "), "{bar}");
        assert!(bar.ends_with("  Enter edit formula "), "{bar}");
        let bar = &render(80, 40, &app)[39];
        assert!(!bar.contains("x ="), "{bar}");
        assert!(bar.ends_with("  Enter edit formula "), "{bar}");
        // Off the formula, the bar is the one of always.
        press_keys(&mut app, "j");
        let bar = &render(120, 40, &app)[39];
        assert!(
            bar.ends_with(":w save  :q quit ") && !bar.contains("frac"),
            "{bar}"
        );
        press_keys(&mut app, "k");

        // Enter opens the line of the formula: its name, and the formula
        // with nothing before it.
        press(&mut app, KeyCode::Enter, 120, 40);
        let bar = &render(120, 40, &app)[39];
        assert!(bar.starts_with(" FORMULA   x = \\frac{a}{b} "), "{bar}");
        assert!(bar.ends_with("  Enter apply  Esc cancel "), "{bar}");
        // A mistake is said beside it, in the color of errors.
        press_keys(&mut app, "{");
        press(&mut app, KeyCode::Enter, 120, 40);
        let bar = &render(120, 40, &app)[39];
        let line = " FORMULA   x = \\frac{a}{b}{ ";
        assert!(
            bar.starts_with(&format!("{line}   a {{ is never closed ")),
            "{bar}"
        );
        let terminal = terminal_with(120, 40, &app);
        let note = &terminal.backend().buffer()[(line.chars().count() as u16 + 3, 39)];
        assert_eq!((note.symbol(), note.fg), ("a", ERROR));
        // The next key takes it away.
        press(&mut app, KeyCode::Backspace, 120, 40);
        assert!(!render(120, 40, &app)[39].contains("never closed"));
    }

    #[test]
    fn a_formula_is_drawn_with_its_characters_in_ink() {
        let mut app = app_with("uno");
        press_keys(&mut app, ":math x = \\frac{a}{b}");
        press(&mut app, KeyCode::Enter, 120, 40);
        press(&mut app, KeyCode::Esc, 120, 40);
        let rows = render(120, 40, &app);
        // Three rows of formula, in front of the text that was there;
        // then its caption, still empty, and the text.
        assert_eq!(text_row(&rows, 0).trim_end(), "    a");
        assert_eq!(text_row(&rows, 1).trim_end(), "x = ─");
        assert_eq!(text_row(&rows, 2).trim_end(), "    b");
        assert_eq!(text_row(&rows, 3).trim_end(), "");
        assert_eq!(text_row(&rows, 4).trim_end(), "uno");
        assert!(rows[39].contains(" │ Formula 5x3 "), "{}", rows[39]);

        let colors = |app: &App, col: usize, row: usize| {
            let terminal = terminal_with(120, 40, app);
            let cell = &terminal.backend().buffer()[((TEXT_X + col) as u16, (TEXT_Y + row) as u16)];
            (cell.fg, cell.bg)
        };
        // Ink on paper, the blanks of the formula included.
        assert_eq!(colors(&app, 4, 1), (INK, PAPER));
        assert_eq!(colors(&app, 0, 0), (INK, PAPER));
        // Selected with its paragraph, its room has the color of the
        // selection.
        press_keys(&mut app, "V");
        assert_eq!(colors(&app, 4, 1), (INK, SELECTION));
        assert_eq!(colors(&app, 0, 0), (INK, SELECTION));
        press(&mut app, KeyCode::Esc, 120, 40);

        // Centered with Ctrl+E, like any paragraph: 60 cells of margin
        // shared on both sides.
        app.on_key(
            KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL),
            screen(Rect::new(0, 0, 120, 40)).canvas,
        );
        let rows = render(120, 40, &app);
        assert_eq!(
            text_row(&rows, 1).trim_end(),
            format!("{}x = ─", " ".repeat(30))
        );

        // A terminal that draws images is handed nothing for a formula:
        // it is characters there too.
        app.images.found(true);
        app.prepare_pictures(screen(Rect::new(0, 0, 120, 40)).canvas);
        assert!(app.images.take_output().is_empty());
        let rows = render(120, 40, &app);
        assert_eq!(
            text_row(&rows, 1).trim_end(),
            format!("{}x = ─", " ".repeat(30))
        );
    }

    #[test]
    fn the_file_names_tab_found_are_shown_after_the_command_line() {
        let (_folder, path) = crate::app::tests::folder_of_files("view-tab");
        let mut app = app_with("hola");
        // A command that takes a file says what Tab is for.
        press_keys(&mut app, ":e ");
        let bar = &render(120, 40, &app)[39];
        assert!(bar.ends_with("Tab files  Enter run  Esc cancel "), "{bar}");
        press_keys(&mut app, &format!("{path}inf"));
        press(&mut app, KeyCode::Tab, 200, 40);
        let bar = &render(200, 40, &app)[39];
        let line = format!(" COMMAND  :e {path}informe ");
        assert!(
            bar.starts_with(&format!("{line}   informe-2.fodt   informe.odt ")),
            "{bar}"
        );
        // The one that is in the line is brighter than the others.
        let column =
            |name: &str| (line.chars().count() + bar[line.len()..].find(name).unwrap()) as u16;
        let terminal = terminal_with(200, 40, &app);
        assert_eq!(
            terminal.backend().buffer()[(column("informe-2"), 39)].fg,
            SOFT
        );
        press(&mut app, KeyCode::Tab, 200, 40);
        let bar = &render(200, 40, &app)[39];
        let line = format!(" COMMAND  :e {path}informe-2.fodt ");
        assert!(bar.starts_with(&format!("{line}   informe-2.fodt   informe.odt ")));
        let column =
            |name: &str| (line.chars().count() + bar[line.len()..].find(name).unwrap()) as u16;
        let terminal = terminal_with(200, 40, &app);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(column("informe-2"), 39)].fg, BRIGHT);
        assert_eq!(buffer[(column("informe.odt"), 39)].fg, SOFT);

        // None is said too.
        press_keys(&mut app, "x");
        press(&mut app, KeyCode::Tab, 200, 40);
        let bar = &render(200, 40, &app)[39];
        assert!(bar.contains("fodtx    no file starts with that "), "{bar}");
        // A command that takes none has the reminder it had.
        let mut app = app_with("hola");
        press_keys(&mut app, ":bold");
        let bar = &render(120, 40, &app)[39];
        assert!(bar.ends_with("   Enter run  Esc cancel ") && !bar.contains("Tab"));
    }

    #[test]
    fn only_the_file_names_that_fit_are_shown_and_the_chosen_one_is_among_them() {
        let bar = Style::new();
        let shown = |names: &[&str], chosen, room| -> String {
            file_names(names, chosen, room, bar)
                .iter()
                .map(|span| span.content.to_string())
                .collect()
        };
        let names = ["uno.odt", "dos.odt", "tres.odt"];
        assert_eq!(shown(&names, None, 40), "   uno.odt   dos.odt   tres.odt");
        // With less room, the first ones and a mark for the rest.
        assert_eq!(shown(&names, None, 30), "   uno.odt   dos.odt   …");
        assert_eq!(shown(&names, Some(1), 30), "   uno.odt   dos.odt   …");
        // The chosen one is always there: the list starts with it.
        assert_eq!(shown(&names, Some(2), 30), "   tres.odt");
        assert_eq!(shown(&names, Some(1), 16), "   dos.odt   …");
        // With no room, nothing.
        assert_eq!(shown(&names, None, 3), "");
        assert_eq!(shown(&[], None, 40), "   no file starts with that");
        assert_eq!(shown(&[], None, 10), "");
    }

    #[test]
    fn a_long_command_line_shows_the_part_around_its_cursor() {
        let mut app = app_with("hola");
        let line = "abcdefghij".repeat(4);
        press_keys(&mut app, &format!(":{line}"));
        // In 40 columns, the badge and the colon leave 29 cells: the
        // end of the line, with the cursor after it.
        let rows = render(40, 20, &app);
        let bar: Vec<char> = rows[19].chars().collect();
        assert_eq!(bar.len(), 40);
        let shown: String = bar[11..].iter().collect();
        assert_eq!(shown, format!("…{} ", &line[13..]));
        let terminal = terminal_with(40, 20, &app);
        assert_eq!(terminal.backend().buffer()[(39, 19)].bg, BAR_TEXT);

        // At its start, the start shows, and the cursor is a block on
        // the first character.
        press(&mut app, KeyCode::Home, 40, 20);
        let rows = render(40, 20, &app);
        let shown: String = rows[19].chars().skip(11).collect();
        assert_eq!(shown, format!("{}…", &line[..28]));
        let terminal = terminal_with(40, 20, &app);
        let first = &terminal.backend().buffer()[(11, 19)];
        assert_eq!((first.symbol(), first.bg, first.fg), ("a", BAR_TEXT, BAR));

        // In the middle of a short line, the block is on its character.
        let mut app = app_with("hola");
        press_keys(&mut app, ":bold");
        press(&mut app, KeyCode::Left, 120, 40);
        let terminal = terminal_with(120, 40, &app);
        let on = &terminal.backend().buffer()[(14, 39)];
        assert_eq!((on.symbol(), on.bg), ("d", BAR_TEXT));
        assert!(render(120, 40, &app)[39].starts_with(" COMMAND  :bold "));
    }

    #[test]
    fn an_image_that_cannot_be_read_still_shows_the_room_it_takes() {
        use retro_core::document::{Change, ParagraphStyle};
        use retro_core::picture::{Picture, PictureId};
        // A paragraph that names a picture the document does not have.
        let mut document = Document::from_text(PageSetup::letter(), "pie");
        let picture = Picture {
            id: PictureId(7),
            cols: 8,
            rows: 2,
        };
        document.apply(Change::Restyle {
            paragraph: 0,
            from: ParagraphStyle::default(),
            to: ParagraphStyle {
                picture: Some(picture),
                ..ParagraphStyle::default()
            },
        });
        let app = App::with_document(document);
        assert!(app.preview(picture).is_none());
        let rows = render(120, 40, &app);
        assert_eq!(text_row(&rows, 0).trim_end(), "░".repeat(8));
        assert_eq!(text_row(&rows, 1).trim_end(), "░".repeat(8));
        assert_eq!(text_row(&rows, 2).trim_end(), "pie");
    }
}
