//! The state of the program and how input changes it.
//!
//! The view (`view.rs`) only reads `App`. The functions in this file are the
//! only code that changes it. Which key runs which command is decided by the
//! table in `keymap.rs`; this file says what each command does.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::text::Span;
use retro_core::document::{
    Alignment, Attribute, Change, Document, Format, Fragment, List, ParagraphStyle, TextPosition,
    even_widths, fits_one_cell,
};
use retro_core::history::History;
use retro_core::layout::Layout;
use retro_core::page::PageSetup;
use retro_core::picture::{Picture, PictureData, PictureId, cells_for, natural_cols};
use retro_math::Drawing;
use retro_odf::FileFormat;
use retro_picture::Preview;
use retro_spell::Speller;

use crate::complete::{self, Wanted};
use crate::graphics::{Choice, Images, Terminal};
use crate::help;
use crate::keymap::{self, Command, Key, Lookup, Operator};
use crate::ribbon::{Button, Strip, Tab};
use crate::view::{self, MAT_RGB, PAPER_RGB, SELECTION_RGB, Screen, Spot, Viewport};

/// Cells scrolled by one notch of the mouse wheel.
const WHEEL_STEP: usize = 3;
/// Two clicks on the same character within this time are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// What the keyboard does at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Keys are commands.
    Normal,
    /// Keys are text.
    Insert,
    /// Keys are commands, and moving the cursor selects text.
    Visual,
    /// Keys go to the `:` command line at the bottom of the screen.
    Command,
}

/// Corrections on offer for a wrong word (see `App::offer_corrections`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Corrections {
    /// Where the wrong word starts and ends.
    start: TextPosition,
    end: TextPosition,
    /// The wrong word.
    pub word: String,
    /// The words to choose from, at most nine: one for each digit. There
    /// may be none: the list still offers to take the word as right.
    pub options: Vec<String>,
}

/// The most rows a table can be made with at once. More can be added.
const MOST_ROWS: usize = 100;

/// What is said when a command for the picture of the cursor finds none.
const NOT_ON_AN_IMAGE: &str = "The cursor is not on an image. :image FILE puts one in";
const NOT_ON_A_FORMULA: &str = "The cursor is not on a formula. :math FORMULA puts one in";
const ON_A_FORMULA: &str =
    "This is a formula: :math opens it to change it, and :math del takes it away";

/// The most corrections offered at once: one for each digit from 1 to 9.
const MOST_CORRECTIONS: u16 = 9;
/// The last row of the list of corrections: it takes the word as right.
pub const ADD_WORD: &str = "Add to my words";
/// The key that chooses that row.
pub const ADD_WORD_KEY: char = 'a';
/// Cells of the list of corrections before each word: an empty one, the
/// number, and another empty one.
const CORRECTION_LEAD: u16 = 3;

/// What an operator acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The characters from the first position up to, not including, the
    /// second.
    Text(TextPosition, TextPosition),
    /// Whole paragraphs, from the first to the last.
    Paragraphs(usize, usize),
}

/// What the line at the bottom of the screen is being typed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// A command, after the `:`.
    Command,
    /// A formula, written in LaTeX: a new one to put in at the cursor, or
    /// the one of the cursor, to be written again in its place.
    Formula { in_place: bool },
}

/// The names Tab found for the file being typed in the command line.
/// They last while Tab goes through them: any other key forgets them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Completion {
    /// Where the name starts in the command line, and where it ends now:
    /// how many characters are before each place.
    start: usize,
    end: usize,
    /// Every name that fits, written whole. None at all is also an
    /// answer, and it is shown as one.
    options: Vec<String>,
    /// Which of them is in the line. `None` while the line has only what
    /// they all start with.
    chosen: Option<usize>,
}

/// A note for the user, shown in the status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    /// Errors and warnings are shown in a different color.
    pub is_error: bool,
}

/// Everything the program knows at a given moment.
pub struct App {
    pub document: Document,
    /// Where every line of the document falls on paper. Rebuilt after each edit.
    pub layout: Layout,
    /// Every change made to the document, for undo and redo.
    history: History,
    /// Where the next character will be typed.
    pub cursor: TextPosition,
    /// The column the cursor returns to when moving up and down through
    /// shorter lines. Forgotten as soon as the cursor moves any other way.
    desired_col: Option<u16>,
    /// The fixed end of the selection, while there is one. The cursor is the
    /// end that moves. Only Visual and Insert mode ever have a selection.
    pub anchor: Option<TextPosition>,
    /// Whether the selection is of whole paragraphs, the way `V` selects.
    /// It only means something while there is a selection.
    pub lines: bool,
    /// The text last copied or cut, with its formats.
    clipboard: Fragment,
    /// Whether the clipboard holds whole paragraphs (`yy`, `dd`, `V`).
    /// `p` then puts them in as paragraphs, not inside one.
    clipboard_lines: bool,
    /// The text this program last sent to the system clipboard. While the
    /// system clipboard still holds it, nobody else has copied anything,
    /// and pasting uses our own copy, which has the formats.
    own_text: Option<String>,
    /// The spell checker, once its dictionaries have been read.
    pub speller: Option<Speller>,
    /// Whether wrong words are marked.
    pub spelling: bool,
    /// Reads the dictionaries of the languages named, or of the usual ones
    /// when none is named. `main.rs` plugs in the one that reads the
    /// system's; the tests plug in tiny dictionaries.
    pub load_speller: fn(&[&str]) -> Result<Speller, String>,
    /// The corrections on offer for a wrong word, while the program waits
    /// for the number of one of them or a click on it (`z=`).
    pub corrections: Option<Corrections>,
    /// The help, when it is open in place of the page: the line of it at
    /// the top of the screen (see `help.rs`).
    pub help: Option<usize>,
    /// The pictures on the pages, made small enough to draw: one for
    /// each picture at each size it has been shown in. `None` for one
    /// whose file turned out to be damaged, or is not there.
    previews: HashMap<(PictureId, u8, u8), Option<Preview>>,
    /// The formulas on the pages, each drawn with characters.
    formulas: HashMap<PictureId, Drawing>,
    /// The pictures handed to the terminal for it to draw in real
    /// pixels, where the terminal can (see `graphics.rs`).
    pub images: Images,
    /// Reads the text on the system clipboard, if there is a way to.
    /// `main.rs` plugs the real thing in; the tests plug in a pretend one.
    pub read_clipboard: fn() -> Option<String>,
    /// Copied text that has not been handed to the system clipboard yet.
    copied: Option<String>,
    /// Where the text was when the left mouse button went down, while it is
    /// held. Dragging away from there selects.
    drag_from: Option<TextPosition>,
    /// When and where the last click was, to recognize a double click.
    last_click: Option<(Instant, TextPosition, u8)>,
    /// The format chosen for what will be typed next, when one has been
    /// chosen with Ctrl+B and the like. Otherwise new text looks like the
    /// text it is typed next to. Forgotten when the cursor moves away.
    pen: Option<Format>,
    pub mode: Mode,
    /// The tab of the ribbon whose buttons are showing.
    pub tab: Tab,
    /// Whether the ribbon is showing the letter of each button and waiting
    /// for one to be typed: what Space does in Normal and Visual mode.
    pub menu: bool,
    /// Whether the command line was opened from Visual mode. The selection
    /// then stays in place, so that a command such as `:bold` can act on it.
    command_from_visual: bool,
    /// The keys typed so far of a command that takes several, such as `gg`.
    pub pending: Vec<Key>,
    /// The operator that is waiting for its movement: `d`, `c` or `y` was
    /// pressed in Normal mode and the next command says how far it reaches.
    pub operator: Option<Operator>,
    /// What has been typed after the `:` in Command mode.
    pub command_line: String,
    /// Where in the command line the next character goes: how many
    /// characters are before it.
    pub command_cursor: usize,
    /// What the line is for: a command or a formula.
    pub prompt: Prompt,
    /// What is wrong with the formula in the line: shown beside it until
    /// the next key.
    pub prompt_note: Option<String>,
    /// The line last run from the command line, which the Up key brings
    /// back: to fix a formula that had a mistake, for one.
    last_command: String,
    /// The file names Tab is going through in the command line.
    completion: Option<Completion>,
    /// The last note for the user. It goes away with the next key press.
    pub message: Option<Message>,
    /// The file the document is saved in, once it has one.
    pub file: Option<PathBuf>,
    /// The PDF file this document was last exported to. Exporting to it
    /// again replaces it without asking.
    exported: Option<PathBuf>,
    /// What the file had that the document does not hold (tables, bold...).
    /// While this is not empty, saving over the file would destroy it.
    pub lost: Vec<String>,
    /// Whether the text differs from what was last saved.
    pub modified: bool,
    /// How far the view is scrolled, in cells.
    pub scroll_col: usize,
    pub scroll_row: usize,
    /// Set to `false` to leave the event loop.
    pub running: bool,
}

impl App {
    /// A new program with an empty document on US Letter paper.
    pub fn new() -> Self {
        Self::with_document(Document::new(PageSetup::letter()))
    }

    /// A new program showing an existing document, cursor at its start.
    pub fn with_document(document: Document) -> Self {
        let layout = Layout::new(&document);
        let mut app = Self {
            document,
            layout,
            history: History::new(),
            cursor: TextPosition::default(),
            desired_col: None,
            anchor: None,
            lines: false,
            clipboard: Fragment::default(),
            clipboard_lines: false,
            own_text: None,
            speller: None,
            spelling: false,
            load_speller: |_| Err("No dictionaries to check spelling with".to_string()),
            corrections: None,
            help: None,
            previews: HashMap::new(),
            formulas: HashMap::new(),
            images: Images::new(),
            read_clipboard: || None,
            copied: None,
            drag_from: None,
            last_click: None,
            pen: None,
            mode: Mode::Normal,
            tab: Tab::default(),
            menu: false,
            command_from_visual: false,
            pending: Vec::new(),
            operator: None,
            command_line: String::new(),
            command_cursor: 0,
            prompt: Prompt::Command,
            prompt_note: None,
            last_command: String::new(),
            completion: None,
            message: None,
            file: None,
            exported: None,
            lost: Vec::new(),
            modified: false,
            scroll_col: 0,
            scroll_row: 0,
            running: true,
        };
        app.refresh_previews();
        app
    }

    // ----- Help -----

    /// `:help` opens the help in place of the page, at the top or at the
    /// part that tells about `word`.
    fn open_help(&mut self, word: &str) {
        match help::topic(word) {
            Some(line) => self.help = Some(line),
            None => self.show_error(format!(
                "No help for {word}. :help alone opens it at the top"
            )),
        }
    }

    /// The last line of the help that can be at the top of the screen:
    /// the one that leaves its end at the bottom. The last row of the
    /// page view says how to move and leave.
    fn last_help_line(canvas: Rect) -> usize {
        let rows = usize::from(canvas.height.saturating_sub(1)).max(1);
        help::count().saturating_sub(rows)
    }

    /// With the help open the keys move through it, as through a text
    /// that cannot be changed: `j` and `k` a line, Space and `b` a page,
    /// `g` and `G` to the ends. `q` and Esc put it away, and so does
    /// `:q`, which is how its window is closed in vim.
    fn on_help_key(&mut self, event: KeyEvent, canvas: Rect) {
        let Some(top) = self.help else {
            return;
        };
        let page = usize::from(canvas.height.saturating_sub(2)).max(1);
        let last = Self::last_help_line(canvas);
        let top = match event.code {
            KeyCode::Char(':') => {
                self.open_command_line("");
                return;
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                self.help = None;
                return;
            }
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Enter => top + 1,
            KeyCode::Char('k') | KeyCode::Up => top.saturating_sub(1),
            KeyCode::Char(' ' | 'f' | 'd') | KeyCode::PageDown => top + page,
            KeyCode::Char('b' | 'u') | KeyCode::PageUp => top.saturating_sub(page),
            KeyCode::Char('g') | KeyCode::Home => 0,
            KeyCode::Char('G') | KeyCode::End => last,
            _ => top,
        };
        self.help = Some(top.min(last));
    }

    // ----- Keyboard -----

    /// Reacts to one key press. `canvas` is where the sheets are drawn on screen.
    pub fn on_key(&mut self, event: KeyEvent, canvas: Rect) {
        // A note stays on screen only until the next key.
        self.message = None;

        if self.mode == Mode::Command {
            self.on_command_line_key(event);
            // A command can leave the cursor far from where it was: an
            // image that did not fit on the page takes its caption to
            // the next one. The view goes after it.
            if self.mode != Mode::Command {
                self.reveal_cursor(canvas);
            }
            return;
        }
        if self.help.is_some() {
            self.on_help_key(event, canvas);
            return;
        }
        if self.menu {
            self.on_menu_key(event, canvas);
            return;
        }
        if let Some(corrections) = self.corrections.take() {
            self.on_correction_key(event, corrections, canvas);
            self.reveal_cursor(canvas);
            return;
        }
        let Some(key) = Key::from_event(event) else {
            return;
        };

        self.pending.push(key);
        match keymap::lookup(self.mode, &self.pending) {
            Lookup::Found(command) => {
                self.pending.clear();
                match self.operator.take() {
                    // The command an operator was waiting for.
                    Some(operator) => {
                        self.operate(operator, command);
                        self.reveal_cursor(canvas);
                    }
                    None => self.run(command, Key::selects(event), canvas),
                }
            }
            // The start of a longer command such as `gg`: wait for the rest.
            Lookup::Prefix => {}
            Lookup::NotFound => {
                let was_sequence = self.pending.len() > 1;
                self.pending.clear();
                // Keys that mean nothing end an operator's wait.
                self.operator = None;
                if was_sequence {
                    // `g` followed by `j` is not a command, but `j` alone is.
                    self.on_key(event, canvas);
                } else if self.mode == Mode::Insert
                    && let Some(character) = key.text()
                {
                    self.type_char(character);
                    self.reveal_cursor(canvas);
                }
            }
        }
    }

    /// Does what a command says. Every way of giving a command (a key or a
    /// button of the ribbon) ends up here.
    ///
    /// With `select`, a command that moves the cursor selects the text it
    /// moves over: that is what holding Shift means.
    pub fn run(&mut self, command: Command, select: bool, canvas: Rect) {
        // One screenful, keeping one row of context.
        let page_jump = isize::try_from(canvas.height.saturating_sub(1).max(1)).unwrap_or(1);
        let paragraph_len = self.document.paragraphs()[self.cursor.paragraph].len();

        // One undo takes back a whole run of typing. Corrections and new
        // paragraphs are part of typing; any other command ends the run.
        let is_typing = matches!(
            command,
            Command::DeleteBefore | Command::DeleteAfter | Command::NewParagraph
        );
        if !is_typing {
            self.history.close_step();
        }

        if command.is_motion() && self.settle_selection(command, select) {
            // Dropping the selection already put the cursor in its place.
            self.reveal_cursor(canvas);
            return;
        }

        match command {
            Command::Left => self.move_to(self.document.position_before(self.cursor)),
            Command::Right => self.move_to(self.document.position_after(self.cursor)),
            Command::Up => self.move_lines(-1),
            Command::Down => self.move_lines(1),
            Command::LineStart => self.move_to_column(0),
            Command::LineEnd => self.move_to_column(u16::MAX),
            Command::PageUp => self.move_lines(-page_jump),
            Command::PageDown => self.move_lines(page_jump),
            Command::WordForward => self.move_to(self.document.next_word_start(self.cursor)),
            Command::WordBack => self.move_to(self.document.previous_word_start(self.cursor)),
            Command::WordEnd => self.move_to(self.document.word_end(self.cursor)),
            Command::DocumentStart => self.move_to(TextPosition::default()),
            Command::DocumentEnd => self.move_to(self.document.end()),

            // As in vim, `v` and `V` each start their kind of selection,
            // switch to it from the other kind, and end their own.
            Command::Visual => {
                if self.mode == Mode::Visual && !self.lines {
                    self.drop_selection();
                } else {
                    self.start_selection();
                    self.lines = false;
                }
            }
            Command::VisualLines => {
                if self.mode == Mode::Visual && self.lines {
                    self.drop_selection();
                } else {
                    self.start_selection();
                    self.lines = true;
                }
            }
            Command::SelectAll => {
                self.lines = false;
                self.anchor = Some(TextPosition::default());
                if self.mode == Mode::Normal {
                    self.mode = Mode::Visual;
                }
                self.move_to(self.document.end());
            }
            Command::SwapEnds => {
                if let Some(anchor) = self.anchor {
                    self.anchor = Some(self.cursor);
                    self.move_to(anchor);
                }
            }

            Command::NormalMode => self.set_mode(Mode::Normal),
            Command::Insert => self.set_mode(Mode::Insert),
            Command::Append => {
                if self.cursor.offset < paragraph_len {
                    self.move_to(self.document.position_after(self.cursor));
                }
                self.set_mode(Mode::Insert);
            }
            // In a table, the line that `o` and `O` open is a row.
            Command::OpenBelow | Command::OpenAbove if self.is_in_table() => {
                let below = command == Command::OpenBelow;
                let row = self.document.row_insertion(self.cursor.paragraph, below);
                self.make_all(&row.changes, row.end);
                self.set_mode(Mode::Insert);
            }
            Command::OpenBelow => {
                let end = TextPosition::new(self.cursor.paragraph, paragraph_len);
                self.make(self.document.paragraph_break(end));
                self.set_mode(Mode::Insert);
            }
            Command::OpenAbove => {
                // Splitting at the start leaves an empty paragraph in place
                // and pushes the text down; the cursor stays on the empty
                // one. (A picture goes down with its text.)
                let start = TextPosition::new(self.cursor.paragraph, 0);
                let changes = self.document.opening_above(start.paragraph);
                self.make_all(&changes, start);
                self.set_mode(Mode::Insert);
            }
            Command::OpenCommandLine => self.open_command_line(""),
            Command::Menu => {
                // Always from the Home tab, so that a letter means the same
                // button whatever tab was left open with the mouse.
                self.tab = Tab::Home;
                self.menu = true;
            }

            Command::NewParagraph => {
                // The new paragraph goes on in the format being typed.
                let format = self.replacement_format();
                // Over a selection, Enter replaces it with the break.
                let replaced = self.delete_selection();
                let paragraph = &self.document.paragraphs()[self.cursor.paragraph];
                if paragraph.cell().is_some() {
                    // A cell is one paragraph and cannot be cut in two:
                    // Enter goes on to the cell below.
                    self.history.close_step();
                    self.leave_cell_down();
                } else if !replaced && paragraph.is_empty() && paragraph.list().is_some() {
                    // Enter on an empty item is how a list is ended: the
                    // item turns into an ordinary paragraph.
                    self.history.close_step();
                    self.unlist_paragraph();
                } else {
                    // In a list, the new paragraph is the next item.
                    self.make(self.document.paragraph_break(self.cursor));
                }
                self.pen = Some(format);
                // Each paragraph typed can be undone on its own.
                self.history.close_step();
            }
            // With something selected, every key that deletes deletes that.
            Command::DeleteBefore => {
                // Correcting a mistake does not change the format being
                // typed, even if the last formatted letter is deleted.
                let format = self.typing_format();
                let changes = self.document.backspace(self.cursor);
                let paragraph = &self.document.paragraphs()[self.cursor.paragraph];
                let is_item = paragraph.list().is_some();
                let has_picture = paragraph.picture().is_some();
                if self.delete_selection() {
                    // Done: the selection was what there was to delete.
                } else if self.cursor.offset == 0 && is_item {
                    // At the start of an item, the first thing to go is its
                    // bullet or its number. The text stays where it is.
                    self.history.close_step();
                    self.unlist_paragraph();
                    self.history.close_step();
                } else if self.cursor.offset == 0 && has_picture {
                    // At the start of a caption, what is before the cursor
                    // is the picture: it goes, and the cursor stays.
                    self.history.close_step();
                    self.make_all(&changes, self.cursor);
                    self.history.close_step();
                } else if !changes.is_empty() {
                    // The cursor ends up where the deleted thing was.
                    let cursor = self.document.position_before(self.cursor);
                    self.make_all(&changes, cursor);
                    if self.mode == Mode::Insert {
                        self.pen = Some(format);
                    }
                }
            }
            Command::DeleteAfter => {
                let changes = self.document.delete(self.cursor);
                // A picture taken away is undone on its own, not along
                // with the letters deleted before it.
                let takes_picture = matches!(changes.as_slice(), [Change::Restyle { .. }]);
                if !self.delete_selection() && !changes.is_empty() {
                    if takes_picture {
                        self.history.close_step();
                    }
                    self.make_all(&changes, self.cursor);
                    if takes_picture {
                        self.history.close_step();
                    }
                }
            }
            Command::DeleteChar => {
                // Unlike Delete, `x` never joins paragraphs.
                let changes = self.document.delete(self.cursor);
                if !self.delete_selection() && self.cursor.offset < paragraph_len {
                    self.make_all(&changes, self.cursor);
                }
            }
            Command::Undo => {
                self.drop_selection();
                match self.history.undo(&mut self.document) {
                    Some(cursor) => self.after_change(cursor),
                    None => self.show_info("Nothing to undo".to_string()),
                }
            }
            Command::Redo => {
                self.drop_selection();
                match self.history.redo(&mut self.document) {
                    Some(cursor) => self.after_change(cursor),
                    None => self.show_info("Nothing to redo".to_string()),
                }
            }

            Command::Copy => {
                self.copy();
            }
            Command::Cut => {
                self.cut();
            }
            Command::NextCell => self.go_to_cell(true),
            Command::PreviousCell => self.go_to_cell(false),
            Command::InsertTable if self.is_in_table() => {
                self.show_info("A table cannot go inside another table".to_string());
            }
            Command::InsertTable => self.open_command_line("table "),
            Command::InsertImage if self.is_in_table() => {
                self.show_info("An image cannot go inside a table".to_string());
            }
            Command::InsertImage => self.open_command_line("image "),
            Command::InsertFormula if self.is_in_table() => {
                self.show_info("A formula cannot go inside a table".to_string());
            }
            Command::InsertFormula => self.open_formula_line("", false),
            // Enter where there is no formula does nothing.
            Command::EditFormula => {
                if let Some(source) = self.formula_at_cursor() {
                    self.open_formula_line(&source, true);
                }
            }
            Command::AddRow => self.change_rows(""),
            Command::DeleteRow => self.change_rows("del"),
            Command::AddColumn => self.change_columns(""),
            Command::DeleteColumn => self.change_columns("del"),
            Command::NextMisspelled => self.go_to_misspelled(true),
            Command::PreviousMisspelled => self.go_to_misspelled(false),
            Command::Suggest => self.offer_corrections(canvas),
            Command::CheckSpelling => self.check_spelling(false, canvas),
            Command::AddWord => self.add_word(),
            Command::Operator(operator) => self.operator = Some(operator),
            Command::CutToLineEnd => self.operate(Operator::Cut, Command::LineEnd),
            Command::ChangeToLineEnd => self.operate(Operator::Change, Command::LineEnd),
            Command::CopyParagraph => {
                let paragraph = self.cursor.paragraph;
                self.keep_paragraphs(paragraph, paragraph, "Copied");
            }
            Command::Change => {
                // What is typed in its place looks like what was there.
                let format = self.replacement_format();
                if let Some((first, last)) = self.selected_paragraphs() {
                    // Paragraphs selected whole leave one empty paragraph
                    // to type in, as `cc` leaves an empty line in vim.
                    self.keep_paragraphs(first, last, "Cut");
                    self.empty_paragraphs(first, last);
                    self.set_mode(Mode::Insert);
                    self.pen = Some(format);
                } else if self.cut() {
                    self.set_mode(Mode::Insert);
                    self.pen = Some(format);
                }
            }
            Command::Bold => self.toggle_format(Attribute::Bold),
            Command::Italic => self.toggle_format(Attribute::Italic),
            Command::Underline => self.toggle_format(Attribute::Underline),
            Command::AlignLeft => self.align(Alignment::Left),
            Command::AlignCenter => self.align(Alignment::Center),
            Command::AlignRight => self.align(Alignment::Right),
            Command::Justify => self.align(Alignment::Justified),
            Command::Bullets => self.toggle_list(List::Bullets),
            Command::Numbers => self.toggle_list(List::Numbers),
            Command::Paste | Command::PasteAfter => {
                // What another program copied last comes first: it is
                // newer than anything copied here.
                if let Some(text) = self.outside_text() {
                    self.paste_text(&text, command == Command::PasteAfter);
                } else if self.clipboard.paragraph_count() == 0 {
                    // Where the system clipboard cannot be read, text from
                    // other programs still has a way in (see `on_paste`).
                    self.show_info(
                        "Nothing to paste. From other programs, Ctrl+Shift+V also pastes"
                            .to_string(),
                    );
                } else if self.clipboard_lines {
                    let fragment = self.clipboard.clone();
                    self.paste_paragraphs(&fragment, command == Command::PasteAfter);
                } else {
                    let fragment = self.clipboard.clone();
                    self.paste(&fragment, command == Command::PasteAfter);
                }
            }

            Command::Save => {
                if self.file.is_some() {
                    self.save("", false);
                } else {
                    // No name yet: open the command line ready to type one.
                    self.open_command_line("w ");
                }
            }
            Command::SaveAs => self.open_command_line("w "),
            Command::Open => self.open_command_line("e "),
            Command::ExportPdf => {
                if self.file.is_some() {
                    self.export_pdf("", false);
                } else {
                    // No name to take the PDF's from: ask for one.
                    self.open_command_line("pdf ");
                }
            }
            Command::Quit => self.quit(false),
        }

        if !matches!(command, Command::DeleteBefore | Command::DeleteAfter) {
            self.history.close_step();
        }
        self.reveal_cursor(canvas);
    }

    /// Types one character at the cursor, in place of the selection if there
    /// is one.
    fn type_char(&mut self, character: char) {
        if !fits_one_cell(character) {
            return;
        }
        let format = self.replacement_format();
        if self.selection().is_some() {
            // Replacing is one step for undo: the text comes back whole.
            self.history.close_step();
        }
        // Also when nothing is selected: a selection that was started and
        // has nothing in it yet must not go on to take in what is typed.
        self.delete_selection();
        if let Some(change) = self.document.typing(self.cursor, character, format) {
            self.make(change);
        }
        if character == ' ' {
            self.start_list_if_asked();
        }
    }

    // ----- Lists -----

    /// Makes the paragraphs the selection touches, or the one the cursor is
    /// in, items of a list of the given kind. If they all are already, it
    /// takes them out of the list instead. The selection stays.
    fn toggle_list(&mut self, list: List) {
        let (first, last) = self.touched_paragraphs();
        let list = if self.document.all_listed(first, last, Some(list)) {
            None
        } else {
            Some(list)
        };
        let changes = self.document.listing(first, last, list);
        if !changes.is_empty() {
            // Making a list does not change the format chosen for typing.
            let pen = self.pen;
            self.make_all(&changes, self.cursor);
            self.pen = pen;
        } else if self.is_in_table() {
            self.show_info("The cells of a table cannot be a list".to_string());
        }
    }

    /// Takes the paragraph of the cursor out of its list.
    fn unlist_paragraph(&mut self) {
        let paragraph = self.cursor.paragraph;
        let changes = self.document.listing(paragraph, paragraph, None);
        self.make_all(&changes, self.cursor);
    }

    /// Starts a list when a paragraph has just been begun with the marks
    /// people type for one: `- ` or `* ` for bullets, `1. ` or `1) ` for
    /// numbers. The marks are taken out, since the list draws its own.
    ///
    /// This is a step of its own for undo: undoing once gives back the marks
    /// as they were typed, for the times when they were meant as text.
    fn start_list_if_asked(&mut self) {
        let paragraph = &self.document.paragraphs()[self.cursor.paragraph];
        // An item cannot start another list, and a cell is never an item.
        if paragraph.list().is_some() || paragraph.cell().is_some() {
            return;
        }
        let typed: String = paragraph.chars()[..self.cursor.offset].iter().collect();
        let list = match typed.as_str() {
            "- " | "* " => List::Bullets,
            "1. " | "1) " => List::Numbers,
            _ => return,
        };
        let start = TextPosition::new(self.cursor.paragraph, 0);
        let mut changes = self.document.removal(start, self.cursor);
        changes.extend(
            self.document
                .listing(start.paragraph, start.paragraph, Some(list)),
        );
        self.history.close_step();
        self.make_all(&changes, start);
        self.history.close_step();
    }

    /// The first and the last of the paragraphs that a command about whole
    /// paragraphs acts on: those the selection touches, or the one the
    /// cursor is in.
    fn touched_paragraphs(&self) -> (usize, usize) {
        match self.selection() {
            Some((start, end)) => {
                // A selection that ends right at the start of a paragraph
                // does not reach into it.
                let stops_before = end.offset == 0 && end.paragraph > start.paragraph;
                (start.paragraph, end.paragraph - usize::from(stops_before))
            }
            None => (self.cursor.paragraph, self.cursor.paragraph),
        }
    }

    // ----- Formats -----

    /// How the next character typed will look: the format chosen with
    /// Ctrl+B and the like if one was, otherwise the format of the character
    /// before the cursor. At the start of a paragraph, where there is none
    /// before, it is the one after.
    pub fn typing_format(&self) -> Format {
        if let Some(format) = self.pen {
            return format;
        }
        let before = self.cursor.offset.checked_sub(1).and_then(|offset| {
            self.document
                .format_at(TextPosition::new(self.cursor.paragraph, offset))
        });
        before
            .or_else(|| self.document.format_at(self.cursor))
            .unwrap_or_default()
    }

    /// The format for text that is about to go in: over a selection, the
    /// format of its first character, as in Word; otherwise the format
    /// being typed.
    fn replacement_format(&self) -> Format {
        self.selection()
            .and_then(|(start, _)| self.document.format_at(start))
            .unwrap_or_else(|| self.typing_format())
    }

    /// The format to show in the status bar and on the ribbon: what is
    /// about to be typed in Insert mode, and the character under the cursor
    /// otherwise. At the end of a paragraph, where the cursor is left after
    /// typing, that is the last character.
    pub fn format_at_cursor(&self) -> Format {
        if self.mode == Mode::Insert {
            return self.typing_format();
        }
        let len = self.document.paragraphs()[self.cursor.paragraph].len();
        let offset = self.cursor.offset.min(len.saturating_sub(1));
        self.document
            .format_at(TextPosition::new(self.cursor.paragraph, offset))
            .unwrap_or_default()
    }

    /// Switches bold, italic or underline on or off.
    ///
    /// It acts on the selection, which stays selected so that several
    /// formats can be given one after another. With nothing selected it acts
    /// on the word under the cursor in Normal mode, and on what will be
    /// typed next in Insert mode.
    fn toggle_format(&mut self, attribute: Attribute) {
        let (start, end, on) = match self.selection() {
            // As in Word: if all of the selection has the format, take it
            // away; if only part or none has it, give it to all.
            Some((start, end)) => {
                let on = !self.document.has_attribute(start, end, attribute);
                (start, end, on)
            }
            None if self.mode == Mode::Insert => {
                let format = self.typing_format();
                self.pen = Some(format.with(attribute, !format.has(attribute)));
                return;
            }
            // Also as in Word: the character under the cursor decides for
            // its whole word. On a bold word, bold goes away, even when the
            // comma that follows the word was never bold.
            None => {
                let (start, end) = self.document.word_at(self.cursor);
                (start, end, !self.format_at_cursor().has(attribute))
            }
        };
        let changes = self.document.formatting(start, end, attribute, on);
        if changes.is_empty() {
            self.show_info("Nothing to format here".to_string());
        } else {
            self.make_all(&changes, self.cursor);
        }
    }

    /// How the paragraph of the cursor is aligned.
    pub fn alignment_at_cursor(&self) -> Alignment {
        self.document.paragraphs()[self.cursor.paragraph].alignment()
    }

    /// Aligns the paragraphs the selection touches, or the one the cursor is
    /// in. Asking for the alignment they all have already puts them back to
    /// the left, as in Word. The selection stays.
    fn align(&mut self, alignment: Alignment) {
        let (first, last) = self.touched_paragraphs();
        let alignment = if self.document.all_aligned(first, last, alignment) {
            Alignment::Left
        } else {
            alignment
        };
        let changes = self.document.aligning(first, last, alignment);
        if !changes.is_empty() {
            // Aligning does not change the format chosen for typing.
            let pen = self.pen;
            self.make_all(&changes, self.cursor);
            self.pen = pen;
        }
    }

    /// Text pasted by the terminal itself (Ctrl+Shift+V in most of them):
    /// this is how text from other programs comes in.
    pub fn on_paste(&mut self, text: &str, canvas: Rect) {
        // The help is not a text to write in.
        if self.help.is_some() && self.mode != Mode::Command {
            return;
        }
        self.close_menu();
        self.operator = None;
        self.corrections = None;
        self.message = None;
        self.pending.clear();
        if self.mode == Mode::Command {
            // A command line is one line of plain characters.
            let line = text.lines().next().unwrap_or("");
            for character in line.chars().filter(|character| !character.is_control()) {
                self.type_in_command_line(character);
            }
            return;
        }
        // Text from outside has no format of its own: it takes the format
        // of the place it lands in.
        let (fragment, skipped) = Fragment::from_text(text, self.replacement_format());
        self.paste(&fragment, false);
        if skipped > 0 {
            self.show_error(format!(
                "Left out {} that do not fit in one cell",
                counted(skipped, "character")
            ));
        }
        self.reveal_cursor(canvas);
    }

    // ----- Selection and clipboard -----

    /// The selected text as a range: where it starts, and the position just
    /// after its last character. `None` when nothing is selected.
    pub fn selection(&self) -> Option<(TextPosition, TextPosition)> {
        let anchor = self.anchor?;
        if let Some((first, last)) = self.selected_paragraphs() {
            // All the text of the paragraphs. (Empty ones have none: see
            // `selected_paragraphs` for what works on those too.)
            let start = TextPosition::new(first, 0);
            let end = TextPosition::new(last, self.document.paragraphs()[last].len());
            return (start < end).then_some((start, end));
        }
        let (start, end) = if anchor <= self.cursor {
            (anchor, self.cursor)
        } else {
            (self.cursor, anchor)
        };
        // The block cursor of Visual mode sits on a character, and that
        // character is selected too. The bar cursor of Insert mode sits
        // between two characters, so the selection stops at it.
        let on_a_character =
            self.mode == Mode::Visual || (self.mode == Mode::Command && self.command_from_visual);
        let end = if on_a_character {
            self.document.position_after(end)
        } else {
            end
        };
        (start < end).then_some((start, end))
    }

    /// The paragraphs selected whole, first and last, when the selection
    /// was started with `V`. `None` for any other selection, and for none.
    pub fn selected_paragraphs(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let is_visual =
            self.mode == Mode::Visual || (self.mode == Mode::Command && self.command_from_visual);
        (self.lines && is_visual).then(|| {
            let (a, b) = (anchor.paragraph, self.cursor.paragraph);
            self.whole_rows(a.min(b), a.max(b))
        })
    }

    /// The paragraphs `first..=last`, widened to take whole every table
    /// row they touch. What vim does to lines is done here to paragraphs,
    /// and in a table to rows: `dd` takes a row, `yy` copies it, `V`
    /// selects it. A cell alone is not a line of anything.
    fn whole_rows(&self, first: usize, last: usize) -> (usize, usize) {
        let first = self.document.row_of(first).map_or(first, |row| row.start);
        let last = self.document.row_of(last).map_or(last, |row| row.end - 1);
        (first, last)
    }

    /// Whether the cursor is in a cell of a table.
    pub fn is_in_table(&self) -> bool {
        self.document.row_of(self.cursor.paragraph).is_some()
    }

    /// What to draw as selected. The same range as `selection`, except
    /// that paragraphs selected whole reach past the end of the last one,
    /// so that its paragraph break is drawn selected too and an empty
    /// paragraph can be seen to be selected.
    pub fn highlight(&self) -> Option<(TextPosition, TextPosition)> {
        match self.selected_paragraphs() {
            Some((first, last)) => {
                let past = self.document.paragraphs()[last].len() + 1;
                Some((TextPosition::new(first, 0), TextPosition::new(last, past)))
            }
            None => self.selection(),
        }
    }

    /// Starts selecting from the cursor, unless a selection is under way.
    /// From Normal mode that means entering Visual mode; Insert mode keeps
    /// typing and selects the way Word does.
    fn start_selection(&mut self) {
        if self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
        if self.mode == Mode::Normal {
            self.mode = Mode::Visual;
        }
    }

    /// Forgets the selection; the text stays. Visual mode ends with it.
    fn drop_selection(&mut self) {
        self.anchor = None;
        self.lines = false;
        if self.mode == Mode::Visual {
            self.mode = Mode::Normal;
        }
    }

    /// Changes mode. Neither the selection nor a format chosen for typing
    /// survives a change of mode.
    fn set_mode(&mut self, mode: Mode) {
        self.anchor = None;
        self.lines = false;
        self.pen = None;
        self.mode = mode;
    }

    /// Gets the selection ready for a command that moves the cursor: starts
    /// one, lets it stretch, or drops it. Returns `true` when dropping it
    /// has already put the cursor where the command wanted.
    fn settle_selection(&mut self, command: Command, select: bool) -> bool {
        if select || self.mode == Mode::Visual {
            self.start_selection();
            return false;
        }
        // A plain movement drops the selection. As in Word, Left and Right
        // then leave the cursor at that end of what was selected.
        let ends = self.selection();
        self.anchor = None;
        match (command, ends) {
            (Command::Left, Some((start, _))) => {
                self.move_to(start);
                true
            }
            (Command::Right, Some((_, end))) => {
                self.move_to(end);
                true
            }
            _ => false,
        }
    }

    /// Removes the selected text, if any, as part of the current undo step,
    /// and ends the selection. Returns whether there was text to remove.
    fn delete_selection(&mut self) -> bool {
        if let Some((first, last)) = self.selected_paragraphs() {
            self.remove_paragraphs(first, last);
            return true;
        }
        let selection = self.selection();
        self.drop_selection();
        let Some((start, end)) = selection else {
            return false;
        };
        let changes = self.document.removal(start, end);
        self.make_all(&changes, start);
        true
    }

    /// Copies the selection. Returns whether there was one.
    fn copy(&mut self) -> bool {
        if let Some((first, last)) = self.selected_paragraphs() {
            self.keep_paragraphs(first, last, "Copied");
            self.drop_selection();
            self.move_to(TextPosition::new(first, 0));
            return true;
        }
        let Some((start, end)) = self.selection() else {
            self.show_info("Nothing selected".to_string());
            return false;
        };
        self.keep(self.document.fragment_between(start, end), "Copied");
        // As in vim, copying ends Visual mode with the cursor at the start.
        // In Insert mode the selection stays, as in Word.
        if self.mode == Mode::Visual {
            self.drop_selection();
            self.move_to(start);
        }
        true
    }

    /// Copies the selection and removes it. Returns whether there was one.
    fn cut(&mut self) -> bool {
        if let Some((first, last)) = self.selected_paragraphs() {
            self.keep_paragraphs(first, last, "Cut");
            self.remove_paragraphs(first, last);
            return true;
        }
        let Some((start, end)) = self.selection() else {
            self.show_info("Nothing selected".to_string());
            return false;
        };
        self.keep(self.document.fragment_between(start, end), "Cut");
        self.delete_selection();
        true
    }

    /// Puts text on the clipboard: ours, which keeps the formats, and on
    /// its way to the system's, which gets the plain text.
    fn keep(&mut self, fragment: Fragment, verb: &str) {
        let count = counted(fragment.len(), "character");
        self.show_info(format!("{verb} {count}"));
        self.copied = Some(fragment.text());
        self.own_text = self.copied.clone();
        self.clipboard = fragment;
        self.clipboard_lines = false;
    }

    /// Puts the whole paragraphs `first..=last` on the clipboard, marked
    /// as paragraphs so that `p` puts them back in as paragraphs.
    fn keep_paragraphs(&mut self, first: usize, last: usize, verb: &str) {
        let (first, last) = self.whole_rows(first, last);
        let fragment = self.document.paragraphs_fragment(first, last);
        // In a table what is counted is rows, not their cells.
        let count = match self.document.table_of(first) {
            Some(table) if table.paragraphs().contains(&last) => {
                counted((last + 1 - first) / table.columns(), "row")
            }
            _ => counted(fragment.paragraph_count(), "paragraph"),
        };
        self.show_info(format!("{verb} {count}"));
        // Outside, whole lines end in a line break: other programs, vim
        // among them, take that to mean lines and not a piece of one.
        self.copied = Some(format!("{}\n", fragment.text()));
        self.own_text = self.copied.clone();
        self.clipboard = fragment;
        self.clipboard_lines = true;
    }

    /// The text on the system clipboard, when it was put there by another
    /// program. `None` when it cannot be read, when it is empty, and when
    /// it is what this program copied last: then our own copy is the one
    /// to paste, because it keeps formats and styles.
    fn outside_text(&self) -> Option<String> {
        (self.read_clipboard)()
            .filter(|text| !text.is_empty() && self.own_text.as_ref() != Some(text))
    }

    /// Pastes plain text that another program copied. It has no format of
    /// its own, so it takes the format of the place it lands in.
    ///
    /// Text that ends in a line break was copied as whole lines (`yy` in
    /// vim, for one). Outside Insert mode it goes in the way our own whole
    /// paragraphs do: below or above the paragraph of the cursor.
    fn paste_text(&mut self, text: &str, after: bool) {
        let format = self.replacement_format();
        let whole_lines = text
            .strip_suffix("\r\n")
            .or_else(|| text.strip_suffix('\n'))
            .filter(|lines| !lines.is_empty() && self.mode != Mode::Insert);
        let skipped = match whole_lines {
            Some(lines) => {
                // New paragraphs like the one of the cursor: centered if
                // it is centered, items of its list if it is one.
                let (fragment, skipped) = Fragment::from_text(lines, format);
                let style = self.document.paragraphs()[self.cursor.paragraph].style();
                self.paste_paragraphs(&fragment.in_style(style), after);
                skipped
            }
            None => {
                let (fragment, skipped) = Fragment::from_text(text, format);
                self.paste(&fragment, after);
                skipped
            }
        };
        if skipped > 0 {
            self.show_error(format!(
                "Left out {} that do not fit in one cell",
                counted(skipped, "character")
            ));
        }
    }

    /// Takes the whole paragraphs `first..=last` out of the document, as
    /// one step for undo, and ends the selection. The cursor goes to the
    /// start of the paragraph that takes their place.
    fn remove_paragraphs(&mut self, first: usize, last: usize) {
        let (first, last) = self.whole_rows(first, last);
        self.drop_selection();
        self.history.close_step();
        let changes = self.document.paragraphs_removal(first, last);
        // If they were the last of the document, the cursor ends up on
        // the paragraph that is the last one now.
        self.make_all(&changes, TextPosition::new(first, 0));
        self.history.close_step();
    }

    /// Empties the paragraphs `first..=last` into one empty paragraph and
    /// ends the selection, as part of the current step for undo.
    fn empty_paragraphs(&mut self, first: usize, last: usize) {
        let (first, last) = self.whole_rows(first, last);
        self.drop_selection();
        let changes = self.document.paragraphs_emptying(first, last);
        self.make_all(&changes, TextPosition::new(first, 0));
    }

    /// Hands over the text copied since the last call, if any. `main.rs`
    /// passes it to the terminal, which owns the system clipboard.
    pub fn take_copied(&mut self) -> Option<String> {
        self.copied.take()
    }

    /// Puts a fragment into the document in place of the selection, or at
    /// the cursor when nothing is selected. With `after` it goes after the
    /// character under the cursor instead, which is what `p` does.
    fn paste(&mut self, fragment: &Fragment, after: bool) {
        // Replacing and putting in are one step for undo.
        self.history.close_step();
        match self.selected_paragraphs() {
            // Over paragraphs selected whole, the text gets a paragraph of
            // its own: it is not glued to the paragraph that follows.
            Some((first, last)) => self.empty_paragraphs(first, last),
            None => {
                self.delete_selection();
            }
        }

        let paragraph_len = self.document.paragraphs()[self.cursor.paragraph].len();
        let at = if after && self.cursor.offset < paragraph_len {
            TextPosition::new(self.cursor.paragraph, self.cursor.offset + 1)
        } else {
            self.cursor
        };
        let insertion = self.document.insertion(at, fragment);
        if !insertion.changes.is_empty() {
            // `p` leaves the cursor on the last character put in, so that
            // pressing it again carries on from there.
            let end = insertion.end;
            let cursor = if after && end.offset > 0 {
                TextPosition::new(end.paragraph, end.offset - 1)
            } else {
                end
            };
            self.make_all(&insertion.changes, cursor);
        }
        self.history.close_step();
    }

    // ----- Tables -----

    /// Puts a table in at the cursor: what `:table` does. The argument is
    /// its size, columns first: `3x4`, `3 4`, or `3` alone for two rows.
    /// With nothing, three columns and two rows.
    fn insert_table(&mut self, argument: &str) {
        let numbers: Result<Vec<usize>, _> = argument
            .split(|character: char| "xX×*,".contains(character) || character.is_whitespace())
            .filter(|number| !number.is_empty())
            .map(str::parse)
            .collect();
        let (columns, rows) = match numbers.as_deref() {
            Ok([]) => (3, 2),
            Ok([columns]) => (*columns, 2),
            Ok([columns, rows]) => (*columns, *rows),
            _ => (0, 0),
        };
        if columns == 0 || rows == 0 || rows > MOST_ROWS {
            self.show_error("Usage: :table COLUMNS ROWS, as in :table 3x4".to_string());
            return;
        }
        if self.is_in_table() {
            self.show_error("A table cannot go inside another table".to_string());
            return;
        }
        // Columns of the same width that fill the page from margin to
        // margin.
        let room = self.document.page.text_area().cols;
        let Some(widths) = even_widths(columns, room) else {
            let most = (1..=usize::from(room))
                .take_while(|&count| even_widths(count, room).is_some())
                .last()
                .unwrap_or(0);
            self.show_error(format!("Too many columns: at most {most} fit on the page"));
            return;
        };
        self.drop_selection();
        self.history.close_step();
        let table = self.document.table_insertion(self.cursor, &widths, rows);
        self.make_all(&table.changes, table.end);
        self.history.close_step();
        self.show_info(format!(
            "Table of {} and {}. Tab goes to the next cell",
            counted(columns, "column"),
            counted(rows, "row")
        ));
    }

    /// Adds a column to the table of the cursor, or takes one away: what
    /// `:col` does. With nothing after it, a column after the one the
    /// cursor is in; with `before`, one before it; with `del`, that
    /// column goes, text and all. Either way the columns that there are
    /// then share the width of the page.
    fn change_columns(&mut self, argument: &str) {
        let Some(table) = self.document.table_of(self.cursor.paragraph) else {
            self.show_error("The cursor is not in a table".to_string());
            return;
        };
        let here = self.cursor.paragraph;
        let columns = table.columns();
        let (change, note) = match argument {
            "" | "after" | "right" => (
                self.document.column_insertion(here, true),
                format!("Column added: {} now", counted(columns + 1, "column")),
            ),
            "before" | "left" => (
                self.document.column_insertion(here, false),
                format!("Column added: {} now", counted(columns + 1, "column")),
            ),
            "del" | "delete" if columns == 1 => (
                self.document.column_removal(here),
                "Table removed with its only column".to_string(),
            ),
            "del" | "delete" => (
                self.document.column_removal(here),
                format!("Column removed: {} left", counted(columns - 1, "column")),
            ),
            _ => {
                self.show_error("Usage: :col, :col before or :col del".to_string());
                return;
            }
        };
        if change.changes.is_empty() {
            // The one thing that cannot be done is a column too many.
            self.show_error(format!(
                "No room for another column: the page holds {columns} at most"
            ));
            return;
        }
        self.drop_selection();
        self.history.close_step();
        self.make_all(&change.changes, change.end);
        self.history.close_step();
        self.show_info(note);
    }

    /// Adds a row to the table of the cursor, or takes one away: what
    /// `:row` does, for those who do not use `o`, `O` and `dd`. With
    /// nothing after it, a row below that of the cursor; with `above`,
    /// one above it; with `del`, that row goes.
    fn change_rows(&mut self, argument: &str) {
        let here = self.cursor.paragraph;
        let Some(row) = self.document.row_of(here) else {
            self.show_error("The cursor is not in a table".to_string());
            return;
        };
        match argument {
            "" | "below" | "after" | "above" | "before" => {
                let below = !matches!(argument, "above" | "before");
                let added = self.document.row_insertion(here, below);
                self.drop_selection();
                self.history.close_step();
                self.make_all(&added.changes, added.end);
                self.history.close_step();
            }
            // Unlike `dd`, this leaves the clipboard as it was.
            "del" | "delete" => self.remove_paragraphs(row.start, row.end - 1),
            _ => self.show_error("Usage: :row, :row above or :row del".to_string()),
        }
    }

    /// Where the cursor goes when it enters a cell from another: after
    /// its text while typing, to go on writing in it; at its start
    /// otherwise.
    fn cell_entry(&self, paragraph: usize) -> TextPosition {
        let offset = match self.mode {
            Mode::Insert => self.document.paragraphs()[paragraph].len(),
            _ => 0,
        };
        TextPosition::new(paragraph, offset)
    }

    /// Goes to the next cell of the table, or to the one before: what Tab
    /// and Shift+Tab do. After the last cell of a table, Tab adds a row
    /// and goes to its first cell, so that a table can be filled without
    /// knowing beforehand how long it will be. Outside a table, nothing.
    fn go_to_cell(&mut self, forward: bool) {
        let here = self.cursor.paragraph;
        let Some(table) = self.document.table_of(here) else {
            return;
        };
        // While typing, the selection is not carried from cell to cell.
        if self.mode == Mode::Insert {
            self.drop_selection();
        }
        let cells = table.paragraphs();
        if forward && here + 1 < cells.end {
            self.move_to(self.cell_entry(here + 1));
        } else if forward {
            // A selection does not live through a change of the document.
            self.drop_selection();
            self.history.close_step();
            let row = self.document.row_insertion(here, true);
            self.make_all(&row.changes, row.end);
            self.history.close_step();
        } else if here > cells.start {
            self.move_to(self.cell_entry(here - 1));
        }
    }

    /// Goes from a cell to the one below it: what Enter does in a table.
    /// From the last row it leaves the table, for the paragraph after it;
    /// if the table ends the document, that paragraph is made first, so
    /// that there is always a way to go on writing below a table.
    fn leave_cell_down(&mut self) {
        let here = self.cursor.paragraph;
        let Some(row) = self.document.row_of(here) else {
            return;
        };
        let column = here - row.start;
        if let Some(below) = self.document.row_of(row.end) {
            let cell = below.start + column.min(below.len() - 1);
            self.move_to(self.cell_entry(cell));
        } else if row.end < self.document.paragraphs().len() {
            self.move_to(self.cell_entry(row.end));
        } else {
            let last = row.end - 1;
            let change = Change::Split {
                at: TextPosition::new(last, self.document.paragraphs()[last].len()),
                second: ParagraphStyle::default(),
            };
            self.make_and_go(change, TextPosition::new(row.end, 0));
            self.history.close_step();
        }
    }

    // ----- Pictures -----

    /// What `:image` does. With the name of a file, puts that picture in
    /// at the cursor, at its natural size or as many cells across as the
    /// number after the name says. With only a number, gives that width
    /// to the picture of the paragraph the cursor is in; with `del`, takes
    /// that picture away and leaves its caption. With nothing, says what
    /// the picture there is.
    fn image(&mut self, argument: &str) {
        let here = self.cursor.paragraph;
        let current = self.document.paragraphs()[here].picture();
        // What `:image` does to the picture of the cursor is for images.
        // A formula has commands of its own.
        if self.formula_of(here).is_some() {
            match argument {
                "del" | "delete" => return self.math("del", false),
                "" => return self.show_error(ON_A_FORMULA.to_string()),
                _ if argument.parse::<u16>().is_ok() => {
                    return self.show_error(ON_A_FORMULA.to_string());
                }
                _ => {}
            }
        }
        if let Ok(cols) = argument.parse::<u16>() {
            self.resize_image(cols);
            return;
        }
        match (argument, current) {
            ("", Some(picture)) => {
                let file = self.document.picture_data(picture.id).map_or_else(
                    || "its file is missing".to_string(),
                    |data| {
                        let kind = data.kind().name();
                        format!("{kind}, {} x {} pixels", data.width(), data.height())
                    },
                );
                self.show_info(format!(
                    "Image of {} by {} cells ({file}). :image {} makes it wider",
                    picture.cols,
                    picture.rows,
                    u16::from(picture.cols) + 10
                ));
            }
            ("", None) => {
                self.show_error(
                    "Usage: :image FILE, or :image FILE 40 for 40 cells across".to_string(),
                );
            }
            ("del" | "delete", Some(_)) => {
                self.drop_selection();
                self.history.close_step();
                if let Some(change) = self.document.picture_removal(here) {
                    self.make_and_go(change, self.cursor);
                }
                self.history.close_step();
                self.show_info("Image removed. Its caption stays, as ordinary text".to_string());
            }
            ("del" | "delete", None) => {
                self.show_error(NOT_ON_AN_IMAGE.to_string());
            }
            _ => self.insert_image(argument),
        }
    }

    /// Puts the picture of a file in at the cursor. `argument` is the name
    /// of the file and, if a number follows it, how many cells across the
    /// picture is to be.
    fn insert_image(&mut self, argument: &str) {
        if self.is_in_table() {
            self.show_error("An image cannot go inside a table".to_string());
            return;
        }
        // A last word that is a number is the width; the rest is the
        // name, which may have spaces of its own and quotes around it.
        let (name, wanted) = match argument.rsplit_once(char::is_whitespace) {
            Some((name, number)) => match number.parse::<u16>() {
                Ok(cols) => (name.trim_end(), Some(cols)),
                Err(_) => (argument, None),
            },
            None => (argument, None),
        };
        let name = name
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or(name);
        let path = typed_path(name, home_folder().as_deref());
        let (data, was_turned) = match retro_picture::load(&path) {
            Ok(loaded) => (loaded.picture, loaded.was_turned),
            Err(problem) => {
                self.show_error(problem);
                return;
            }
        };
        let cols = wanted.unwrap_or_else(|| natural_cols(data.width()));
        let (cols, rows) = cells_for(data.width(), data.height(), cols, self.most_image_cells());
        // Drawing it now is also how a damaged file is found out, before
        // anything of it is in the document.
        let preview = match Preview::new(&data, cols.into(), rows.into(), PAPER_RGB, MAT_RGB) {
            Ok(preview) => preview,
            Err(problem) => {
                self.show_error(problem);
                return;
            }
        };
        let id = self.document.add_picture(Arc::new(data));
        self.previews.insert((id, cols, rows), Some(preview));

        self.drop_selection();
        self.history.close_step();
        let put = self
            .document
            .picture_insertion(self.cursor, Picture { id, cols, rows });
        self.make_all(&put.changes, put.end);
        self.history.close_step();
        // A photograph that the camera had noted to be shown turned was
        // turned for good: worth saying, since it is not the file as it
        // came any more.
        let turned = if was_turned { ", turned upright" } else { "" };
        self.show_info(format!(
            "Image of {cols} by {rows} cells{turned}. Its caption is written here; :image {} changes its width",
            if cols > 30 { 30 } else { 40 }
        ));
    }

    /// `:math`, followed by a formula written in LaTeX, puts the formula in
    /// at the cursor; `:math!` writes it in place of the formula of the
    /// cursor. Alone, `:math` opens the formula of the cursor to be
    /// changed, and `:math del` takes it away.
    fn math(&mut self, argument: &str, in_place: bool) {
        let here = self.cursor.paragraph;
        let current = self.formula_of(here);
        match (argument, current) {
            // The line opens with the formula as it was written, ready
            // to be mended and written back with Enter.
            ("", Some(source)) => self.open_formula_line(&source, true),
            ("", None) => {
                self.show_error(
                    "Usage: :math FORMULA, written as in LaTeX: :math x = \\frac{a}{b}".to_string(),
                );
            }
            ("del" | "delete", Some(_)) => {
                self.drop_selection();
                self.history.close_step();
                if let Some(change) = self.document.picture_removal(here) {
                    self.make_and_go(change, self.cursor);
                }
                self.history.close_step();
                self.show_info("Formula removed. Its caption stays, as ordinary text".to_string());
            }
            ("del" | "delete", None) => self.show_error(NOT_ON_A_FORMULA.to_string()),
            (_, None) if in_place => self.show_error(NOT_ON_A_FORMULA.to_string()),
            (source, _) => self.put_formula(source, in_place),
        }
    }

    /// Draws a formula and puts it in the document: at the cursor, or in
    /// place of the formula the cursor is on.
    fn put_formula(&mut self, source: &str, in_place: bool) {
        if !in_place && self.is_in_table() {
            self.show_error("A formula cannot go inside a table".to_string());
            return;
        }
        // Drawing it is how a mistake in it is found, before anything of
        // it is in the document. The Up key brings the line back.
        let drawing = match retro_math::draw(source) {
            Ok(drawing) => drawing,
            Err(problem) => {
                self.show_error(format!(
                    "Formula: {problem}. (: and the Up key bring it back)"
                ));
                return;
            }
        };
        let (most_cols, most_rows) = self.most_image_cells();
        let size = (
            u8::try_from(drawing.cols()).ok(),
            u8::try_from(drawing.rows().len()).ok(),
        );
        let (cols, rows) = match size {
            (Some(cols), Some(rows))
                if u16::from(cols) <= most_cols && u16::from(rows) <= most_rows =>
            {
                (cols, rows)
            }
            _ => {
                self.show_error(format!(
                    "The formula takes {} by {} cells, and the page has room for {most_cols} by {most_rows}",
                    drawing.cols(),
                    drawing.rows().len()
                ));
                return;
            }
        };
        let id = self
            .document
            .add_picture(Arc::new(PictureData::of_formula(source)));
        self.formulas.insert(id, drawing);
        let picture = Picture { id, cols, rows };

        self.drop_selection();
        self.history.close_step();
        if in_place {
            match self
                .document
                .picture_replacement(self.cursor.paragraph, picture)
            {
                Some(change) => {
                    self.make_and_go(change, self.cursor);
                    self.show_info(format!("Formula of {cols} by {rows} cells"));
                }
                None => self.show_info("The formula is that already".to_string()),
            }
        } else {
            let put = self.document.picture_insertion(self.cursor, picture);
            self.make_all(&put.changes, put.end);
            self.show_info(format!(
                "Formula of {cols} by {rows} cells. Enter on its line opens it to change it"
            ));
        }
        self.history.close_step();
    }

    /// Makes the picture of the paragraph of the cursor `cols` cells
    /// across, keeping its proportions.
    fn resize_image(&mut self, cols: u16) {
        let here = self.cursor.paragraph;
        let Some(picture) = self.document.paragraphs()[here].picture() else {
            self.show_error(NOT_ON_AN_IMAGE.to_string());
            return;
        };
        let Some(data) = self.document.picture_data(picture.id) else {
            self.show_error("The file of this image is missing: it cannot be measured".to_string());
            return;
        };
        let (cols, rows) = cells_for(data.width(), data.height(), cols, self.most_image_cells());
        match self.document.picture_resizing(here, cols, rows) {
            Some(change) => {
                self.drop_selection();
                self.history.close_step();
                self.make_and_go(change, self.cursor);
                self.history.close_step();
                self.show_info(format!("Image of {cols} by {rows} cells"));
            }
            None => self.show_info(format!("The image is {cols} by {rows} cells already")),
        }
    }

    /// The most cells across and rows down a picture can take: the width
    /// of the text, and a page less the first line of the caption, which
    /// goes on the same page.
    fn most_image_cells(&self) -> (u16, u16) {
        let area = self.document.page.text_area();
        (area.cols, area.rows.saturating_sub(1))
    }

    /// Makes sure there is a preview of every picture on the pages, at
    /// the size it has there. A picture is read when it is first shown at
    /// a size, and never again for that size.
    fn refresh_previews(&mut self) {
        for placed in self.layout.pictures() {
            let Picture { id, cols, rows } = placed.picture;
            let data = self.document.picture_data(id);
            // A formula is drawn with characters, once for all its sizes:
            // it has only the one.
            if let Some(source) = data.and_then(|data| data.formula()) {
                if !self.formulas.contains_key(&id)
                    && let Ok(drawing) = retro_math::draw(source)
                {
                    self.formulas.insert(id, drawing);
                }
                continue;
            }
            self.previews.entry((id, cols, rows)).or_insert_with(|| {
                Preview::new(data?, cols.into(), rows.into(), PAPER_RGB, MAT_RGB).ok()
            });
        }
    }

    /// The drawing of a formula. `None` for a picture that is not one,
    /// or for a formula that cannot be read.
    pub fn formula_drawing(&self, picture: Picture) -> Option<&Drawing> {
        self.formulas.get(&picture.id)
    }

    /// The text of the formula of a paragraph, as it was written.
    fn formula_of(&self, paragraph: usize) -> Option<String> {
        let picture = self.document.paragraphs().get(paragraph)?.picture()?;
        let source = self.document.picture_data(picture.id)?.formula()?;
        Some(source.to_string())
    }

    /// The preview of a picture at the size it has on the page. `None` if
    /// the picture could not be read.
    pub fn preview(&self, picture: Picture) -> Option<&Preview> {
        self.previews
            .get(&(picture.id, picture.cols, picture.rows))?
            .as_ref()
    }

    /// Whether the picture of a paragraph is part of what is selected:
    /// its paragraph is selected whole, or the selection runs over the
    /// start of its caption, where the picture is.
    pub fn is_picture_selected(&self, paragraph: usize) -> bool {
        if let Some((first, last)) = self.selected_paragraphs() {
            return (first..=last).contains(&paragraph);
        }
        let caption = TextPosition::new(paragraph, 0);
        self.selection()
            .is_some_and(|(start, end)| start.paragraph < paragraph && caption < end)
    }

    /// Hands the terminal the pictures that are about to be drawn, if
    /// it is one that draws pictures itself. Called before every draw;
    /// what it leaves waiting in `images` has to be written to the
    /// terminal before the screen is.
    pub fn prepare_pictures(&mut self, canvas: Rect) {
        if !self.images.is_on() {
            return;
        }
        let viewport = self.viewport(canvas);
        let in_view: Vec<(Picture, bool)> = self
            .layout
            .pictures()
            .iter()
            // A formula is characters: there is nothing to hand over.
            .filter(|placed| self.formula_drawing(placed.picture).is_none())
            .filter(|placed| view::is_picture_in_view(self, &viewport, placed))
            .map(|placed| (placed.picture, self.is_picture_selected(placed.paragraph)))
            .collect();
        self.images.begin();
        for (picture, is_selected) in in_view {
            let data = self.document.picture_data(picture.id).map(Arc::as_ref);
            // A selected picture is tinted with the color of the selection.
            let tint = is_selected.then_some(SELECTION_RGB);
            self.images.show(picture, data, tint, PAPER_RGB, MAT_RGB);
        }
        self.images.end();
    }

    /// `:graphics` says what draws the pictures, and with a word
    /// changes it: `kitty` and `konsole` hand them to the terminal, each
    /// the way that terminal takes them, `blocks` draws them with
    /// characters, and `auto` goes by what the terminal is.
    fn set_graphics(&mut self, argument: &str) {
        // The terminal is called by its name when it is one that is known.
        let terminal = self.images.terminal();
        let by = terminal.name().unwrap_or("the terminal");
        // GNOME Terminal is known to have no way to be handed a picture:
        // there is nothing to try in it.
        let has_no_way = terminal == Terminal::Gnome;
        if argument.is_empty() {
            let text = match (self.images.choice(), self.images.is_on()) {
                (Choice::Auto, true) => {
                    format!("Images are drawn by {by}, in full. :graphics blocks changes it")
                }
                (Choice::Auto, false) if has_no_way => {
                    format!("Images are drawn with blocks: {by} has no way to draw them in full")
                }
                (Choice::Auto, false) => "Images are drawn with blocks in this terminal. \
                                          :graphics kitty or konsole tries full pixels"
                    .to_string(),
                (Choice::Kitty | Choice::Konsole, _) => {
                    format!(
                        "Images are drawn by {by}, as asked. :graphics auto or blocks changes it"
                    )
                }
                (Choice::Blocks, _) => "Images are drawn with blocks, as asked. \
                                        :graphics auto, kitty or konsole changes it"
                    .to_string(),
            };
            self.show_info(text);
            return;
        }
        let Some(choice) = Choice::named(argument) else {
            self.show_error(format!(
                "Unknown way to draw images: {argument}. It is :graphics auto, kitty, konsole or \
                 blocks"
            ));
            return;
        };
        self.images.choose(choice);
        let text = match (choice, self.images.is_on()) {
            (Choice::Kitty, _) => format!(
                "Images are now drawn by {by}, as kitty takes them. If they do not show, \
                 :graphics konsole or blocks"
            ),
            (Choice::Konsole, _) => format!(
                "Images are now drawn by {by}, as Konsole takes them. If they do not show, \
                 :graphics kitty or blocks"
            ),
            (Choice::Blocks, _) => "Images are now drawn with blocks".to_string(),
            (Choice::Auto, true) => format!("Images are now drawn by {by}, in full"),
            (Choice::Auto, false) if has_no_way => {
                format!("Images are now drawn with blocks: {by} has no way to draw them in full")
            }
            (Choice::Auto, false) => {
                "Images are now drawn with blocks: this terminal is not known to draw them"
                    .to_string()
            }
        };
        self.show_info(text);
    }

    // ----- Spelling -----

    /// What the program does about spelling when it starts: turns it on
    /// if there are dictionaries for the usual languages, and otherwise
    /// leaves it off and says what is missing.
    pub fn start_spelling(&mut self) {
        match (self.load_speller)(&[]) {
            Ok(speller) => {
                if speller.missing().is_empty() {
                    self.spelling = true;
                } else {
                    // With one language alone, everything written in the
                    // other would be marked as wrong. Better to say what
                    // is missing and leave the choice to `:spell`.
                    self.show_info(format!(
                        "Spelling is off: no dictionary for {}. Install {}, or :spell for {} alone",
                        speller.missing().join(", "),
                        speller.missing_packages().join(" and "),
                        speller.languages().join(", ")
                    ));
                }
                self.speller = Some(speller);
            }
            // Nothing failed: there is just nothing to check with yet.
            Err(problem) => self.show_info(problem),
        }
    }

    /// Turns the marking of wrong words on or off: what `:spell` does.
    ///
    /// With nothing after it, it switches; `off` turns it off; anything
    /// else is the languages to check, such as `es en` or `es_AR`.
    pub fn set_spelling(&mut self, argument: &str) {
        let languages: Vec<&str> = argument.split_whitespace().collect();
        let turn_off = languages == ["off"] || (languages.is_empty() && self.spelling);
        if turn_off {
            self.spelling = false;
            self.show_info("Spelling off".to_string());
            return;
        }
        // Dictionaries are read the first time, and again to change languages.
        if self.speller.is_none() || !languages.is_empty() {
            match (self.load_speller)(&languages) {
                Ok(speller) => self.speller = Some(speller),
                Err(problem) => {
                    self.show_error(problem);
                    return;
                }
            }
        }
        self.spelling = true;
        let Some(speller) = &self.speller else {
            return;
        };
        let mut note = format!("Spelling on: {}", speller.languages().join(", "));
        if !speller.missing().is_empty() {
            note.push_str(&format!(
                ". For {}, install {}",
                speller.missing().join(", "),
                speller.missing_packages().join(" and ")
            ));
        }
        self.show_info(note);
    }

    /// The wrong words of a paragraph, as ranges of its characters. None
    /// while spelling is off.
    ///
    /// The word the cursor is in or just after while typing is left alone:
    /// a word is not wrong until it is finished.
    pub fn misspelled(&self, paragraph: usize) -> Vec<Range<usize>> {
        let Some(speller) = self.speller.as_ref().filter(|_| self.spelling) else {
            return Vec::new();
        };
        let characters = self.document.paragraphs()[paragraph].chars();
        let typing_at = (self.mode == Mode::Insert && self.cursor.paragraph == paragraph)
            .then_some(self.cursor.offset);
        retro_spell::words(characters)
            .into_iter()
            .filter(|word| {
                let is_being_typed =
                    typing_at.is_some_and(|offset| word.start <= offset && offset <= word.end);
                let text: String = characters[word.clone()].iter().collect();
                !is_being_typed && !speller.check(&text)
            })
            .collect()
    }

    /// The wrong word the cursor is on or just after, with its text. Just
    /// after counts because that is where the cursor is left by typing
    /// the word and pressing Esc.
    fn misspelled_here(&self) -> Option<(Range<usize>, String)> {
        let offset = self.cursor.offset;
        let word = self
            .misspelled(self.cursor.paragraph)
            .into_iter()
            .find(|word| word.start <= offset && offset <= word.end)?;
        let characters = self.document.paragraphs()[self.cursor.paragraph].chars();
        let text = characters[word.clone()].iter().collect();
        Some((word, text))
    }

    /// Moves the cursor to the next wrong word, or with `forward` unset to
    /// the one before. Past either end of the document it goes on from
    /// the other.
    fn go_to_misspelled(&mut self, forward: bool) {
        if !self.spelling {
            self.show_info("Spelling is off. :spell turns it on".to_string());
            return;
        }
        let count = self.document.paragraphs().len();
        let here = self.cursor;
        // Every paragraph once, starting and ending with the cursor's.
        for step in 0..=count {
            let paragraph = if forward {
                (here.paragraph + step) % count
            } else {
                (here.paragraph + count - step % count) % count
            };
            let mut starts: Vec<usize> = self
                .misspelled(paragraph)
                .into_iter()
                .map(|word| word.start)
                .collect();
            if !forward {
                starts.reverse();
            }
            let found = starts.into_iter().find(|&start| {
                let position = TextPosition::new(paragraph, start);
                match (step, forward) {
                    // In the cursor's own paragraph: only on its far side...
                    (0, true) => position > here,
                    (0, false) => position < here,
                    // ...and, after the whole way round, on the near side.
                    (last, true) if last == count => position <= here,
                    (last, false) if last == count => position >= here,
                    _ => true,
                }
            });
            if let Some(start) = found {
                self.move_to(TextPosition::new(paragraph, start));
                return;
            }
        }
        self.show_info("No misspelled words".to_string());
    }

    /// What F7 does, as in word processors: offers corrections for the
    /// wrong word under the cursor, or for the next one if the cursor is
    /// not on one. With `skip`, for the next one in any case: F7 again
    /// while the list is open leaves that word as it is and goes on, so
    /// that the key alone walks through every wrong word.
    fn check_spelling(&mut self, skip: bool, canvas: Rect) {
        if !self.spelling {
            self.show_info("Spelling is off. :spell turns it on".to_string());
            return;
        }
        // The list is used from Normal mode. Leaving Insert mode also ends
        // the word being typed, which until then is not marked.
        if self.mode != Mode::Normal {
            self.set_mode(Mode::Normal);
        }
        if skip || self.misspelled_here().is_none() {
            self.go_to_misspelled(true);
        }
        if self.misspelled_here().is_some() {
            self.offer_corrections(canvas);
        }
    }

    /// Offers corrections for the wrong word under the cursor: a list
    /// opens under the word, and the number of one puts it in. Its last
    /// row takes the word as right.
    fn offer_corrections(&mut self, canvas: Rect) {
        let Some((word, text)) = self.misspelled_here() else {
            let note = if self.spelling {
                "No misspelled word under the cursor"
            } else {
                "Spelling is off. :spell turns it on"
            };
            self.show_info(note.to_string());
            return;
        };
        // The list hangs from the word: as many corrections as there are
        // rows for, under the word or over it, less the row that takes
        // the word as right.
        self.reveal_cursor(canvas);
        let start = TextPosition::new(self.cursor.paragraph, word.start);
        let end = TextPosition::new(self.cursor.paragraph, word.end);
        let room = self
            .screen_cell_of(start, canvas)
            .map_or(MOST_CORRECTIONS, |(_, y)| {
                let above = y - canvas.top();
                let below = canvas.bottom() - y - 1;
                above.max(below).saturating_sub(1).min(MOST_CORRECTIONS)
            });
        let options = self.speller.as_ref().map_or_else(Vec::new, |speller| {
            speller.suggest(&text, usize::from(room))
        });
        // The selection, if any, would only get in the way of the list.
        self.drop_selection();
        self.corrections = Some(Corrections {
            start,
            end,
            word: text,
            options,
        });
    }

    /// The cell of the screen where a text position is shown, if it is
    /// inside the canvas.
    fn screen_cell_of(&self, position: TextPosition, canvas: Rect) -> Option<(u16, u16)> {
        let area = self.document.page.text_area();
        let cell = self.layout.cell_of(position);
        self.viewport(canvas).to_screen(
            cell.page,
            i64::from(area.col) + i64::from(cell.col),
            i64::from(area.row) + i64::from(cell.row),
        )
    }

    /// The cells of the screen taken by the list of corrections, one row
    /// for each and one more to take the word as right: under the wrong
    /// word with the corrections lined up with it, or over the word when
    /// there is more room there. `None` when no corrections are on offer
    /// or the word is scrolled out of view.
    pub fn corrections_box(&self, canvas: Rect) -> Option<Rect> {
        let corrections = self.corrections.as_ref()?;
        let (x, y) = self.screen_cell_of(corrections.start, canvas)?;
        let widest = corrections
            .options
            .iter()
            .map(|option| Span::raw(option.as_str()).width())
            .chain([ADD_WORD.len()])
            .max()
            .unwrap_or(0);
        // The lead, the widest word, and an empty cell after it.
        let width = u16::try_from(widest)
            .unwrap_or(u16::MAX)
            .saturating_add(CORRECTION_LEAD + 1)
            .min(canvas.width);
        let count = u16::try_from(corrections.options.len() + 1).unwrap_or(u16::MAX);
        let above = y - canvas.top();
        let below = canvas.bottom() - y - 1;
        let (top, height) = if count <= below || below >= above {
            (y + 1, count.min(below))
        } else {
            (y - count.min(above), count.min(above))
        };
        let left = x
            .saturating_sub(CORRECTION_LEAD)
            .min(canvas.right() - width)
            .max(canvas.left());
        (height > 0).then_some(Rect::new(left, top, width, height))
    }

    /// A key while corrections are on offer: the number of one puts it in
    /// place of the wrong word, `a` takes the word as right, and F7 goes
    /// on to the next wrong word. Any other key just puts the list away.
    fn on_correction_key(&mut self, event: KeyEvent, corrections: Corrections, canvas: Rect) {
        let Some(key) = Key::from_event(event) else {
            return;
        };
        if keymap::lookup(self.mode, &[key]) == Lookup::Found(Command::CheckSpelling) {
            self.check_spelling(true, canvas);
            return;
        }
        match key.text() {
            Some(ADD_WORD_KEY) => self.keep_word(&corrections.word),
            Some(digit) => {
                let number = digit.to_digit(10).map(|number| number as usize);
                if let Some(index) = number.and_then(|number| number.checked_sub(1)) {
                    self.correct(&corrections, index);
                }
            }
            None => {}
        }
    }

    /// What a click on a row of the list of corrections does: the rows
    /// are the corrections, and after them the one that takes the word
    /// as right.
    fn choose_correction(&mut self, corrections: &Corrections, row: usize) {
        if row == corrections.options.len() {
            self.keep_word(&corrections.word);
        } else {
            self.correct(corrections, row);
        }
    }

    /// Puts one of the corrections on offer in place of the wrong word,
    /// as one step for undo. Does nothing if there is no such correction.
    fn correct(&mut self, corrections: &Corrections, index: usize) {
        let Some(choice) = corrections.options.get(index) else {
            return;
        };
        // The new word looks like the old one did.
        let format = self
            .document
            .format_at(corrections.start)
            .unwrap_or_default();
        let (fragment, _) = Fragment::from_text(choice, format);
        self.history.close_step();
        let removal = self.document.removal(corrections.start, corrections.end);
        self.make_all(&removal, corrections.start);
        let insertion = self.document.insertion(corrections.start, &fragment);
        self.make_all(&insertion.changes, corrections.start);
        self.history.close_step();
    }

    /// Takes the wrong word under the cursor as right from now on, and
    /// keeps it for other sessions: what `zg` does.
    fn add_word(&mut self) {
        match self.misspelled_here() {
            Some((_, text)) => self.keep_word(&text),
            None => self.show_info("No misspelled word under the cursor".to_string()),
        }
    }

    /// Takes a word as right from now on, and keeps it for other sessions.
    fn keep_word(&mut self, text: &str) {
        let Some(speller) = self.speller.as_mut() else {
            return;
        };
        match speller.add_word(text) {
            Ok(()) => self.show_info(format!("Added \"{text}\" to your words")),
            Err(problem) => self.show_error(format!(
                "\"{text}\" is right for now, but could not be kept: {problem}"
            )),
        }
    }

    // ----- Operators -----

    /// What a movement covers for an operator: `None` when the command is
    /// not a movement an operator can use, or covers nothing.
    ///
    /// The rules are vim's, with a paragraph where vim has a line:
    /// - The operator's own key again (`dd`) is the paragraph of the cursor.
    /// - `j` and `k` take whole paragraphs: this one and the next or the
    ///   previous one. `gg` and `G` take them up to the start or the end.
    /// - `w` stops at the end of the paragraph and never joins two, and
    ///   after `c` it leaves the space after the word alone (`cw` works as
    ///   `ce`). `e` and `$` take in the character they land on.
    /// - `h`, `l`, `0` and `$` stay within the line.
    fn reach(&self, operator: Operator, movement: Command) -> Option<Reach> {
        let here = self.cursor;
        let paragraph = here.paragraph;
        let len = self.document.paragraphs()[paragraph].len();
        let last = self.document.paragraphs().len() - 1;
        let at = |offset: usize| TextPosition::new(paragraph, offset);
        let line = &self.layout.lines()[self.layout.line_of(here)];

        let (start, end) = match movement {
            Command::Operator(again) if again == operator => {
                return Some(Reach::Paragraphs(paragraph, paragraph));
            }
            // In a table: this row and the one below, or the one above.
            Command::Down if self.whole_rows(paragraph, paragraph).1 < last => {
                let (first, end) = self.whole_rows(paragraph, paragraph);
                return Some(Reach::Paragraphs(first, end + 1));
            }
            Command::Up if self.whole_rows(paragraph, paragraph).0 > 0 => {
                let (first, end) = self.whole_rows(paragraph, paragraph);
                return Some(Reach::Paragraphs(first - 1, end));
            }
            Command::DocumentStart => return Some(Reach::Paragraphs(0, paragraph)),
            Command::DocumentEnd => return Some(Reach::Paragraphs(paragraph, last)),

            Command::Left => (at(here.offset.saturating_sub(1)), here),
            Command::Right => (here, at((here.offset + 1).min(len))),
            Command::LineStart => (at(line.start), here),
            Command::LineEnd => (here, at(line.end)),
            Command::WordBack => (self.document.previous_word_start(here), here),
            Command::WordEnd => {
                let on = self.document.word_end(here);
                (here, self.document.position_after(on))
            }
            Command::WordForward => {
                let is_on_a_word = self.document.paragraphs()[paragraph]
                    .chars()
                    .get(here.offset)
                    .is_some_and(|&character| character != ' ');
                let next = self.document.next_word_start(here);
                if operator == Operator::Change && is_on_a_word {
                    (here, self.document.word_at(here).1)
                } else if next.paragraph > paragraph {
                    (here, at(len))
                } else {
                    (here, next)
                }
            }
            _ => return None,
        };
        (start < end).then_some(Reach::Text(start, end))
    }

    /// Does what an operator does to what `movement` covers. A command
    /// that is not a movement just ends the operator's wait.
    fn operate(&mut self, operator: Operator, movement: Command) {
        self.history.close_step();
        match (operator, self.reach(operator, movement)) {
            (Operator::Copy, Some(Reach::Paragraphs(first, last))) => {
                self.keep_paragraphs(first, last, "Copied");
                // As in vim, the cursor goes to where the copied text starts.
                if first < self.cursor.paragraph {
                    self.move_to(TextPosition::new(first, 0));
                }
            }
            (Operator::Cut, Some(Reach::Paragraphs(first, last))) => {
                self.keep_paragraphs(first, last, "Cut");
                self.remove_paragraphs(first, last);
            }
            (Operator::Change, Some(Reach::Paragraphs(first, last))) => {
                let format = self.format_at_cursor();
                self.keep_paragraphs(first, last, "Cut");
                self.empty_paragraphs(first, last);
                self.set_mode(Mode::Insert);
                self.pen = Some(format);
            }
            (Operator::Copy, Some(Reach::Text(start, end))) => {
                self.keep(self.document.fragment_between(start, end), "Copied");
                self.move_to(start);
            }
            (_, Some(Reach::Text(start, end))) => {
                // What is typed in its place looks like what was there.
                let format = self.document.format_at(start).unwrap_or_default();
                self.keep(self.document.fragment_between(start, end), "Cut");
                let changes = self.document.removal(start, end);
                self.make_all(&changes, start);
                if operator == Operator::Change {
                    self.set_mode(Mode::Insert);
                    self.pen = Some(format);
                }
            }
            // `c` with nothing to change still means "type here": `cw` on
            // an empty paragraph, `c$` at the end of a line.
            (Operator::Change, None) if movement.is_motion() => self.set_mode(Mode::Insert),
            (_, None) => {}
        }
        self.history.close_step();
    }

    /// Puts whole paragraphs into the document: what `p` and `P` do with
    /// what `yy`, `dd` or `V` copied.
    ///
    /// - Over paragraphs selected whole, they take their place.
    /// - While typing, they go in at the cursor, each ending in its
    ///   paragraph break: what Word does with a paragraph copied whole.
    /// - Otherwise they go above the paragraph of the cursor, or below it
    ///   with `after`. Over any other selection, they go below what is
    ///   left of it.
    ///
    /// The cursor ends at the start of the first paragraph put in.
    fn paste_paragraphs(&mut self, fragment: &Fragment, after: bool) {
        self.history.close_step();
        if self.mode == Mode::Insert {
            self.delete_selection();
            // Rows of a table cannot start in the middle of a paragraph,
            // and neither can a picture: it is cut there first, and they
            // go in between its halves.
            let needs_start = fragment.has_cells() || !fragment.pictures().is_empty();
            if needs_start && self.cursor.offset > 0 && !self.is_in_table() {
                self.make(self.document.paragraph_break(self.cursor));
            }
            let insertion = self
                .document
                .insertion(self.cursor, &fragment.followed_by_break());
            self.make_all(&insertion.changes, insertion.end);
            self.history.close_step();
            return;
        }

        let replaced = self.selected_paragraphs();
        let index = match replaced {
            Some((first, _)) => first,
            None => {
                // Over a selection that is not of whole paragraphs, they
                // go below what is left of its paragraph.
                let replaced_text = self.delete_selection();
                // In a table, below or above the row of the cursor.
                let here = self.cursor.paragraph;
                let (first, last) = self.whole_rows(here, here);
                if after || replaced_text {
                    last + 1
                } else {
                    first
                }
            }
        };
        self.drop_selection();
        let insertion = self.document.paragraphs_insertion(index, fragment);
        let cursor = TextPosition::new(index.min(self.document.paragraphs().len()), 0);
        self.make_all(&insertion.changes, cursor);
        if let Some((first, last)) = replaced {
            // The new ones went in above the old ones, which are now
            // further down by as many paragraphs as came in.
            let moved = fragment.paragraph_count();
            let changes = self
                .document
                .paragraphs_removal(first + moved, last + moved);
            self.make_all(&changes, cursor);
        }
        self.history.close_step();
    }

    // ----- Editing -----

    /// Makes a change to the document, remembers it for undo, and puts the
    /// cursor where the change leaves it.
    fn make(&mut self, change: Change) {
        let before = self.cursor;
        let after = self.document.apply(change);
        self.history.record(change, before, after);
        self.after_change(after);
    }

    /// Like `make`, but puts the cursor at `cursor` afterwards.
    fn make_and_go(&mut self, change: Change, cursor: TextPosition) {
        let before = self.cursor;
        self.document.apply(change);
        self.history.record(change, before, cursor);
        self.after_change(cursor);
    }

    /// Makes several changes as one, and puts the cursor at `cursor`.
    fn make_all(&mut self, changes: &[Change], cursor: TextPosition) {
        let before = self.cursor;
        for &change in changes {
            self.document.apply(change);
            self.history.record(change, before, cursor);
        }
        self.after_change(cursor);
    }

    /// Brings everything that depends on the text up to date after it has
    /// changed, whether by an edit, an undo or a redo.
    fn after_change(&mut self, cursor: TextPosition) {
        self.layout = Layout::new(&self.document);
        self.refresh_previews();
        self.modified = self.history.is_modified();
        // Positions remembered from the mouse may not exist any more: a
        // drag or a double click does not carry on across an edit.
        self.drag_from = None;
        self.last_click = None;
        self.move_to(cursor);
    }

    // ----- The command line -----

    /// Enters Command mode with `text` already typed after the `:`.
    fn open_command_line(&mut self, text: &str) {
        // From Visual mode the selection stays where it is, so that a
        // command such as `:bold` can act on it.
        let from_visual = self.mode == Mode::Visual;
        let (anchor, lines) = (self.anchor, self.lines);
        self.set_mode(Mode::Command);
        if from_visual {
            self.anchor = anchor;
            self.lines = lines;
        }
        self.command_from_visual = from_visual;
        self.command_line = text.to_string();
        self.command_cursor = text.chars().count();
        self.prompt = Prompt::Command;
        self.prompt_note = None;
        // The keyboard is for the line now: a drag of the mouse that was
        // going on selects nothing more.
        self.drag_from = None;
    }

    /// Opens the line at the bottom to write a formula: a new one, or the
    /// one of the cursor (`in_place`), which is there as it was written.
    ///
    /// It is the command line with another job: the same keys move in it
    /// and mend it, but what is typed is the formula and nothing else, and
    /// Enter puts it on the page.
    fn open_formula_line(&mut self, source: &str, in_place: bool) {
        self.drop_selection();
        self.open_command_line(source);
        self.prompt = Prompt::Formula { in_place };
    }

    /// The formula the cursor is on, as it was written.
    pub fn formula_at_cursor(&self) -> Option<String> {
        self.formula_of(self.cursor.paragraph)
    }

    /// Enter in the line of a formula: the formula goes to the page. One
    /// with a mistake stays in the line, with what is wrong beside it, to
    /// be mended there.
    fn enter_formula(&mut self, in_place: bool) {
        let source = self.command_line.trim().to_string();
        if source.is_empty() {
            self.command_line.clear();
            self.close_command_line();
            return;
        }
        if let Err(problem) = retro_math::draw(&source) {
            self.prompt_note = Some(problem);
            return;
        }
        // The same formula as a command, for the Up key of the command
        // line.
        let mark = if in_place { "!" } else { "" };
        self.last_command = format!("math{mark} {source}");
        self.command_line.clear();
        self.close_command_line();
        // The mouse may have taken the cursor somewhere else meanwhile.
        if in_place && self.formula_at_cursor().is_none() {
            self.show_error(NOT_ON_A_FORMULA.to_string());
        } else {
            self.put_formula(&source, in_place);
        }
    }

    /// Leaves the command line for the mode it was opened from.
    fn close_command_line(&mut self) {
        self.mode = if self.command_from_visual && self.anchor.is_some() {
            Mode::Visual
        } else {
            Mode::Normal
        };
        self.command_from_visual = false;
        self.prompt = Prompt::Command;
        self.prompt_note = None;
    }

    /// Keys while the command line is open.
    fn on_command_line_key(&mut self, event: KeyEvent) {
        let length = self.command_line.chars().count();
        let cursor = self.command_cursor.min(length);
        // What was wrong with the formula is being mended.
        self.prompt_note = None;
        if let (Prompt::Formula { in_place }, KeyCode::Enter) = (self.prompt, event.code) {
            self.completion = None;
            return self.enter_formula(in_place);
        }
        // Tab finishes the name of a file, and goes through the names
        // when there are several. Any other key leaves them.
        match event.code {
            KeyCode::Tab => return self.complete_file_name(false),
            KeyCode::BackTab => return self.complete_file_name(true),
            _ => self.completion = None,
        }
        match event.code {
            KeyCode::Esc => {
                self.command_line.clear();
                self.close_command_line();
            }
            KeyCode::Enter => {
                let line = std::mem::take(&mut self.command_line);
                if !line.trim().is_empty() {
                    self.last_command = line.clone();
                }
                self.close_command_line();
                self.execute(&line);
            }
            KeyCode::Backspace => {
                // Deleting when nothing is left closes the line, as in vim.
                if length == 0 {
                    self.close_command_line();
                } else if cursor > 0 {
                    let at = byte_of(&self.command_line, cursor - 1);
                    self.command_line.remove(at);
                    self.command_cursor = cursor - 1;
                }
            }
            KeyCode::Delete => {
                if cursor < length {
                    let at = byte_of(&self.command_line, cursor);
                    self.command_line.remove(at);
                }
            }
            KeyCode::Left => self.command_cursor = cursor.saturating_sub(1),
            KeyCode::Right => self.command_cursor = (cursor + 1).min(length),
            KeyCode::Home => self.command_cursor = 0,
            KeyCode::End => self.command_cursor = length,
            // The line that was run last, to run it again or to mend it.
            // (It is a command: not for the line of a formula.)
            KeyCode::Up => {
                if !self.last_command.is_empty() && self.prompt == Prompt::Command {
                    self.command_line = self.last_command.clone();
                    self.command_cursor = self.command_line.chars().count();
                }
            }
            KeyCode::Char(character)
                if !event
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.type_in_command_line(character);
            }
            _ => {}
        }
    }

    /// Where the name of a file is in the command line, if its command
    /// takes one: how many characters are before it, and the files the
    /// command works with.
    fn file_name_place(&self) -> Option<(usize, Wanted)> {
        // The line of a formula has no command in it.
        if self.prompt != Prompt::Command {
            return None;
        }
        let (name, rest) = self.command_line.split_once(char::is_whitespace)?;
        let wanted = Wanted::by(name)?;
        let blanks = rest
            .chars()
            .take_while(|blank| blank.is_whitespace())
            .count();
        Some((name.chars().count() + 1 + blanks, wanted))
    }

    /// Whether Tab would look for files now: the command line is open
    /// with a command that takes one.
    pub fn completes_file_names(&self) -> bool {
        self.mode == Mode::Command && self.file_name_place().is_some()
    }

    /// The names Tab found for the file being typed, each without the
    /// folders before it, and which one is in the line now. An empty list
    /// says that nothing was found.
    pub fn completions(&self) -> Option<(Vec<&str>, Option<usize>)> {
        let completion = self.completion.as_ref()?;
        let names = completion
            .options
            .iter()
            .map(|name| complete::short(name))
            .collect();
        Some((names, completion.chosen))
    }

    /// The Tab key in the command line: finishes the name of the file
    /// that is being typed, as far as it can.
    ///
    /// - One file starts with what was typed: its name is written whole.
    /// - Several do: what they all start with is written, and they are
    ///   shown. The next Tab writes the first, the one after it the
    ///   second, and so on, around; with Shift it goes the other way.
    /// - None does: that is said.
    fn complete_file_name(&mut self, is_backwards: bool) {
        // Going through the names that were found by the Tab before.
        if let Some(completion) = &mut self.completion
            && let count @ 1.. = completion.options.len()
        {
            let chosen = match (completion.chosen, is_backwards) {
                (None, false) => 0,
                (None, true) => count - 1,
                (Some(now), false) => (now + 1) % count,
                (Some(now), true) => (now + count - 1) % count,
            };
            completion.chosen = Some(chosen);
            let (start, end) = (completion.start, completion.end);
            let name = completion.options[chosen].clone();
            let end = self.put_in_command_line(start, end, &name);
            if let Some(completion) = &mut self.completion {
                completion.end = end;
            }
            return;
        }
        let Some((start, wanted)) = self.file_name_place() else {
            return;
        };
        let cursor = self.command_cursor.min(self.command_line.chars().count());
        if cursor < start {
            return;
        }
        let typed: String = self
            .command_line
            .chars()
            .skip(start)
            .take(cursor - start)
            .collect();
        // A name between quotes, as `:image` takes one with blanks in
        // it: the quote stays, and the name is what follows it.
        let (quote, typed) = match typed.strip_prefix('"') {
            Some(name) => ("\"", name),
            None => ("", typed.as_str()),
        };
        let start = start + quote.len();
        let options = complete::options(typed, wanted, home_folder().as_deref());
        let mut end = cursor;
        match &options[..] {
            [] => {}
            // The only one. A folder is ready to be looked into, with the
            // next Tab, so nothing is kept of this one.
            [only] => {
                self.put_in_command_line(start, end, only);
                return;
            }
            several => {
                let common = complete::common_start(several);
                if common.chars().count() >= typed.chars().count() {
                    end = self.put_in_command_line(start, end, &common);
                }
            }
        }
        self.completion = Some(Completion {
            start,
            end,
            options,
            chosen: None,
        });
    }

    /// Writes `text` in the command line in place of what is between two
    /// places of it, and leaves the cursor after it. Returns where it
    /// ends.
    fn put_in_command_line(&mut self, start: usize, end: usize, text: &str) -> usize {
        let from = byte_of(&self.command_line, start);
        let to = byte_of(&self.command_line, end);
        self.command_line.replace_range(from..to, text);
        self.command_cursor = start + text.chars().count();
        self.command_cursor
    }

    /// Puts a character in the command line, where its cursor is.
    fn type_in_command_line(&mut self, character: char) {
        let cursor = self.command_cursor.min(self.command_line.chars().count());
        let at = byte_of(&self.command_line, cursor);
        self.command_line.insert(at, character);
        self.command_cursor = cursor + 1;
    }

    /// Runs a line typed after `:`, such as `w informe` or `q!`.
    fn execute(&mut self, line: &str) {
        let line = line.trim();
        // The first word is the command; whatever follows is its argument.
        let (name, argument) = match line.split_once(char::is_whitespace) {
            Some((name, argument)) => (name, argument.trim()),
            None => (line, ""),
        };

        // With the help open, `:q` puts the help away and no more.
        if self.help.is_some() && matches!(name, "q" | "quit" | "q!" | "quit!") {
            self.help = None;
            return;
        }

        match name {
            "" => {}
            "help" | "h" => self.open_help(argument),
            "w" | "save" => {
                self.save(argument, false);
            }
            "w!" | "save!" => {
                self.save(argument, true);
            }
            "e" | "open" => {
                self.open(argument, false);
            }
            "e!" | "open!" => {
                self.open(argument, true);
            }
            "table" => self.insert_table(argument),
            "image" | "img" => self.image(argument),
            "math" => self.math(argument, false),
            "math!" => self.math(argument, true),
            "graphics" => self.set_graphics(argument),
            "col" | "column" => self.change_columns(argument),
            "row" => self.change_rows(argument),
            "spell" => self.set_spelling(argument),
            "nospell" => self.set_spelling("off"),
            "pdf" => {
                self.export_pdf(argument, false);
            }
            "pdf!" => {
                self.export_pdf(argument, true);
            }
            "q" | "quit" => self.quit(false),
            "q!" | "quit!" => self.quit(true),
            "bold" | "italic" | "underline" => {
                let attribute = match name {
                    "bold" => Attribute::Bold,
                    "italic" => Attribute::Italic,
                    _ => Attribute::Underline,
                };
                // One command, one step for undo.
                self.history.close_step();
                self.toggle_format(attribute);
                self.history.close_step();
            }
            "left" | "center" | "right" | "justify" => {
                let alignment = match name {
                    "left" => Alignment::Left,
                    "center" => Alignment::Center,
                    "right" => Alignment::Right,
                    _ => Alignment::Justified,
                };
                self.history.close_step();
                self.align(alignment);
                self.history.close_step();
            }
            "bullets" | "numbers" => {
                let list = if name == "bullets" {
                    List::Bullets
                } else {
                    List::Numbers
                };
                // One command, one step for undo.
                self.history.close_step();
                self.toggle_list(list);
                self.history.close_step();
            }
            "wq" | "x" => {
                if self.save(argument, false) {
                    self.running = false;
                }
            }
            other => self.show_error(format!("Unknown command: {other}")),
        }
    }

    /// Saves the document, to `name` if one is given or to its current file
    /// otherwise. Returns whether it was saved.
    ///
    /// Two kinds of file are only replaced when `overwrite` is set (`:w!`):
    /// one that exists and is not the file being edited, and the file being
    /// edited when it was opened with content the document does not hold.
    fn save(&mut self, name: &str, overwrite: bool) -> bool {
        let path = if name.is_empty() {
            match &self.file {
                Some(path) => path.clone(),
                None => {
                    self.show_error("No file name yet. Type :w name".to_string());
                    return false;
                }
            }
        } else {
            match file_path(name, home_folder().as_deref(), "save") {
                Ok(path) => path,
                Err(problem) => {
                    self.show_error(problem);
                    return false;
                }
            }
        };

        if path.exists() && !overwrite {
            let is_current = self.file.as_ref() == Some(&path);
            if !is_current {
                self.show_error(format!(
                    "{} already exists. Use :w! to replace it",
                    path.display()
                ));
                return false;
            }
            if !self.lost.is_empty() {
                // What to do comes first: the end of a long note may not fit
                // on screen.
                self.show_error(format!(
                    "Not saved. :w! saves anyway, :w newname keeps the original, which has: {}",
                    self.lost.join(", ")
                ));
                return false;
            }
        }

        match retro_odf::save(&self.document, &path) {
            Ok(()) => {
                self.show_info(format!("Saved {}", path.display()));
                self.file = Some(path);
                // The file now holds exactly what the document holds.
                self.lost.clear();
                self.history.mark_saved();
                self.modified = false;
                true
            }
            Err(error) => {
                self.show_error(format!("Could not save {}: {error}", path.display()));
                false
            }
        }
    }

    /// Opens the file called `name` in place of the current document.
    /// Returns whether it did.
    ///
    /// With unsaved changes it refuses unless `discard` is set (`:e!`). A
    /// name with no file behind it starts an empty document that will be
    /// saved under that name.
    pub fn open(&mut self, name: &str, discard: bool) -> bool {
        if name.is_empty() {
            self.show_error("Which file? Type :e name".to_string());
            return false;
        }
        if self.modified && !discard {
            self.show_error("Unsaved changes. :w saves them, :e! name discards them".to_string());
            return false;
        }
        let mut path = match file_path(name, home_folder().as_deref(), "open") {
            Ok(path) => path,
            Err(problem) => {
                self.show_error(problem);
                return false;
            }
        };
        // A name typed without an extension means the document of that
        // name in either format: the `.odt` if there is one, else the
        // `.fodt`. With neither, it is a new `.odt`.
        let named_format = FileFormat::of(Path::new(name));
        if named_format.is_none() && !path.exists() {
            let flat = path.with_extension(FileFormat::Fodt.extension());
            if flat.exists() {
                path = flat;
            }
        }

        if !path.exists() {
            self.replace_document(Document::new(PageSetup::letter()), path.clone(), Vec::new());
            self.show_info(format!("New file: {}", path.display()));
            return true;
        }

        match retro_odf::open(&path) {
            Ok(import) => {
                self.replace_document(import.document, path.clone(), import.lost);
                if self.lost.is_empty() {
                    self.show_info(format!("Opened {}", path.display()));
                } else {
                    self.show_error(format!(
                        "Opened in part. Left out: {}",
                        self.lost.join(", ")
                    ));
                }
                true
            }
            Err(problem) => {
                self.show_error(format!("Cannot open {}: {problem}", path.display()));
                false
            }
        }
    }

    /// Writes the document as a PDF file: to `name` if one is given,
    /// otherwise next to the document's own file, under the same name with
    /// `.pdf`. Returns whether it did.
    ///
    /// What is exported is the document as it is on screen, saved or not.
    /// A PDF that is already there is replaced only when it is the one this
    /// document was last exported to, or when `overwrite` is set (`:pdf!`).
    fn export_pdf(&mut self, name: &str, overwrite: bool) -> bool {
        let path = if name.is_empty() {
            match &self.file {
                Some(file) => file.with_extension("pdf"),
                None => {
                    self.show_error("No file name yet. Type :pdf name".to_string());
                    return false;
                }
            }
        } else {
            match pdf_path(name, home_folder().as_deref()) {
                Ok(path) => path,
                Err(problem) => {
                    self.show_error(problem);
                    return false;
                }
            }
        };

        let is_ours = self.exported.as_ref() == Some(&path);
        if path.exists() && !overwrite && !is_ours {
            self.show_error(format!(
                "{} already exists. Use :pdf! to replace it",
                path.display()
            ));
            return false;
        }

        // PDF viewers show a title for the file: its name without `.pdf`.
        let title = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match retro_pdf::save_pdf(&self.document, &title, &path) {
            Ok(export) => {
                let mut note = format!(
                    "Exported {} ({})",
                    path.display(),
                    counted(export.pages, "page")
                );
                if export.replaced > 0 {
                    // The fonts every PDF viewer has cover Western European
                    // text only.
                    note.push_str(&format!(
                        ". {} not in the PDF font, shown as ?",
                        counted(export.replaced, "character")
                    ));
                }
                if export.pictures_left_out > 0 {
                    // The ones drawn as gray blocks on screen too.
                    note.push_str(&format!(
                        ". {} could not be read: its room is left empty",
                        counted(export.pictures_left_out, "image")
                    ));
                }

                self.show_info(note);
                self.exported = Some(path);
                true
            }
            Err(error) => {
                self.show_error(format!("Could not export {}: {error}", path.display()));
                false
            }
        }
    }

    /// Starts over with another document, as if the program had just opened it.
    fn replace_document(&mut self, mut document: Document, file: PathBuf, lost: Vec<String>) {
        // The pictures of what was copied go along, to be pasted there.
        for id in self.clipboard.pictures() {
            if let Some(data) = self.document.picture_data(id) {
                document.add_picture(Arc::clone(data));
            }
        }
        // The terminal goes on drawing pictures if it was, but the ones
        // it holds are of the document that is being left.
        let mut images = std::mem::take(&mut self.images);
        images.forget_all();
        *self = Self {
            file: Some(file),
            lost,
            images,
            // What was copied from one document can be pasted into the next.
            clipboard: std::mem::take(&mut self.clipboard),
            clipboard_lines: self.clipboard_lines,
            own_text: self.own_text.take(),
            speller: self.speller.take(),
            spelling: self.spelling,
            load_speller: self.load_speller,
            read_clipboard: self.read_clipboard,
            ..Self::with_document(document)
        };
    }

    /// Leaves the program. With unsaved changes it refuses unless `discard`
    /// is set (`:q!`).
    fn quit(&mut self, discard: bool) {
        if self.modified && !discard {
            self.show_error(
                "Unsaved changes. :wq saves and quits, :q! quits without saving".to_string(),
            );
        } else {
            self.running = false;
        }
    }

    fn show_info(&mut self, text: String) {
        self.message = Some(Message {
            text,
            is_error: false,
        });
    }

    fn show_error(&mut self, text: String) {
        self.message = Some(Message {
            text,
            is_error: true,
        });
    }

    // ----- Mouse -----

    /// Reacts to one mouse event. `screen` says where each part of the
    /// interface is drawn.
    pub fn on_mouse(&mut self, mouse: MouseEvent, screen: &Screen) {
        let canvas = screen.canvas;
        // Over the help the wheel moves the help, and nothing else is
        // there to be clicked.
        if let Some(top) = self.help {
            let last = Self::last_help_line(canvas);
            match mouse.kind {
                MouseEventKind::ScrollDown => self.help = Some((top + 3).min(last)),
                MouseEventKind::ScrollUp => self.help = Some(top.saturating_sub(3)),
                _ => {}
            }
            return;
        }
        // The list of corrections, if it is open, and where it is.
        let menu = self.corrections_box(canvas);
        let corrections = match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Up(_) => None,
            // Anything else puts the list away: it hangs from its word,
            // and would be left behind by scrolling.
            _ => self.corrections.take(),
        };
        // A click on a correction puts it in.
        if let (Some(corrections), Some(menu)) = (&corrections, menu)
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && menu.contains(Position::new(mouse.column, mouse.row))
        {
            self.choose_correction(corrections, usize::from(mouse.row - menu.y));
            self.reveal_cursor(canvas);
            return;
        }
        match mouse.kind {
            // The right button on a wrong word offers its corrections, as
            // word processors do. Anywhere else it does nothing.
            MouseEventKind::Down(MouseButton::Right) => {
                let place = Position::new(mouse.column, mouse.row);
                if canvas.contains(place)
                    && let Spot::Sheet { page, col, row } =
                        self.viewport(canvas).spot_at(mouse.column, mouse.row)
                {
                    let position = self.position_on_sheet(page, col, row);
                    let is_wrong = self
                        .misspelled(position.paragraph)
                        .iter()
                        .any(|word| word.contains(&position.offset));
                    if is_wrong && self.mode != Mode::Command {
                        self.menu = false;
                        self.operator = None;
                        self.pending.clear();
                        self.set_mode(Mode::Normal);
                        self.move_to(position);
                        self.offer_corrections(canvas);
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                // The mouse takes over from a menu that was waiting for a
                // letter. The tab stays: the click may be on its buttons.
                self.menu = false;
                // And from an operator that was waiting for its movement.
                self.operator = None;
                let place = Position::new(mouse.column, mouse.row);
                if screen.title.contains(place) || screen.ribbon.contains(place) {
                    self.click_ribbon(place, screen);
                    return;
                }
                if !canvas.contains(place) {
                    return;
                }
                // A click on the desk around the sheets does nothing.
                if let Spot::Sheet { page, col, row } =
                    self.viewport(canvas).spot_at(mouse.column, mouse.row)
                {
                    let position = self.position_on_sheet(page, col, row);
                    let was_typing_a_line = self.mode == Mode::Command;
                    self.click(position, mouse.modifiers.contains(KeyModifiers::SHIFT));
                    // Two clicks on the drawing of a formula open it, as
                    // Enter does. (On its caption they select a word, as
                    // on any text.)
                    let is_second = matches!(self.last_click, Some((_, _, 2)));
                    if is_second
                        && !was_typing_a_line
                        && self.formula_on_sheet(page, col, row) == Some(self.cursor.paragraph)
                        && let Some(source) = self.formula_at_cursor()
                    {
                        self.set_mode(Mode::Normal);
                        self.drag_from = None;
                        self.open_formula_line(&source, true);
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => self.drag(mouse, canvas),
            MouseEventKind::Up(MouseButton::Left) => self.drag_from = None,
            // The wheel scrolls the view and leaves the cursor where it is.
            MouseEventKind::ScrollUp => {
                self.scroll_row = self.scroll_row.saturating_sub(WHEEL_STEP)
            }
            MouseEventKind::ScrollDown => {
                self.scroll_row = self.scroll_row.saturating_add(WHEEL_STEP)
            }
            MouseEventKind::ScrollLeft => {
                self.scroll_col = self.scroll_col.saturating_sub(WHEEL_STEP)
            }
            MouseEventKind::ScrollRight => {
                self.scroll_col = self.scroll_col.saturating_add(WHEEL_STEP)
            }
            _ => return,
        }

        self.clamp_scroll(canvas);
    }

    /// The paragraph of the formula whose drawing has a cell of a sheet.
    fn formula_on_sheet(&self, page: usize, col: u16, row: u16) -> Option<usize> {
        let area = self.document.page.text_area();
        let col = col.checked_sub(area.col)?;
        let row = usize::from(row.checked_sub(area.row)?);
        let paper_row = page * usize::from(self.layout.lines_per_page()) + row;
        self.layout
            .pictures()
            .iter()
            .find(|placed| {
                let rows = placed.top..placed.top + usize::from(placed.picture.rows);
                let cols = placed.col..placed.col + u16::from(placed.picture.cols);
                rows.contains(&paper_row) && cols.contains(&col)
            })
            .filter(|placed| self.formula_drawing(placed.picture).is_some())
            .map(|placed| placed.paragraph)
    }

    /// The text position nearest to a cell of a sheet.
    fn position_on_sheet(&self, page: usize, col: u16, row: u16) -> TextPosition {
        let area = self.document.page.text_area();
        // A cell on a margin counts as the nearest text cell.
        let col = col.saturating_sub(area.col).min(area.cols);
        let row = row
            .saturating_sub(area.row)
            .min(area.rows.saturating_sub(1));

        match self.layout.line_at(page, row, col) {
            Some(line) => self.layout.position_at(line, col),
            // Below the last line of text: the end of the document.
            None => self.document.end(),
        }
    }

    /// A press of the left button on the text at `position`.
    fn click(&mut self, position: TextPosition, shift: bool) {
        // Typing somewhere else is a new step for undo.
        self.history.close_step();
        if self.mode == Mode::Command {
            // The command line keeps the keyboard; the click only moves the
            // cursor, and lets go of a selection the command was meant for.
            self.anchor = None;
            self.command_from_visual = false;
            self.drag_from = None;
            self.move_to(position);
            return;
        }

        // How many quick clicks in the same place this one makes: the
        // second selects the word, the third the paragraph, and a fourth
        // starts counting again.
        let now = Instant::now();
        let clicks = match self.last_click {
            Some((when, place, count))
                if !shift
                    && place == position
                    && now.duration_since(when) < DOUBLE_CLICK
                    && count < 3 =>
            {
                count + 1
            }
            _ => 1,
        };
        self.last_click = Some((now, position, clicks));

        if shift {
            // Shift+click stretches the selection to the click.
            self.start_selection();
            self.move_to(position);
        } else if clicks == 2 {
            self.select_word(position);
        } else if clicks == 3 {
            self.select_paragraph(position);
        } else {
            self.drop_selection();
            self.move_to(position);
        }
        // A drag carries on from the fixed end of whatever is selected now.
        self.drag_from = Some(self.anchor.unwrap_or(position));
    }

    /// Selects the word at `position`: what a double click does.
    fn select_word(&mut self, position: TextPosition) {
        let (start, end) = self.document.word_at(position);
        if start == end {
            // An empty paragraph has no word to select.
            self.drop_selection();
            self.move_to(position);
            return;
        }
        self.anchor = Some(start);
        if self.mode == Mode::Normal {
            self.mode = Mode::Visual;
        }
        // The block cursor of Visual mode sits on the last character
        // selected; the bar cursor of Insert mode sits after it.
        let cursor = if self.mode == Mode::Visual {
            self.document.position_before(end)
        } else {
            end
        };
        self.move_to(cursor);
    }

    /// Selects the paragraph at `position`: what a triple click does. From
    /// Normal mode it is selected whole, as `V` does; while typing, all its
    /// text is selected, as in Word.
    fn select_paragraph(&mut self, position: TextPosition) {
        let paragraph = position.paragraph;
        let end = TextPosition::new(paragraph, self.document.paragraphs()[paragraph].len());
        self.drop_selection();
        if self.mode == Mode::Insert {
            if end.offset > 0 {
                self.anchor = Some(TextPosition::new(paragraph, 0));
            }
            self.move_to(end);
        } else {
            self.move_to(position);
            self.start_selection();
            self.lines = true;
        }
    }

    /// The mouse moved with the left button held: select from where the
    /// button went down to where the mouse is now.
    fn drag(&mut self, mouse: MouseEvent, canvas: Rect) {
        // Nothing to do if the button did not go down on a sheet.
        let Some(from) = self.drag_from else {
            return;
        };
        // Dragging onto the top or bottom edge scrolls the view, to reach
        // text that is not on screen.
        if mouse.row <= canvas.top() {
            self.scroll_row = self.scroll_row.saturating_sub(1);
        } else if mouse.row.saturating_add(1) >= canvas.bottom() {
            self.scroll_row = self.scroll_row.saturating_add(1);
        }
        self.clamp_scroll(canvas);

        let (page, col, row) = self
            .viewport(canvas)
            .nearest_sheet_cell(mouse.column, mouse.row);
        let position = self.position_on_sheet(page, col, row);
        if self.anchor.is_none() {
            if position == from {
                // Still on the character where the button went down.
                return;
            }
            self.anchor = Some(from);
            self.lines = false;
            if self.mode == Mode::Normal {
                self.mode = Mode::Visual;
            }
        }
        self.move_to(position);
    }

    // ----- The ribbon -----

    /// A press of the left button on the title bar or on the ribbon: a tab's
    /// name opens that tab, a button does what it says.
    fn click_ribbon(&mut self, place: Position, screen: &Screen) {
        // A terminal too short for the ribbon shows neither it nor its tabs.
        if screen.ribbon.is_empty() {
            return;
        }
        if screen.title.contains(place) {
            if let Some(tab) = Tab::at(place.x - screen.title.x) {
                self.tab = tab;
            }
            return;
        }
        // The same layout the view draws, so a click lands on what is seen.
        let strip = Strip::new(self.tab, screen.ribbon.width);
        if let Some(placed) = strip.button_at(place.x - screen.ribbon.x) {
            self.press_button(placed.button, screen.canvas);
        }
    }

    /// A key while the ribbon is showing its letters (see `Command::Menu`).
    ///
    /// The letter of a button presses it, and that ends the menu. The
    /// letter of a tab opens the tab and the menu goes on there: Space,
    /// `f`, `s` saves. Any other key closes the menu and does nothing else.
    /// Capital letters count as their small ones, so Caps Lock does not
    /// get in the way.
    fn on_menu_key(&mut self, event: KeyEvent, canvas: Rect) {
        let letter = Key::from_event(event)
            .and_then(Key::text)
            .map(|letter| letter.to_ascii_lowercase());
        if let Some(tab) = letter.and_then(Tab::with_letter) {
            self.tab = tab;
            return;
        }
        let button = letter.and_then(|letter| self.tab.button_with(letter));
        self.close_menu();
        if let Some(button) = button {
            self.press_button(button, canvas);
        }
    }

    /// Stops waiting for the letter of a button. The ribbon goes back to
    /// the Home tab, the one that is useful while writing.
    fn close_menu(&mut self) {
        if self.menu {
            self.menu = false;
            self.tab = Tab::Home;
        }
    }

    /// Does what a button of the ribbon does: the same as its key.
    pub fn press_button(&mut self, button: &Button, canvas: Rect) {
        // As with a key: the last note goes away, and so does a command
        // that was half typed, on the command line or as keys.
        self.message = None;
        self.pending.clear();
        self.operator = None;
        self.corrections = None;
        self.menu = false;
        if self.mode == Mode::Command {
            self.command_line.clear();
            self.close_command_line();
        }
        self.run(button.command, false, canvas);
    }

    /// Whether what a command switches on and off is on where the cursor
    /// is, or all over the selection. This is what lights a button up: a
    /// button that is lit is one that a click would switch off.
    pub fn is_on(&self, command: Command) -> bool {
        let attribute = match command {
            Command::Bold => Some(Attribute::Bold),
            Command::Italic => Some(Attribute::Italic),
            Command::Underline => Some(Attribute::Underline),
            _ => None,
        };
        if let Some(attribute) = attribute {
            // The same question `toggle_format` asks before switching.
            return match self.selection() {
                Some((start, end)) => self.document.has_attribute(start, end, attribute),
                None => self.format_at_cursor().has(attribute),
            };
        }
        let (first, last) = self.touched_paragraphs();
        let aligned = |alignment| self.document.all_aligned(first, last, alignment);
        let listed = |list| self.document.all_listed(first, last, Some(list));
        match command {
            Command::AlignLeft => aligned(Alignment::Left),
            Command::AlignCenter => aligned(Alignment::Center),
            Command::AlignRight => aligned(Alignment::Right),
            Command::Justify => aligned(Alignment::Justified),
            Command::Bullets => listed(List::Bullets),
            Command::Numbers => listed(List::Numbers),
            _ => false,
        }
    }

    /// Whether a command has something to act on right now. The buttons of
    /// those that do not are drawn dimmed; clicking one still says why.
    pub fn is_ready(&self, command: Command) -> bool {
        match command {
            Command::Undo => self.history.can_undo(),
            Command::Redo => self.history.can_redo(),
            Command::Copy | Command::Cut => {
                self.selection().is_some() || self.selected_paragraphs().is_some()
            }
            // The cells of a table and the paragraphs with a picture are
            // not items of lists, and nothing goes inside a table.
            Command::Bullets | Command::Numbers => {
                let (first, last) = self.touched_paragraphs();
                self.document.paragraphs()[first..=last]
                    .iter()
                    .any(|paragraph| paragraph.cell().is_none() && paragraph.picture().is_none())
            }
            Command::InsertTable | Command::InsertImage | Command::InsertFormula => {
                !self.is_in_table()
            }
            Command::AddRow | Command::AddColumn | Command::DeleteRow | Command::DeleteColumn => {
                self.is_in_table()
            }
            _ => true,
        }
    }

    // ----- Cursor and view -----

    /// Keeps the scroll offset within what the terminal size allows.
    /// Called before every draw, so it also handles the terminal being resized.
    pub fn clamp_scroll(&mut self, canvas: Rect) {
        let (max_col, max_row) =
            Viewport::max_scroll(canvas, &self.document.page, self.layout.page_count());
        self.scroll_col = self.scroll_col.min(max_col);
        self.scroll_row = self.scroll_row.min(max_row);
    }

    /// The mapping between cells on paper and cells on screen for this canvas.
    pub fn viewport(&self, canvas: Rect) -> Viewport {
        Viewport::new(
            canvas,
            &self.document.page,
            self.layout.page_count(),
            self.scroll_col,
            self.scroll_row,
        )
    }

    /// Moves the cursor to a position in the text.
    fn move_to(&mut self, position: TextPosition) {
        self.cursor = self.document.clamp(position);
        self.desired_col = None;
        self.pen = None;
    }

    /// Moves the cursor along its line to the position nearest to `col`.
    fn move_to_column(&mut self, col: u16) {
        let line = self.layout.line_of(self.cursor);
        self.move_to(self.layout.position_at(line, col));
    }

    /// Moves the cursor up (negative) or down by whole lines, staying as close
    /// as it can to the column it started from.
    fn move_lines(&mut self, lines: isize) {
        let col = match self.desired_col {
            Some(col) => col,
            None => self.layout.cell_of(self.cursor).col,
        };
        let line = self
            .layout
            .line_moved(self.layout.line_of(self.cursor), lines, col);
        self.cursor = self.layout.position_at(line, col);
        self.desired_col = Some(col);
        self.pen = None;
    }

    /// Scrolls just enough for the cursor to be on screen.
    fn reveal_cursor(&mut self, canvas: Rect) {
        if canvas.width == 0 || canvas.height == 0 {
            return;
        }
        let area = self.document.page.text_area();
        let cell = self.layout.cell_of(self.cursor);
        let (col, row) = Viewport::desk_position(
            &self.document.page,
            cell.page,
            area.col + cell.col,
            area.row + cell.row,
        );
        self.scroll_col = scroll_to_show(self.scroll_col, col, usize::from(canvas.width));
        self.scroll_row = scroll_to_show(self.scroll_row, row, usize::from(canvas.height));
        self.clamp_scroll(canvas);
    }
}

/// The user's home folder, for names that start with `~/`.
fn home_folder() -> Option<String> {
    std::env::var("HOME").ok()
}

/// Turns a name typed after `:w` or `:e` into the path of a document.
///
/// A name without an extension gets `.odt`, the format word processors
/// use. `.fodt`, the same document as one readable XML file, has to be
/// asked for. Other extensions are refused; `action` is the verb for the
/// message ("save" or "open"). A leading `~/` stands for the home folder,
/// given in `home`.
fn file_path(name: &str, home: Option<&str>, action: &str) -> Result<PathBuf, String> {
    let mut path = typed_path(name, home);

    match path.extension().and_then(|extension| extension.to_str()) {
        None => {
            path.set_extension(FileFormat::Odt.extension());
        }
        Some(_) if FileFormat::of(&path).is_some() => {}
        Some(extension) => {
            return Err(format!(
                "Cannot {action} .{extension} files, only .odt and .fodt"
            ));
        }
    }
    Ok(path)
}

/// Turns a name typed after `:pdf` into the path of a PDF file. A name
/// without an extension gets `.pdf`. Any other extension is refused, so
/// that `:pdf carta.odt` can never write a PDF over a document.
fn pdf_path(name: &str, home: Option<&str>) -> Result<PathBuf, String> {
    let mut path = typed_path(name, home);
    match path.extension().and_then(|extension| extension.to_str()) {
        None => {
            path.set_extension("pdf");
        }
        Some(extension) if extension.eq_ignore_ascii_case("pdf") => {}
        Some(extension) => {
            return Err(format!(
                "A PDF cannot be called .{extension}. Type :pdf name"
            ));
        }
    }
    Ok(path)
}

/// A name as typed, with a leading `~/` turned into the home folder.
pub(crate) fn typed_path(name: &str, home: Option<&str>) -> PathBuf {
    match (name.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(name),
    }
}

/// A count with its noun: "1 character", "12 characters".
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The scroll offset closest to `scroll` that makes `target` visible in a
/// window `size` cells long. `size` must not be zero.
fn scroll_to_show(scroll: usize, target: usize, size: usize) -> usize {
    if target < scroll {
        target
    } else if target >= scroll + size {
        target - (size - 1)
    } else {
        scroll
    }
}

/// Where in a text its character number `index` starts, in bytes: the
/// end of the text if it has no such character.
fn byte_of(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(at, _)| at)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::graphics::Way;
    use std::fs;
    use std::path::Path;

    /// A canvas too small to show the whole sheet, like a typical terminal.
    const SMALL: Rect = Rect::new(0, 2, 60, 20);
    /// A canvas wide enough for the whole width of the sheet.
    const WIDE: Rect = Rect::new(0, 2, 120, 40);

    /// The text of a saved document, read back from its file.
    fn saved_text(path: &str) -> String {
        retro_odf::open(Path::new(path)).unwrap().document.text()
    }

    /// A screen that is all canvas, for the tests about the sheets alone.
    fn bare(canvas: Rect) -> Screen {
        Screen {
            title: Rect::ZERO,
            ribbon: Rect::ZERO,
            ruler: Rect::ZERO,
            canvas,
            status: Rect::ZERO,
        }
    }

    fn press(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE), WIDE);
    }

    fn press_ctrl(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::CONTROL), WIDE);
    }

    /// Presses the keys that type `text`; a line break presses Enter.
    fn type_text(app: &mut App, text: &str) {
        for character in text.chars() {
            let code = if character == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(character)
            };
            press(app, code);
        }
    }

    /// An app in Insert mode with `text` already typed.
    fn app_with(text: &str) -> App {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, text);
        app
    }

    /// An app in Normal mode showing `text`, cursor at the start, not modified.
    fn app_showing(text: &str) -> App {
        App::with_document(Document::from_text(PageSetup::letter(), text))
    }

    /// From any mode: goes to Normal mode and runs a `:` command.
    fn command(app: &mut App, line: &str) {
        press(app, KeyCode::Esc);
        type_text(app, ":");
        type_text(app, line);
        press(app, KeyCode::Enter);
    }

    fn click(app: &mut App, canvas: Rect, x: u16, y: u16) {
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(event, &bare(canvas));
    }

    /// Clicks on a cell of the first sheet, given in sheet coordinates.
    fn click_sheet(app: &mut App, col: i64, row: i64) {
        let (x, y) = app
            .viewport(WIDE)
            .to_screen(0, col, row)
            .expect("cell is on screen");
        click(app, WIDE, x, y);
    }

    fn wheel(app: &mut App, canvas: Rect, kind: MouseEventKind) {
        let event = MouseEvent {
            kind,
            column: 5,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(event, &bare(canvas));
    }

    fn cursor(app: &App) -> (usize, usize) {
        (app.cursor.paragraph, app.cursor.offset)
    }

    fn error(app: &App) -> Option<&str> {
        app.message
            .as_ref()
            .filter(|message| message.is_error)
            .map(|message| message.text.as_str())
    }

    /// An empty folder for one test, removed when the value is dropped.
    pub(crate) struct TestFolder(PathBuf);

    impl TestFolder {
        pub(crate) fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("rwriter-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// The full path of a file in the folder, as text to type after `:w`.
        pub(crate) fn file(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_string()
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // ----- Modes and typing -----

    #[test]
    fn the_program_starts_empty_in_normal_mode() {
        let app = App::new();
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.document.text(), "");
        assert!(!app.modified);
        assert!(app.file.is_none());
    }

    #[test]
    fn keys_are_commands_in_normal_mode_and_text_in_insert_mode() {
        let mut app = App::new();
        type_text(&mut app, "zzz");
        assert_eq!(app.document.text(), "");

        press(&mut app, KeyCode::Char('i'));
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "hola: q");
        assert_eq!(app.document.text(), "hola: q");
        assert!(app.modified && app.running);

        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn i_inserts_before_the_cursor_and_a_appends_after_it() {
        let mut app = app_showing("ac");
        press(&mut app, KeyCode::Char('a'));
        type_text(&mut app, "b");
        assert_eq!(app.document.text(), "abc");

        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('0'));
        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, ">");
        assert_eq!(app.document.text(), ">abc");
    }

    #[test]
    fn o_opens_a_paragraph_below_and_capital_o_above() {
        let mut app = app_showing("uno\ntres");
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "dos");
        assert_eq!(app.document.text(), "uno\ndos\ntres");

        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('O'));
        type_text(&mut app, "cero");
        assert_eq!(app.document.text(), "cero\nuno\ndos\ntres");
        assert_eq!(cursor(&app), (0, 4));
    }

    #[test]
    fn enter_backspace_and_delete_edit_paragraphs() {
        let mut app = app_with("uno\ndos");
        assert_eq!(app.document.paragraphs().len(), 2);
        assert_eq!(cursor(&app), (1, 3));

        // Backspace at the start of the second paragraph joins it to the first.
        press(&mut app, KeyCode::Home);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.document.text(), "unodos");
        assert_eq!(cursor(&app), (0, 3));

        press(&mut app, KeyCode::Delete);
        assert_eq!(app.document.text(), "unoos");
    }

    #[test]
    fn x_deletes_under_the_cursor_without_joining_paragraphs() {
        let mut app = app_showing("ab\ncd");
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(app.document.text(), "b\ncd");
        press(&mut app, KeyCode::Char('x'));
        // At the end of the paragraph `x` has nothing under it.
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(app.document.text(), "\ncd");
        // The Delete key does join.
        press(&mut app, KeyCode::Delete);
        assert_eq!(app.document.text(), "cd");
    }

    #[test]
    fn keys_that_change_nothing_do_not_mark_the_document_as_modified() {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('i'));
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Delete);
        press(&mut app, KeyCode::Char('\t'));
        press(&mut app, KeyCode::Char('🙂'));
        assert_eq!(app.document.text(), "");
        assert!(!app.modified);
    }

    #[test]
    fn shortcuts_with_ctrl_or_alt_do_not_type() {
        let mut app = app_with("a");
        // Ctrl+B has no command yet, and Alt is not used at all.
        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            app.on_key(KeyEvent::new(KeyCode::Char('b'), modifiers), WIDE);
        }
        // Shift is part of typing a capital letter, so it is allowed.
        app.on_key(KeyEvent::new(KeyCode::Char('B'), KeyModifiers::SHIFT), WIDE);
        assert_eq!(app.document.text(), "aB");
    }

    // ----- Moving -----

    #[test]
    fn words_and_document_ends_in_normal_mode() {
        let mut app = app_showing("uno dos tres\ncuatro");
        press(&mut app, KeyCode::Char('w'));
        assert_eq!(cursor(&app), (0, 4));
        press(&mut app, KeyCode::Char('e'));
        assert_eq!(cursor(&app), (0, 6));
        press(&mut app, KeyCode::Char('b'));
        assert_eq!(cursor(&app), (0, 4));

        press(&mut app, KeyCode::Char('G'));
        assert_eq!(cursor(&app), (1, 6));
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(app.pending.len(), 1);
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(cursor(&app), (0, 0));
        assert!(app.pending.is_empty());
    }

    #[test]
    fn ctrl_arrows_move_by_word_while_typing() {
        let mut app = app_with("uno dos tres");
        press_ctrl(&mut app, KeyCode::Left);
        assert_eq!(cursor(&app), (0, 8));
        press_ctrl(&mut app, KeyCode::Left);
        assert_eq!(cursor(&app), (0, 4));
        press_ctrl(&mut app, KeyCode::Right);
        assert_eq!(cursor(&app), (0, 8));
        press_ctrl(&mut app, KeyCode::Home);
        assert_eq!(cursor(&app), (0, 0));
        press_ctrl(&mut app, KeyCode::End);
        assert_eq!(cursor(&app), (0, 12));
        assert_eq!(app.mode, Mode::Insert);
    }

    #[test]
    fn a_half_typed_command_can_be_cancelled_or_replaced() {
        let mut app = app_showing("uno\ndos");
        // `g` then Esc: nothing happens.
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Esc);
        assert!(app.pending.is_empty());
        assert_eq!(cursor(&app), (0, 0));

        // `g` then `j`: `gj` is not a command, but `j` still moves down.
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('j'));
        assert!(app.pending.is_empty());
        assert_eq!(cursor(&app), (1, 0));
    }

    #[test]
    fn text_wraps_at_the_right_margin_and_the_cursor_follows() {
        // Thirteen 5-letter words: 65 cells exactly fill the first line.
        let mut app = app_with(&"abcd ".repeat(13));
        assert_eq!(app.layout.lines().len(), 1);

        type_text(&mut app, "x");
        assert_eq!(app.layout.lines().len(), 2);
        let cell = app.layout.cell_of(app.cursor);
        assert_eq!((cell.row, cell.col), (1, 1));

        // Finishing a word that does not fit moves the whole word down.
        let mut app = app_with(&"abcd ".repeat(12));
        type_text(&mut app, "abcde");
        assert_eq!(app.layout.lines().len(), 1);
        type_text(&mut app, "f");
        let cell = app.layout.cell_of(app.cursor);
        assert_eq!((cell.row, cell.col), (1, 6));
    }

    #[test]
    fn up_and_down_remember_the_column() {
        let mut app = app_showing("aaaaaaaaaa\nbb\ncccccccccc");
        click_sheet(&mut app, 10 + 8, 6);
        assert_eq!(cursor(&app), (0, 8));

        press(&mut app, KeyCode::Char('j'));
        assert_eq!(cursor(&app), (1, 2));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(cursor(&app), (2, 8));
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Up);
        assert_eq!(cursor(&app), (0, 8));

        // Moving sideways forgets the remembered column.
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('h'));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(cursor(&app), (2, 1));
    }

    #[test]
    fn up_and_down_stop_at_the_first_and_last_lines() {
        let mut app = app_with("uno\ndos");
        press(&mut app, KeyCode::Down);
        assert_eq!(cursor(&app), (1, 3));
        press(&mut app, KeyCode::PageUp);
        assert_eq!(cursor(&app), (0, 3));
        press(&mut app, KeyCode::PageDown);
        assert_eq!(cursor(&app), (1, 3));
    }

    #[test]
    fn left_and_right_cross_paragraphs() {
        let mut app = app_showing("ab\ncd");
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(cursor(&app), (0, 2));
        press(&mut app, KeyCode::Right);
        assert_eq!(cursor(&app), (1, 0));
        // Backspace in Normal mode only moves.
        press(&mut app, KeyCode::Backspace);
        assert_eq!(cursor(&app), (0, 2));
        assert_eq!(app.document.text(), "ab\ncd");
    }

    #[test]
    fn home_and_end_work_on_the_visible_line() {
        // Two full lines and a bit: 13 words per line.
        let mut app = app_showing(&"abcd ".repeat(30));
        click_sheet(&mut app, 10 + 20, 6 + 1);
        assert_eq!(cursor(&app), (0, 85));

        press(&mut app, KeyCode::Home);
        assert_eq!(cursor(&app), (0, 65));
        press(&mut app, KeyCode::End);
        // Before the space that ends the wrapped line.
        assert_eq!(cursor(&app), (0, 129));

        press(&mut app, KeyCode::Char('0'));
        assert_eq!(cursor(&app), (0, 65));
        press(&mut app, KeyCode::Char('$'));
        assert_eq!(cursor(&app), (0, 129));
    }

    // ----- Mouse -----

    #[test]
    fn a_click_puts_the_cursor_on_the_text_under_it() {
        let mut app = app_showing("primera linea\nsegunda");
        click_sheet(&mut app, 10 + 3, 6);
        assert_eq!(cursor(&app), (0, 3));
        click_sheet(&mut app, 10 + 2, 6 + 1);
        assert_eq!(cursor(&app), (1, 2));
        // To the right of a short line: the end of that line.
        click_sheet(&mut app, 10 + 40, 6 + 1);
        assert_eq!(cursor(&app), (1, 7));
    }

    #[test]
    fn a_click_on_a_margin_lands_on_the_nearest_text() {
        let mut app = app_showing("primera linea\nsegunda");
        // Left margin of the second line, then the top margin.
        click_sheet(&mut app, 2, 6 + 1);
        assert_eq!(cursor(&app), (1, 0));
        click_sheet(&mut app, 10 + 5, 1);
        assert_eq!(cursor(&app), (0, 5));
    }

    #[test]
    fn a_click_below_the_text_goes_to_the_end_of_the_document() {
        let mut app = app_showing("primera linea\nsegunda");
        click_sheet(&mut app, 10 + 1, 6 + 20);
        assert_eq!(cursor(&app), (1, 7));
    }

    #[test]
    fn a_click_on_the_desk_does_nothing() {
        let mut app = app_showing("hola");
        press(&mut app, KeyCode::Char('l'));
        // The top-left corner of a wide canvas is desk, not sheet.
        click(&mut app, WIDE, WIDE.x, WIDE.y);
        assert_eq!(cursor(&app), (0, 1));
    }

    #[test]
    fn typing_past_the_last_line_starts_a_new_page() {
        let mut app = App::new();
        app.on_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE), SMALL);
        for _ in 0..54 {
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), SMALL);
        }
        assert_eq!(app.layout.page_count(), 2);
        let cell = app.layout.cell_of(app.cursor);
        assert_eq!((cell.page, cell.row), (1, 0));

        // The view followed the cursor onto the second sheet.
        let area = app.document.page.text_area();
        let on_screen = app
            .viewport(SMALL)
            .to_screen(1, i64::from(area.col), i64::from(area.row));
        assert!(on_screen.is_some());
        assert!(app.scroll_row > 0);
    }

    #[test]
    fn the_wheel_scrolls_without_moving_the_cursor() {
        let mut app = app_with("hola");
        wheel(&mut app, SMALL, MouseEventKind::ScrollDown);
        assert_eq!(app.scroll_row, WHEEL_STEP);
        assert_eq!(cursor(&app), (0, 4));

        wheel(&mut app, SMALL, MouseEventKind::ScrollUp);
        wheel(&mut app, SMALL, MouseEventKind::ScrollUp);
        assert_eq!(app.scroll_row, 0);
    }

    #[test]
    fn scrolling_stops_at_the_end_of_the_last_sheet() {
        let mut app = App::new();
        for _ in 0..100 {
            wheel(&mut app, SMALL, MouseEventKind::ScrollDown);
        }
        let (_, max_row) = Viewport::max_scroll(SMALL, &app.document.page, 1);
        assert_eq!(app.scroll_row, max_row);
        // One sheet (66 rows), one row of desk above and one of shadow below.
        assert_eq!(max_row, 68 - usize::from(SMALL.height));
    }

    #[test]
    fn a_canvas_that_fits_the_sheet_does_not_scroll_sideways() {
        let mut app = App::new();
        wheel(&mut app, WIDE, MouseEventKind::ScrollRight);
        assert_eq!(app.scroll_col, 0);
    }

    // ----- The command line -----

    #[test]
    fn a_colon_opens_the_command_line_and_esc_or_backspace_close_it() {
        let mut app = app_showing("hola");
        type_text(&mut app, ":");
        assert_eq!(app.mode, Mode::Command);
        type_text(&mut app, "wq");
        assert_eq!(app.command_line, "wq");
        // Keys typed here are not commands and not text for the page.
        assert_eq!(app.document.text(), "hola");

        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.command_line, "");
        assert!(app.running);

        type_text(&mut app, ":q");
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.mode, Mode::Command);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn a_colon_is_ordinary_text_while_typing() {
        let app = app_with("nota: :w no es un comando aquí");
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(app.document.text(), "nota: :w no es un comando aquí");
    }

    #[test]
    fn unknown_commands_are_reported_and_the_note_goes_away_with_the_next_key() {
        let mut app = App::new();
        command(&mut app, "blink");
        assert_eq!(error(&app), Some("Unknown command: blink"));
        assert_eq!(app.mode, Mode::Normal);

        press(&mut app, KeyCode::Char('j'));
        assert!(app.message.is_none());
        // An empty command line is not an error.
        command(&mut app, "");
        assert!(app.message.is_none());
    }

    #[test]
    fn w_needs_a_name_the_first_time_and_remembers_it() {
        let folder = TestFolder::new("w-name");
        let mut app = app_with("Hola mundo");

        command(&mut app, "w");
        assert_eq!(error(&app), Some("No file name yet. Type :w name"));
        assert!(app.modified);

        // The extension is added when it is missing.
        command(&mut app, &format!("w {}", folder.file("carta")));
        // A name without an extension is saved as `.odt`.
        let path = folder.file("carta.odt");
        assert_eq!(app.message.as_ref().unwrap().text, format!("Saved {path}"));
        assert!(error(&app).is_none());
        assert_eq!(app.file.as_deref(), Some(Path::new(&path)));
        assert!(!app.modified);
        assert_eq!(saved_text(&path), "Hola mundo");

        // From now on a bare `:w` writes to the same file.
        press(&mut app, KeyCode::Char('G'));
        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, " otra vez");
        assert!(app.modified);
        command(&mut app, "w");
        assert!(!app.modified);
        assert_eq!(saved_text(&path), "Hola mundo otra vez");
    }

    #[test]
    fn w_does_not_replace_a_file_it_did_not_write_unless_forced() {
        let folder = TestFolder::new("w-existing");
        let path = folder.file("ajeno.fodt");
        fs::write(&path, "documento de otra persona").unwrap();

        let mut app = app_with("mío");
        command(&mut app, &format!("w {path}"));
        assert_eq!(
            error(&app),
            Some(format!("{path} already exists. Use :w! to replace it").as_str())
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "documento de otra persona"
        );
        assert!(app.file.is_none() && app.modified);

        command(&mut app, &format!("w! {path}"));
        assert!(error(&app).is_none());
        assert!(fs::read_to_string(&path).unwrap().contains(">mío</text:p>"));
        // Having written it once, saving again needs no force.
        command(&mut app, "w");
        assert!(error(&app).is_none());
    }

    #[test]
    fn the_extension_typed_chooses_the_format_of_the_file() {
        let folder = TestFolder::new("w-formats");
        let mut app = app_with("hola");
        // The package word processors use: a ZIP archive.
        command(&mut app, &format!("w {}", folder.file("carta.odt")));
        assert_eq!(error(&app), None);
        assert!(
            fs::read(folder.file("carta.odt"))
                .unwrap()
                .starts_with(b"PK")
        );
        // The same document as one XML file that can be read as text.
        command(&mut app, &format!("w {}", folder.file("carta.fodt")));
        assert_eq!(error(&app), None);
        let flat = fs::read_to_string(folder.file("carta.fodt")).unwrap();
        assert!(flat.contains(">hola</text:p>"));
        assert_eq!(
            app.file.as_deref(),
            Some(Path::new(&folder.file("carta.fodt")))
        );
        // Both hold the same, and either can be opened.
        for name in ["carta.odt", "carta.fodt", "CARTA.ODT"] {
            if name == "CARTA.ODT" {
                fs::copy(folder.file("carta.odt"), folder.file(name)).unwrap();
            }
            let mut other = App::new();
            command(&mut other, &format!("e {}", folder.file(name)));
            assert_eq!(error(&other), None, "{name}");
            assert_eq!(other.document, app.document, "{name}");
            assert!(other.lost.is_empty(), "{name}");
        }
    }

    #[test]
    fn a_name_without_extension_opens_whichever_file_there_is() {
        let folder = TestFolder::new("e-either");
        let mut app = app_with("plano");
        command(&mut app, &format!("w {}", folder.file("carta.fodt")));

        // Only the `.fodt` exists: that is the one meant, and saving
        // again keeps writing to it.
        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("carta")));
        assert_eq!(other.document.text(), "plano");
        assert_eq!(
            other.file.as_deref(),
            Some(Path::new(&folder.file("carta.fodt")))
        );
        press_keys(&mut other, "x");
        command(&mut other, "w");
        assert_eq!(error(&other), None);
        assert_eq!(saved_text(&folder.file("carta.fodt")), "lano");
        assert!(!Path::new(&folder.file("carta.odt")).exists());

        // With both, the `.odt` is the one meant.
        let mut app = app_with("paquete");
        command(&mut app, &format!("w {}", folder.file("carta")));
        assert_eq!(
            app.file.as_deref(),
            Some(Path::new(&folder.file("carta.odt")))
        );
        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("carta")));
        assert_eq!(other.document.text(), "paquete");
        // And the other one is still reached by its whole name.
        command(&mut other, &format!("e {}", folder.file("carta.fodt")));
        assert_eq!(other.document.text(), "lano");
    }

    #[test]
    fn other_kinds_of_file_are_refused_by_name() {
        let folder = TestFolder::new("w-extension");
        let mut app = app_with("hola");
        command(&mut app, &format!("w {}", folder.file("carta.docx")));
        assert_eq!(
            error(&app),
            Some("Cannot save .docx files, only .odt and .fodt")
        );
        assert!(fs::read_dir(&folder.0).unwrap().next().is_none());
    }

    #[test]
    fn a_failed_save_is_reported_and_keeps_the_document_modified() {
        let folder = TestFolder::new("w-failure");
        let mut app = app_with("hola");
        command(
            &mut app,
            &format!("w {}", folder.file("no-such-folder/carta")),
        );
        assert!(error(&app).unwrap().starts_with("Could not save "));
        assert!(app.modified && app.file.is_none());
    }

    #[test]
    fn q_refuses_to_lose_changes() {
        let folder = TestFolder::new("q");
        let mut app = app_with("hola");
        command(&mut app, "q");
        assert!(app.running);
        assert!(error(&app).unwrap().starts_with("Unsaved changes."));

        command(&mut app, &format!("w {}", folder.file("carta")));
        command(&mut app, "q");
        assert!(!app.running);

        // `:q!` leaves even with changes, and `:q` leaves when there are none.
        let mut app = app_with("hola");
        command(&mut app, "q!");
        assert!(!app.running);
        let mut app = App::new();
        command(&mut app, "quit");
        assert!(!app.running);
    }

    #[test]
    fn wq_saves_and_quits_only_if_the_save_worked() {
        let folder = TestFolder::new("wq");
        let mut app = app_with("hola");
        command(&mut app, "wq");
        assert!(app.running);
        assert_eq!(error(&app), Some("No file name yet. Type :w name"));

        command(&mut app, &format!("wq {}", folder.file("carta")));
        assert!(!app.running);
        assert!(Path::new(&folder.file("carta.odt")).exists());
    }

    #[test]
    fn ctrl_s_saves_or_asks_for_a_name() {
        let folder = TestFolder::new("ctrl-s");
        let mut app = app_with("hola");
        // Without a name: the command line opens, ready for one.
        press_ctrl(&mut app, KeyCode::Char('s'));
        assert_eq!(app.mode, Mode::Command);
        assert_eq!(app.command_line, "w ");
        type_text(&mut app, &folder.file("carta"));
        press(&mut app, KeyCode::Enter);
        assert!(!app.modified);

        // With a name: it saves at once, even while typing.
        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, " y más");
        press_ctrl(&mut app, KeyCode::Char('s'));
        assert_eq!(app.mode, Mode::Insert);
        assert!(!app.modified);
        assert_eq!(saved_text(&folder.file("carta.odt")), "hola y más");
    }

    #[test]
    fn ctrl_q_quits_unless_there_are_unsaved_changes() {
        let mut app = app_with("hola");
        press_ctrl(&mut app, KeyCode::Char('q'));
        assert!(app.running);
        assert!(error(&app).unwrap().starts_with("Unsaved changes."));

        let mut app = App::new();
        press_ctrl(&mut app, KeyCode::Char('q'));
        assert!(!app.running);
    }

    #[test]
    fn file_names_get_an_extension_and_a_home_folder() {
        let path = |name| file_path(name, Some("/home/omar"), "save");
        assert_eq!(path("carta"), Ok(PathBuf::from("carta.odt")));
        assert_eq!(path("carta.odt"), Ok(PathBuf::from("carta.odt")));
        assert_eq!(path("carta.fodt"), Ok(PathBuf::from("carta.fodt")));
        assert_eq!(path("Carta.FODT"), Ok(PathBuf::from("Carta.FODT")));
        assert_eq!(
            path("docs/mi carta"),
            Ok(PathBuf::from("docs/mi carta.odt"))
        );
        assert_eq!(
            path("~/docs/carta"),
            Ok(PathBuf::from("/home/omar/docs/carta.odt"))
        );
        assert_eq!(
            path("carta.txt"),
            Err("Cannot save .txt files, only .odt and .fodt".to_string())
        );
        // Without a known home folder the name is used as typed.
        assert_eq!(
            file_path("~/carta", None, "save"),
            Ok(PathBuf::from("~/carta.odt"))
        );
        assert_eq!(
            file_path("carta.pdf", None, "open"),
            Err("Cannot open .pdf files, only .odt and .fodt".to_string())
        );
    }

    // ----- Undo and redo -----

    #[test]
    fn u_takes_back_a_run_of_typing_and_capital_u_brings_it_back() {
        let mut app = app_with("hola mundo");
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "");
        assert_eq!(cursor(&app), (0, 0));
        assert!(!app.modified);

        press(&mut app, KeyCode::Char('U'));
        assert_eq!(app.document.text(), "hola mundo");
        assert_eq!(cursor(&app), (0, 10));
        assert!(app.modified);
    }

    #[test]
    fn each_paragraph_typed_is_undone_on_its_own() {
        let mut app = app_with("uno\ndos\ntres");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "uno\ndos\n");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "uno\n");
        press_ctrl(&mut app, KeyCode::Char('y'));
        assert_eq!(app.document.text(), "uno\ndos\n");
        // Ctrl+Z and Ctrl+Y do not leave Insert mode.
        assert_eq!(app.mode, Mode::Insert);
    }

    #[test]
    fn moving_the_cursor_or_clicking_starts_a_new_undo_step() {
        let mut app = app_with("uno");
        press(&mut app, KeyCode::Left);
        type_text(&mut app, "X");
        click_sheet(&mut app, 10, 6);
        type_text(&mut app, "Y");
        assert_eq!(app.document.text(), "YunXo");

        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "unXo");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "uno");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "");
    }

    #[test]
    fn corrections_while_typing_belong_to_the_same_step() {
        let mut app = app_with("holx");
        press(&mut app, KeyCode::Backspace);
        type_text(&mut app, "a");
        assert_eq!(app.document.text(), "hola");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "");
    }

    #[test]
    fn commands_of_normal_mode_are_undone_one_by_one() {
        let mut app = app_showing("abc\ndef");
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('o'));
        type_text(&mut app, "nuevo");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.document.text(), "c\nnuevo\ndef");

        // The typing, then the `o`, then each `x`.
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "c\n\ndef");
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "c\ndef");
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "bc\ndef");
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "abc\ndef");
        assert_eq!(cursor(&app), (0, 0));
        assert!(!app.modified);
    }

    #[test]
    fn capital_o_is_redone_with_the_cursor_on_the_new_paragraph() {
        let mut app = app_showing("uno");
        press(&mut app, KeyCode::Char('O'));
        type_text(&mut app, "cero");
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('u'));
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "uno");

        press(&mut app, KeyCode::Char('U'));
        assert_eq!(app.document.text(), "\nuno");
        assert_eq!(cursor(&app), (0, 0));
    }

    #[test]
    fn undo_and_redo_say_when_there_is_nothing_left() {
        let mut app = App::new();
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.message.as_ref().unwrap().text, "Nothing to undo");
        press(&mut app, KeyCode::Char('U'));
        assert_eq!(app.message.as_ref().unwrap().text, "Nothing to redo");
        assert!(error(&app).is_none());
    }

    #[test]
    fn undoing_back_to_the_saved_text_clears_the_modified_mark() {
        let folder = TestFolder::new("undo-saved");
        let mut app = app_with("hola");
        command(&mut app, &format!("w {}", folder.file("carta")));
        press(&mut app, KeyCode::Char('a'));
        type_text(&mut app, "!");
        assert!(app.modified);

        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "hola");
        assert!(!app.modified);
        // Undoing past the save makes it differ from the file again.
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "");
        assert!(app.modified);
    }

    // ----- Opening files -----

    #[test]
    fn e_opens_a_file_that_was_saved_before() {
        let folder = TestFolder::new("open");
        let mut app = app_with("Primera línea\n\n  con espacios  y símbolos & < >");
        command(&mut app, &format!("w {}", folder.file("carta")));

        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("carta")));
        assert_eq!(other.document, app.document);
        assert_eq!(other.file, app.file);
        assert_eq!(
            other.message.as_ref().unwrap().text,
            format!("Opened {}", folder.file("carta.odt"))
        );
        assert!(!other.modified && other.lost.is_empty());
        assert_eq!(cursor(&other), (0, 0));

        // An opened file is edited and saved again without ceremony.
        press(&mut other, KeyCode::Char('i'));
        type_text(&mut other, "> ");
        command(&mut other, "w");
        assert!(error(&other).is_none() && !other.modified);
        let saved = saved_text(&folder.file("carta.odt"));
        assert!(saved.starts_with("> Primera línea\n"));
    }

    #[test]
    fn e_with_a_new_name_starts_an_empty_document_with_that_name() {
        let folder = TestFolder::new("open-new");
        let mut app = App::new();
        command(&mut app, &format!("e {}", folder.file("nueva")));
        assert_eq!(
            app.message.as_ref().unwrap().text,
            format!("New file: {}", folder.file("nueva.odt"))
        );
        assert_eq!(app.document.text(), "");

        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, "hola");
        command(&mut app, "w");
        assert!(Path::new(&folder.file("nueva.odt")).exists());
    }

    #[test]
    fn e_refuses_to_drop_unsaved_changes() {
        let folder = TestFolder::new("open-unsaved");
        let mut saved = app_with("guardado");
        command(&mut saved, &format!("w {}", folder.file("carta")));

        let mut app = app_with("sin guardar");
        command(&mut app, &format!("e {}", folder.file("carta")));
        assert!(error(&app).unwrap().starts_with("Unsaved changes."));
        assert_eq!(app.document.text(), "sin guardar");

        command(&mut app, &format!("e! {}", folder.file("carta")));
        assert_eq!(app.document.text(), "guardado");
        assert!(!app.modified);
        // The history belongs to the document that was replaced: it is gone.
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.document.text(), "guardado");
        assert_eq!(app.message.as_ref().unwrap().text, "Nothing to undo");
    }

    #[test]
    fn e_reports_files_it_cannot_read() {
        let folder = TestFolder::new("open-bad");
        fs::write(folder.file("roto.fodt"), "esto no es XML").unwrap();
        let mut app = app_with("hola");

        command(&mut app, &format!("e! {}", folder.file("roto")));
        let expected = format!(
            "Cannot open {}: it is not valid XML",
            folder.file("roto.fodt")
        );
        assert!(error(&app).unwrap().starts_with(&expected));
        // The document on screen is untouched.
        assert_eq!(app.document.text(), "hola");
        assert!(app.file.is_none());

        command(&mut app, "e");
        assert_eq!(error(&app), Some("Which file? Type :e name"));
        command(&mut app, &format!("e! {}", folder.file("carta.docx")));
        assert_eq!(
            error(&app),
            Some("Cannot open .docx files, only .odt and .fodt")
        );
        // A file that is called `.odt` and is something else.
        fs::write(folder.file("falso.odt"), "esto no es un ZIP").unwrap();
        command(&mut app, &format!("e! {}", folder.file("falso")));
        let expected = format!(
            "Cannot open {}: it is not an .odt file (not a ZIP archive)",
            folder.file("falso.odt")
        );
        assert_eq!(error(&app), Some(expected.as_str()));
        assert_eq!(app.document.text(), "hola");
    }

    #[test]
    fn a_file_opened_with_losses_is_not_saved_over_by_accident() {
        let folder = TestFolder::new("open-lossy");
        let path = folder.file("rico.fodt");
        // A file from another program, with a table Retro Writer cannot
        // hold: one with cells merged.
        let table = "<table:table xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\">\
                     <table:table-row><table:table-cell table:number-columns-spanned=\"2\">\
                     <text:p>celda</text:p></table:table-cell><table:covered-table-cell/></table:table-row>\
                     </table:table></office:text>";
        let xml = retro_odf::fodt::to_fodt(&app_showing("texto").document)
            .replace("</office:text>", table);
        fs::write(&path, &xml).unwrap();

        let mut app = App::new();
        command(&mut app, &format!("e {path}"));
        assert_eq!(app.document.text(), "texto\ncelda");
        assert_eq!(app.lost, ["tables"]);
        assert_eq!(error(&app), Some("Opened in part. Left out: tables"));

        // A plain :w and Ctrl+S refuse, and the file stays as it was.
        let refusal =
            "Not saved. :w! saves anyway, :w newname keeps the original, which has: tables";
        command(&mut app, "w");
        assert_eq!(error(&app), Some(refusal));
        press_ctrl(&mut app, KeyCode::Char('s'));
        assert_eq!(error(&app), Some(refusal));
        assert_eq!(fs::read_to_string(&path).unwrap(), xml);

        // Saving under another name needs no force and leaves the original alone.
        command(&mut app, &format!("w {}", folder.file("copia")));
        assert!(error(&app).is_none() && app.lost.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), xml);

        // Opening it again and forcing replaces it; after that it is an
        // ordinary file of ours.
        command(&mut app, &format!("e {path}"));
        command(&mut app, "w!");
        assert!(error(&app).is_none() && app.lost.is_empty());
        assert!(!fs::read_to_string(&path).unwrap().contains("table:table"));
        command(&mut app, "w");
        assert!(error(&app).is_none());
    }

    #[test]
    fn ctrl_o_asks_for_the_file_to_open() {
        let mut app = App::new();
        press_ctrl(&mut app, KeyCode::Char('o'));
        assert_eq!(app.mode, Mode::Command);
        assert_eq!(app.command_line, "e ");
    }

    #[test]
    fn the_program_can_be_started_with_a_file_name() {
        let folder = TestFolder::new("start");
        let mut saved = app_with("guardado");
        command(&mut saved, &format!("w {}", folder.file("carta")));

        // What `main` does with `rwriter carta`.
        let mut app = App::new();
        assert!(app.open(&folder.file("carta"), false));
        assert_eq!(app.document.text(), "guardado");
        assert_eq!(app.mode, Mode::Normal);

        // A name with no file yet: an empty document that will be saved there.
        let mut app = App::new();
        assert!(app.open(&folder.file("otra"), false));
        assert_eq!(
            app.file.as_deref(),
            Some(Path::new(&folder.file("otra.odt")))
        );
        assert!(!app.modified);
    }

    // ----- Selecting: Visual mode -----

    fn press_shift(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::SHIFT), WIDE);
    }

    fn press_keys(app: &mut App, keys: &str) {
        for character in keys.chars() {
            press(app, KeyCode::Char(character));
        }
    }

    /// The selected text, or "" when nothing is selected.
    fn selected(app: &App) -> String {
        match app.selection() {
            Some((start, end)) => app.document.text_between(start, end),
            None => String::new(),
        }
    }

    fn info(app: &App) -> &str {
        app.message
            .as_ref()
            .map_or("", |message| message.text.as_str())
    }

    fn mouse(app: &mut App, kind: MouseEventKind, col: i64, row: i64, modifiers: KeyModifiers) {
        let (column, row) = app
            .viewport(WIDE)
            .to_screen(0, col, row)
            .expect("cell is on screen");
        let event = MouseEvent {
            kind,
            column,
            row,
            modifiers,
        };
        app.on_mouse(event, &bare(WIDE));
    }

    /// Presses the left button on one cell of the first sheet, drags to
    /// another and lets go. Columns and rows count from the text area.
    fn drag(app: &mut App, from: (i64, i64), to: (i64, i64)) {
        let none = KeyModifiers::NONE;
        let left = MouseButton::Left;
        mouse(
            app,
            MouseEventKind::Down(left),
            10 + from.0,
            6 + from.1,
            none,
        );
        mouse(app, MouseEventKind::Drag(left), 10 + to.0, 6 + to.1, none);
        mouse(app, MouseEventKind::Up(left), 10 + to.0, 6 + to.1, none);
    }

    #[test]
    fn v_selects_the_character_under_the_cursor_and_movements_stretch_it() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "v");
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "u");
        press_keys(&mut app, "e");
        assert_eq!(selected(&app), "uno");
        press_keys(&mut app, "w");
        assert_eq!(selected(&app), "uno d");
        press(&mut app, KeyCode::End);
        assert_eq!(selected(&app), "uno dos tres");
        // Moving back past where it started selects the other way.
        press_keys(&mut app, "0");
        assert_eq!(selected(&app), "u");
    }

    #[test]
    fn the_selection_can_run_backwards_and_swap_ends() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wvh");
        // The character where it started stays selected.
        assert_eq!(selected(&app), " d");
        assert_eq!(cursor(&app), (0, 3));
        press_keys(&mut app, "o");
        assert_eq!(cursor(&app), (0, 4));
        press_keys(&mut app, "e");
        assert_eq!(selected(&app), " dos");
    }

    #[test]
    fn escape_and_v_leave_visual_mode_without_touching_the_text() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "ve");
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert_eq!(cursor(&app), (0, 2));
        press_keys(&mut app, "vv");
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert_eq!(app.document.text(), "uno dos");
        assert!(!app.modified);
    }

    #[test]
    fn a_selection_can_cross_paragraphs_and_take_their_breaks() {
        let mut app = app_showing("uno\n\ndos");
        press_keys(&mut app, "lvjj");
        assert_eq!(selected(&app), "no\n\ndo");
        // At the end of a paragraph the cursor sits on its break.
        let mut app = app_showing("uno\ndos");
        press_keys(&mut app, "v$");
        assert_eq!(selected(&app), "uno\n");
        press_keys(&mut app, "d");
        assert_eq!(app.document.text(), "dos");
    }

    #[test]
    fn ctrl_a_selects_everything() {
        let mut app = app_showing("uno\ndos");
        press_ctrl(&mut app, KeyCode::Char('a'));
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "uno\ndos");

        let mut app = app_with("uno\ndos");
        press_ctrl(&mut app, KeyCode::Char('a'));
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(selected(&app), "uno\ndos");
    }

    // ----- Selecting: Shift, the way Word does -----

    #[test]
    fn shift_with_a_movement_selects_from_normal_mode() {
        let mut app = app_showing("uno dos tres");
        press_shift(&mut app, KeyCode::Right);
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "un");
        app.on_key(
            KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::CONTROL),
            WIDE,
        );
        assert_eq!(selected(&app), "uno d");
    }

    #[test]
    fn shift_selects_while_typing_and_stops_at_the_cursor() {
        let mut app = app_with("uno dos");
        press_shift(&mut app, KeyCode::Left);
        press_shift(&mut app, KeyCode::Left);
        press_shift(&mut app, KeyCode::Left);
        // Still typing: the bar cursor is at the start of what is selected.
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(selected(&app), "dos");
        assert_eq!(cursor(&app), (0, 4));
        press_shift(&mut app, KeyCode::Home);
        assert_eq!(selected(&app), "uno dos");
    }

    #[test]
    fn typing_over_a_selection_replaces_it_in_one_undo_step() {
        let mut app = app_with("uno dos");
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('a'));
        for _ in 0..3 {
            press_shift(&mut app, KeyCode::Left);
        }
        type_text(&mut app, "tres");
        assert_eq!(app.document.text(), "uno tres");
        assert_eq!(app.anchor, None);

        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "uno dos");
        press_ctrl(&mut app, KeyCode::Char('y'));
        assert_eq!(app.document.text(), "uno tres");
    }

    #[test]
    fn backspace_delete_and_enter_act_on_the_selection_while_typing() {
        for (key, expected) in [
            (KeyCode::Backspace, "uno "),
            (KeyCode::Delete, "uno "),
            (KeyCode::Enter, "uno \n"),
        ] {
            let mut app = app_with("uno dos");
            for _ in 0..3 {
                press_shift(&mut app, KeyCode::Left);
            }
            press(&mut app, key);
            assert_eq!(app.document.text(), expected);
            assert_eq!(app.mode, Mode::Insert);
            press_ctrl(&mut app, KeyCode::Char('z'));
            assert_eq!(app.document.text(), "uno dos");
        }
    }

    #[test]
    fn a_plain_movement_drops_the_selection_made_while_typing() {
        let mut app = app_with("uno dos tres");
        press(&mut app, KeyCode::Home);
        for _ in 0..7 {
            press_shift(&mut app, KeyCode::Right);
        }
        assert_eq!(selected(&app), "uno dos");
        // As in Word: Right goes to the end of what was selected, Left to
        // its start.
        press(&mut app, KeyCode::Right);
        assert_eq!((app.anchor, cursor(&app)), (None, (0, 7)));

        for _ in 0..3 {
            press_shift(&mut app, KeyCode::Left);
        }
        press(&mut app, KeyCode::Left);
        assert_eq!((app.anchor, cursor(&app)), (None, (0, 4)));

        press_shift(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::End);
        assert_eq!((app.anchor, cursor(&app)), (None, (0, 12)));
        assert_eq!(app.document.text(), "uno dos tres");
    }

    // ----- Copy, cut and paste -----

    #[test]
    fn y_copies_and_p_pastes_after_the_cursor() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "vey");
        assert_eq!(info(&app), "Copied 3 characters");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (0, 0)));
        assert_eq!(app.document.text(), "uno dos");
        assert_eq!(app.take_copied().as_deref(), Some("uno"));
        assert_eq!(app.take_copied(), None);

        // `p` puts it after the character under the cursor and leaves the
        // cursor on the last character put in, so pasting again carries on.
        press_keys(&mut app, "$p");
        assert_eq!(app.document.text(), "uno dosuno");
        assert_eq!(cursor(&app), (0, 9));
        press_keys(&mut app, "p");
        assert_eq!(app.document.text(), "uno dosunouno");
    }

    #[test]
    fn capital_p_and_ctrl_v_paste_at_the_cursor() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "vey");
        press_keys(&mut app, "wP");
        assert_eq!(app.document.text(), "uno unodos");
        // The character that was under the cursor still is.
        assert_eq!(cursor(&app), (0, 7));
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno unounodos");

        // While typing, Ctrl+V pastes at the bar.
        press(&mut app, KeyCode::Char('i'));
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno unounounodos");
        assert_eq!((app.mode, cursor(&app)), (Mode::Insert, (0, 13)));
    }

    #[test]
    fn d_cuts_and_each_cut_or_paste_is_one_undo_step() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wvwhd");
        assert_eq!(info(&app), "Cut 4 characters");
        assert_eq!(app.document.text(), "uno tres");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (0, 4)));
        assert!(app.modified);

        press_keys(&mut app, "$p");
        assert_eq!(app.document.text(), "uno tresdos ");
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno tres");
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno dos tres");
        // Undoing puts the cursor back where it was, with nothing selected.
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert!(!app.modified);
        press_keys(&mut app, "UU");
        assert_eq!(app.document.text(), "uno tresdos ");
    }

    #[test]
    fn the_word_shortcuts_copy_cut_and_paste_while_typing() {
        let mut app = app_with("uno dos");
        for _ in 0..3 {
            press_shift(&mut app, KeyCode::Left);
        }
        press_ctrl(&mut app, KeyCode::Char('c'));
        // As in Word, copying leaves the selection in place.
        assert_eq!(selected(&app), "dos");
        assert_eq!(info(&app), "Copied 3 characters");

        press(&mut app, KeyCode::End);
        type_text(&mut app, " ");
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno dos dos");

        press_shift(&mut app, KeyCode::Home);
        press_ctrl(&mut app, KeyCode::Char('x'));
        assert_eq!(app.document.text(), "");
        assert_eq!(app.mode, Mode::Insert);
        press_ctrl(&mut app, KeyCode::Char('v'));
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno dos dosuno dos dos");
    }

    #[test]
    fn pasting_over_a_selection_replaces_it() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "vey");
        press_keys(&mut app, "wvep");
        assert_eq!(app.document.text(), "uno uno tres");
        assert_eq!(app.mode, Mode::Normal);
        // Replacing is one step.
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno dos tres");
    }

    #[test]
    fn several_paragraphs_are_copied_and_pasted_with_their_breaks() {
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "vj$y");
        assert_eq!(info(&app), "Copied 8 characters");
        press_keys(&mut app, "GP");
        assert_eq!(app.document.text(), "uno\ndos\ntresuno\ndos\n");
        assert_eq!(cursor(&app), (4, 0));
    }

    #[test]
    fn c_cuts_the_selection_and_starts_typing() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "vec");
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "cero");
        assert_eq!(app.document.text(), "cero dos");
    }

    #[test]
    fn delete_and_backspace_remove_the_selection_without_copying_it() {
        for key in [KeyCode::Delete, KeyCode::Backspace] {
            let mut app = app_showing("uno dos");
            press_keys(&mut app, "ve");
            press(&mut app, key);
            assert_eq!(app.document.text(), " dos");
            assert_eq!(app.mode, Mode::Normal);
            press_keys(&mut app, "p");
            assert!(info(&app).starts_with("Nothing to paste."));
        }
    }

    #[test]
    fn copy_and_cut_say_when_nothing_is_selected() {
        let mut app = app_showing("uno");
        press_ctrl(&mut app, KeyCode::Char('c'));
        assert_eq!(info(&app), "Nothing selected");
        press_ctrl(&mut app, KeyCode::Char('x'));
        assert_eq!(info(&app), "Nothing selected");
        assert_eq!(app.document.text(), "uno");
        assert_eq!(app.take_copied(), None);
    }

    #[test]
    fn what_was_copied_survives_opening_another_file() {
        let folder = TestFolder::new("clipboard");
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "vey");
        command(&mut app, &format!("e {}", folder.file("otro")));
        press_keys(&mut app, "P");
        assert_eq!(app.document.text(), "uno");
    }

    // ----- Text pasted by the terminal -----

    #[test]
    fn text_pasted_by_the_terminal_goes_in_at_the_cursor() {
        let mut app = app_with("uno ");
        // Terminals send a carriage return for every line break.
        app.on_paste("dos\rtres", WIDE);
        assert_eq!(app.document.text(), "uno dos\ntres");
        assert_eq!(cursor(&app), (1, 4));
        // All of it is one step for undo.
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(app.document.text(), "uno ");

        // In Normal mode too, and over a selection it replaces.
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "ve");
        app.on_paste("cero", WIDE);
        assert_eq!(app.document.text(), "cero dos");
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn pasting_reports_the_characters_it_had_to_leave_out() {
        let mut app = app_with("");
        app.on_paste("hola 😀 日本", WIDE);
        assert_eq!(app.document.text(), "hola  ");
        assert_eq!(
            error(&app),
            Some("Left out 3 characters that do not fit in one cell")
        );
    }

    #[test]
    fn text_pasted_into_the_command_line_stays_on_one_line() {
        let mut app = app_showing("uno");
        type_text(&mut app, ":w ");
        app.on_paste("carta\nq!\n", WIDE);
        assert_eq!(app.command_line, "w carta");
        assert_eq!(app.document.text(), "uno");
    }

    // ----- Selecting with the mouse -----

    #[test]
    fn dragging_selects_and_enters_visual_mode() {
        let mut app = app_showing("uno dos tres\ncuatro");
        drag(&mut app, (4, 0), (6, 0));
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "dos");
        // Backwards, and across lines.
        drag(&mut app, (2, 1), (8, 0));
        assert_eq!(selected(&app), "tres\ncua");
        press_keys(&mut app, "y");
        assert_eq!(info(&app), "Copied 8 characters");
    }

    #[test]
    fn dragging_while_typing_selects_the_way_word_does() {
        let mut app = app_with("uno dos tres");
        drag(&mut app, (4, 0), (7, 0));
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(selected(&app), "dos");
        type_text(&mut app, "2");
        assert_eq!(app.document.text(), "uno 2 tres");
    }

    #[test]
    fn a_click_without_dragging_selects_nothing_and_drops_the_selection() {
        let mut app = app_showing("uno dos tres");
        drag(&mut app, (4, 0), (4, 0));
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert_eq!(cursor(&app), (0, 4));

        press_keys(&mut app, "ve");
        click_sheet(&mut app, 10, 6);
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert_eq!(cursor(&app), (0, 0));
    }

    #[test]
    fn dragging_off_the_sheet_selects_up_to_the_nearest_text() {
        let mut app = app_showing("uno dos\ntres");
        let left = MouseButton::Left;
        mouse(
            &mut app,
            MouseEventKind::Down(left),
            14,
            6,
            KeyModifiers::NONE,
        );
        // Far to the right of the text and below it, in the bottom margin.
        mouse(
            &mut app,
            MouseEventKind::Drag(left),
            80,
            30,
            KeyModifiers::NONE,
        );
        assert_eq!(selected(&app), "dos\ntres");
        // And onto the desk to the left of the sheet, at the first line.
        let (x, y) = app.viewport(WIDE).to_screen(0, 0, 6).unwrap();
        let event = MouseEvent {
            kind: MouseEventKind::Drag(left),
            column: x - 2,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(event, &bare(WIDE));
        assert_eq!(selected(&app), "uno d");
    }

    #[test]
    fn shift_click_stretches_the_selection_to_the_click() {
        let mut app = app_showing("uno dos tres");
        let down = MouseEventKind::Down(MouseButton::Left);
        mouse(&mut app, down, 10 + 4, 6, KeyModifiers::NONE);
        mouse(&mut app, down, 10 + 10, 6, KeyModifiers::SHIFT);
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "dos tre");
        mouse(&mut app, down, 10 + 1, 6, KeyModifiers::SHIFT);
        assert_eq!(selected(&app), "no d");
    }

    #[test]
    fn a_double_click_selects_the_word() {
        let mut app = app_showing("uno dos tres");
        click_sheet(&mut app, 10 + 5, 6);
        click_sheet(&mut app, 10 + 5, 6);
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "dos");
        // A third click selects the whole paragraph, as `V` does.
        click_sheet(&mut app, 10 + 5, 6);
        assert_eq!((app.mode, app.lines), (Mode::Visual, true));
        assert_eq!(app.selected_paragraphs(), Some((0, 0)));
        assert_eq!(selected(&app), "uno dos tres");
        // A fourth is a plain click again.
        click_sheet(&mut app, 10 + 5, 6);
        assert_eq!(
            (app.mode, app.anchor, app.lines),
            (Mode::Normal, None, false)
        );
        assert_eq!(cursor(&app), (0, 5));

        // Two clicks on different words are two clicks.
        click_sheet(&mut app, 10 + 1, 6);
        click_sheet(&mut app, 10 + 9, 6);
        assert_eq!(app.anchor, None);

        // While typing, the bar ends up after the word.
        let mut app = app_with("uno dos tres");
        click_sheet(&mut app, 10 + 5, 6);
        click_sheet(&mut app, 10 + 5, 6);
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(selected(&app), "dos");
        assert_eq!(cursor(&app), (0, 7));
    }

    #[test]
    fn dragging_to_the_edge_of_the_window_scrolls() {
        // Enough paragraphs for several screens.
        let mut app = app_showing(&"linea\n".repeat(60));
        let left = MouseButton::Left;
        let (x, y) = app.viewport(SMALL).to_screen(0, 12, 8).unwrap();
        let at = |kind, column, row| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(at(MouseEventKind::Down(left), x, y), &bare(SMALL));
        assert_eq!(app.scroll_row, 0);
        for _ in 0..5 {
            app.on_mouse(
                at(MouseEventKind::Drag(left), x, SMALL.bottom() - 1),
                &bare(SMALL),
            );
        }
        assert_eq!(app.scroll_row, 5);
        // The selection follows the text that scrolled into view.
        assert_eq!(app.anchor, Some(TextPosition::new(2, 2)));
        assert_eq!(
            app.cursor.paragraph,
            2 + (SMALL.bottom() - 1 - y) as usize + 5
        );
    }

    // ----- The ribbon -----

    /// The screen of a 120 x 40 terminal: title bar, ribbon, ruler, canvas
    /// and status bar.
    fn whole_screen() -> Screen {
        crate::view::screen(Rect::new(0, 0, 120, 40))
    }

    /// A press of the left button on a cell of a screen.
    fn click_at(app: &mut App, screen: &Screen, x: u16, y: u16) {
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(event, screen);
    }

    /// Clicks on the button of the open tab that has this label.
    fn click_button(app: &mut App, label: &str) {
        let screen = whole_screen();
        let strip = Strip::new(app.tab, screen.ribbon.width);
        let placed = strip
            .buttons
            .iter()
            .find(|placed| placed.label == label)
            .unwrap_or_else(|| panic!("no button {label:?} on the open tab"));
        click_at(app, &screen, placed.col + 1, screen.ribbon.y);
    }

    #[test]
    fn a_click_on_the_name_of_a_tab_opens_it() {
        let mut app = app_showing("uno");
        let screen = whole_screen();
        assert_eq!(app.tab, Tab::Home);
        // " RETRO WRITER " ends at column 13; FILE is at 15-20, HOME at 22-27.
        click_at(&mut app, &screen, 16, 0);
        assert_eq!(app.tab, Tab::File);
        click_at(&mut app, &screen, 27, 0);
        assert_eq!(app.tab, Tab::Home);
        // The rest of the title bar is not a tab.
        for x in [0, 5, 14, 21, 28, 100] {
            click_at(&mut app, &screen, x, 0);
            assert_eq!(app.tab, Tab::Home, "column {x}");
        }
        // Changing tab touches neither the text nor the cursor.
        assert_eq!(
            (cursor(&app), app.mode, app.modified),
            ((0, 0), Mode::Normal, false)
        );
    }

    #[test]
    fn a_click_on_a_button_does_what_its_key_does() {
        let mut app = app_showing("uno dos\ntres");
        let screen = whole_screen();
        // "Bold" is drawn at columns 33-38 of the ribbon's first row, and
        // its key under it: both rows are the button.
        click_at(&mut app, &screen, 34, 1);
        assert_eq!(marked(&app), "{B:uno} dos|tres");
        click_at(&mut app, &screen, 38, 2);
        assert_eq!(marked(&app), "uno dos|tres");
        // Column 32 is the line between two groups, column 0 is empty.
        click_at(&mut app, &screen, 32, 1);
        click_at(&mut app, &screen, 0, 1);
        assert_eq!(marked(&app), "uno dos|tres");
        assert!(!app.is_ready(Command::Redo));

        click_button(&mut app, "Center");
        click_button(&mut app, "Underline");
        click_button(&mut app, "Numbers");
        assert_eq!(marked(&app), "(C)# {U:uno} dos|tres");
        // Each click is a step of its own for undo.
        click_button(&mut app, "Undo");
        assert_eq!(marked(&app), "(C){U:uno} dos|tres");
        click_button(&mut app, "Undo");
        click_button(&mut app, "Undo");
        assert_eq!(marked(&app), "uno dos|tres");
        click_button(&mut app, "Redo");
        assert_eq!(marked(&app), "(C)uno dos|tres");
        // A second click on what is on switches it off.
        click_button(&mut app, "Center");
        assert_eq!(marked(&app), "uno dos|tres");
    }

    #[test]
    fn buttons_act_on_the_selection_and_on_what_is_typed_next() {
        let mut app = app_showing("uno dos\ntres");
        // Select "no dos" and the start of the next paragraph.
        press_keys(&mut app, "lvj");
        click_button(&mut app, "Italic");
        click_button(&mut app, "Bullets");
        assert_eq!(marked(&app), "* u{I:no dos}|* {I:tr}es");
        // The selection is still there for the next button.
        assert_eq!(app.mode, Mode::Visual);
        click_button(&mut app, "Cut");
        assert_eq!(marked(&app), "* ues");
        assert_eq!(app.mode, Mode::Normal);
        click_button(&mut app, "Paste");
        assert_eq!(marked(&app), "* u{I:no dos}|* {I:tr}es");

        // While typing, a format button chooses how the next letters look.
        let mut app = app_with("uno ");
        click_button(&mut app, "Bold");
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "dos");
        click_button(&mut app, "Bold");
        type_text(&mut app, " tres");
        assert_eq!(marked(&app), "uno {B:dos} tres");
    }

    #[test]
    fn the_buttons_tell_what_is_on_and_what_they_can_act_on() {
        let mut app = app_showing("uno dos\ntres");
        assert!(app.is_on(Command::AlignLeft));
        for command in [Command::Bold, Command::AlignCenter, Command::Bullets] {
            assert!(!app.is_on(command), "{command:?}");
        }
        assert!(!app.is_ready(Command::Undo) && !app.is_ready(Command::Redo));
        assert!(!app.is_ready(Command::Cut) && !app.is_ready(Command::Copy));
        assert!(app.is_ready(Command::Paste) && app.is_ready(Command::Bold));

        click_button(&mut app, "Bold");
        click_button(&mut app, "Right");
        click_button(&mut app, "Bullets");
        assert!(app.is_on(Command::Bold) && app.is_on(Command::AlignRight));
        assert!(app.is_on(Command::Bullets) && !app.is_on(Command::Numbers));
        assert!(!app.is_on(Command::AlignLeft));
        assert!(app.is_ready(Command::Undo) && !app.is_ready(Command::Redo));

        // Over a selection, a button is on only if all of it is: that is
        // when a click would switch it off.
        press_keys(&mut app, "v");
        assert!(app.is_on(Command::Bold) && app.is_ready(Command::Cut));
        press_keys(&mut app, "e");
        assert_eq!(selected(&app), "uno");
        assert!(app.is_on(Command::Bold));
        press_keys(&mut app, "w");
        assert_eq!(selected(&app), "uno d");
        assert!(!app.is_on(Command::Bold));
        // The second paragraph is not in the list and is aligned left.
        press_keys(&mut app, "j");
        assert!(!app.is_on(Command::Bullets) && !app.is_on(Command::AlignRight));
        assert!(!app.is_on(Command::AlignLeft));

        // With nothing selected it is the character under the cursor.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "gg");
        assert!(app.is_on(Command::Bold));
        press_keys(&mut app, "w");
        assert!(!app.is_on(Command::Bold));
        // At the end of a paragraph, where the cursor is left after
        // typing, it is the last character.
        let mut app = app_with("uno");
        press(&mut app, KeyCode::Esc);
        click_button(&mut app, "Bold");
        assert_eq!((marked(&app).as_str(), cursor(&app)), ("{B:uno}", (0, 3)));
        assert!(app.is_on(Command::Bold) && app.format_at_cursor().bold);
        click_button(&mut app, "Bold");
        assert_eq!(marked(&app), "uno");
        assert!(!app.is_on(Command::Bold));

        // While typing, it is what the next letter will look like.
        let mut app = app_with("uno");
        assert!(!app.is_on(Command::Italic));
        press_ctrl(&mut app, KeyCode::Char('i'));
        assert!(app.is_on(Command::Italic));
    }

    #[test]
    fn a_dimmed_button_still_says_why_when_clicked() {
        let mut app = app_showing("uno");
        click_button(&mut app, "Undo");
        assert_eq!(info(&app), "Nothing to undo");
        click_button(&mut app, "Copy");
        assert_eq!(info(&app), "Nothing selected");
        assert!(app.running && !app.modified);
        // The note of one button does not outlive the next click.
        app.tab = Tab::Home;
        click_button(&mut app, "Left");
        assert_eq!(info(&app), "");
    }

    #[test]
    fn the_file_tab_asks_for_names_saves_and_quits() {
        let folder = TestFolder::new("ribbon-file");
        let mut app = app_with("hola");
        click_at(&mut app, &whole_screen(), 16, 0);
        assert_eq!(app.tab, Tab::File);

        // Without a name yet, Save asks for one, like Ctrl+S.
        click_button(&mut app, "Save");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "w "));
        // Another button drops the half-typed command and does its own.
        click_button(&mut app, "Open");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "e "));
        click_button(&mut app, "Save as");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "w "));
        type_text(&mut app, &folder.file("carta"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(error(&app), None);
        assert!(!app.modified);
        assert!(Path::new(&folder.file("carta.odt")).exists());

        // With a name, Save saves; Quit refuses to lose changes.
        press(&mut app, KeyCode::Char('i'));
        type_text(&mut app, " mundo");
        click_button(&mut app, "Quit");
        assert!(app.running);
        assert!(error(&app).is_some_and(|text| text.starts_with("Unsaved changes")));
        click_button(&mut app, "Save");
        assert_eq!(error(&app), None);
        assert!(!app.modified);
        assert_eq!(saved_text(&folder.file("carta.odt")), "hola mundo");
        click_button(&mut app, "Quit");
        assert!(!app.running);
    }

    #[test]
    fn a_button_clicked_from_the_command_line_keeps_the_selection_it_was_opened_with() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "ve:bol");
        assert_eq!(app.mode, Mode::Command);
        click_button(&mut app, "Underline");
        // The command line is gone, unfinished; the selection got the format.
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Visual, ""));
        assert_eq!(marked(&app), "{U:uno} dos");
        // A tab can be opened without leaving the command line.
        press_keys(&mut app, ":w");
        click_at(&mut app, &whole_screen(), 16, 0);
        assert_eq!((app.tab, app.mode), (Tab::File, Mode::Command));
        assert_eq!(app.command_line, "w");
    }

    #[test]
    fn a_click_finds_the_short_labels_of_a_narrow_terminal() {
        let mut app = app_showing("uno dos");
        let screen = crate::view::screen(Rect::new(0, 0, 80, 30));
        // On 80 columns "Bold" is drawn as " B " at columns 33-35, and
        // " Ctr " (Center) at 49-53.
        click_at(&mut app, &screen, 34, 1);
        click_at(&mut app, &screen, 50, 2);
        assert_eq!(marked(&app), "(C){B:uno} dos");
        // On 120 columns those same cells belong to other buttons.
        let mut app = app_showing("uno dos");
        click_at(&mut app, &whole_screen(), 50, 2);
        assert_eq!(marked(&app), "{U:uno} dos");
    }

    #[test]
    fn a_terminal_too_short_for_the_ribbon_has_no_tabs_to_click() {
        let mut app = app_showing("uno dos");
        let screen = crate::view::screen(Rect::new(0, 0, 120, 15));
        assert!(screen.ribbon.is_empty());
        click_at(&mut app, &screen, 16, 0);
        assert_eq!(app.tab, Tab::Home);
        // Row 1 is the ruler there, and row 2 the desk above the sheet.
        click_at(&mut app, &screen, 34, 1);
        click_at(&mut app, &screen, 34, 2);
        assert_eq!(marked(&app), "uno dos");
        assert!(!app.modified);
    }

    #[test]
    fn a_click_on_the_ribbon_does_not_start_a_drag() {
        let mut app = app_showing("uno dos\ntres");
        let screen = whole_screen();
        click_button(&mut app, "Bold");
        // The mouse moves down onto the sheet with the button still held.
        let (x, y) = app.viewport(screen.canvas).to_screen(0, 14, 7).unwrap();
        let drag = MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(drag, &screen);
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
        assert_eq!(cursor(&app), (0, 0));
    }

    // ----- Whole paragraphs: V, dd, yy -----

    /// The paragraphs selected whole, as their numbers.
    fn lines(app: &App) -> Option<(usize, usize)> {
        app.selected_paragraphs()
    }

    #[test]
    fn capital_v_selects_whole_paragraphs() {
        let mut app = app_showing("uno dos\ntres\ncuatro");
        press_keys(&mut app, "wV");
        assert_eq!((app.mode, app.lines), (Mode::Visual, true));
        assert_eq!(lines(&app), Some((0, 0)));
        // All of the paragraph, wherever in it the cursor is.
        assert_eq!(selected(&app), "uno dos");
        assert_eq!(cursor(&app), (0, 4));
        // Moving takes in more paragraphs, in either direction.
        press_keys(&mut app, "j");
        assert_eq!(lines(&app), Some((0, 1)));
        assert_eq!(selected(&app), "uno dos\ntres");
        press_keys(&mut app, "kk");
        assert_eq!(lines(&app), Some((0, 0)));
        press_keys(&mut app, "G");
        assert_eq!(lines(&app), Some((0, 2)));
        // `o` jumps to the other end, as in any selection.
        press_keys(&mut app, "o");
        assert_eq!(cursor(&app), (0, 4));
        assert_eq!(lines(&app), Some((0, 2)));
        // V again ends it; so does Esc.
        press_keys(&mut app, "V");
        assert_eq!(
            (app.mode, app.anchor, app.lines),
            (Mode::Normal, None, false)
        );
        press_keys(&mut app, "V");
        press(&mut app, KeyCode::Esc);
        assert_eq!(
            (app.mode, app.anchor, app.lines),
            (Mode::Normal, None, false)
        );
        assert!(!app.modified);
    }

    #[test]
    fn v_and_capital_v_switch_between_the_two_ways_of_selecting() {
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "wvl");
        assert_eq!(selected(&app), "do");
        press_keys(&mut app, "V");
        assert_eq!((app.mode, app.lines), (Mode::Visual, true));
        assert_eq!(selected(&app), "uno dos");
        // Back to characters: from where the selection started to the cursor.
        press_keys(&mut app, "v");
        assert_eq!((app.mode, app.lines), (Mode::Visual, false));
        assert_eq!(selected(&app), "do");
        press_keys(&mut app, "v");
        assert_eq!(app.mode, Mode::Normal);
        // While typing, V is a letter.
        let mut app = app_with("a");
        type_text(&mut app, "V");
        assert_eq!((app.document.text().as_str(), app.lines), ("aV", false));
    }

    #[test]
    fn yy_copies_the_paragraph_and_p_puts_it_below() {
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "jlyy");
        assert_eq!(info(&app), "Copied 1 paragraph");
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        assert_eq!((cursor(&app), app.mode), ((1, 1), Mode::Normal));
        // For other programs, a whole line ends in a line break.
        assert_eq!(app.take_copied().as_deref(), Some("dos\n"));

        press_keys(&mut app, "p");
        assert_eq!(app.document.text(), "uno\ndos\ndos\ntres");
        // The cursor is at the start of what came in.
        assert_eq!(cursor(&app), (2, 0));
        press_keys(&mut app, "ggP");
        assert_eq!(app.document.text(), "dos\nuno\ndos\ndos\ntres");
        assert_eq!(cursor(&app), (0, 0));
        // After the last paragraph too.
        press_keys(&mut app, "Gp");
        assert_eq!(app.document.text(), "dos\nuno\ndos\ndos\ntres\ndos");
        assert_eq!(cursor(&app), (5, 0));
        // Each paste is one step for undo.
        press_keys(&mut app, "uu");
        assert_eq!(app.document.text(), "uno\ndos\ndos\ntres");
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        assert!(!app.modified);
    }

    #[test]
    fn dd_cuts_the_paragraph_and_the_next_one_takes_its_place() {
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "jldd");
        assert_eq!(info(&app), "Cut 1 paragraph");
        assert_eq!(app.document.text(), "uno\ntres");
        assert_eq!(cursor(&app), (1, 0));
        // The last one: the cursor goes up to the new last paragraph.
        press_keys(&mut app, "dd");
        assert_eq!(
            (app.document.text().as_str(), cursor(&app)),
            ("uno", (0, 0))
        );
        // The only one: an empty paragraph is left.
        press_keys(&mut app, "dd");
        assert_eq!((app.document.text().as_str(), cursor(&app)), ("", (0, 0)));
        assert_eq!(app.document.paragraphs().len(), 1);
        // Even an empty paragraph is cut, and pasted back as one.
        press_keys(&mut app, "dd");
        assert_eq!(info(&app), "Cut 1 paragraph");
        press_keys(&mut app, "p");
        assert_eq!(app.document.paragraphs().len(), 2);

        // One `u` for each `dd`; and what was cut last is what `p` gives.
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "dddd");
        assert_eq!(app.document.text(), "tres");
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "dos\ntres");
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        press_keys(&mut app, "Gp");
        assert_eq!(app.document.text(), "uno\ndos\ntres\ndos");
    }

    #[test]
    fn a_paragraph_moved_whole_keeps_its_formats_and_its_style() {
        let mut app = app_showing("Titulo\nuno dos\ntres");
        // A centered bold title, and a list item.
        press_ctrl(&mut app, KeyCode::Char('b'));
        press_ctrl(&mut app, KeyCode::Char('e'));
        press_keys(&mut app, "j");
        command(&mut app, "bullets");
        assert_eq!(marked(&app), "(C){B:Titulo}|* uno dos|tres");

        // dd on the title, then p below the last paragraph.
        press_keys(&mut app, "ggddGp");
        assert_eq!(marked(&app), "* uno dos|tres|(C){B:Titulo}");
        // The item moved below it: the paragraphs around are untouched.
        press_keys(&mut app, "ggddGp");
        assert_eq!(marked(&app), "tres|(C){B:Titulo}|* uno dos");
        // And back above everything.
        press_keys(&mut app, "ddggP");
        assert_eq!(marked(&app), "* uno dos|tres|(C){B:Titulo}");
    }

    #[test]
    fn the_keys_of_a_selection_work_on_whole_paragraphs() {
        let mut app = app_showing("uno\ndos\ntres\ncuatro");
        // y: copy two paragraphs; the cursor goes to the first.
        press_keys(&mut app, "jVjy");
        assert_eq!(info(&app), "Copied 2 paragraphs");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (1, 0)));
        assert_eq!(app.take_copied().as_deref(), Some("dos\ntres\n"));
        press_keys(&mut app, "ggP");
        assert_eq!(app.document.text(), "dos\ntres\nuno\ndos\ntres\ncuatro");

        // d: cut them; the paragraph below moves up.
        press_keys(&mut app, "Vjd");
        assert_eq!(info(&app), "Cut 2 paragraphs");
        assert_eq!(app.document.text(), "uno\ndos\ntres\ncuatro");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (0, 0)));

        // Backspace deletes without copying: the clipboard is unchanged.
        press_keys(&mut app, "GV");
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        press_keys(&mut app, "ggP");
        assert_eq!(app.document.text(), "dos\ntres\nuno\ndos\ntres");

        // c: one empty paragraph is left to type in.
        press_keys(&mut app, "Vjc");
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "nuevo");
        assert_eq!(app.document.text(), "nuevo\nuno\ndos\ntres");
        assert_eq!(cursor(&app), (0, 5));
    }

    #[test]
    fn pasting_whole_paragraphs_over_a_selection_replaces_it() {
        // Paragraphs over paragraphs: they take their place.
        let mut app = app_showing("uno\ndos\ntres\ncuatro");
        press_keys(&mut app, "yyjVjp");
        assert_eq!(app.document.text(), "uno\nuno\ncuatro");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (1, 0)));
        // One step for undo, even though it is a paste and a removal.
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "uno\ndos\ntres\ncuatro");
        // Over every paragraph of the document.
        press_keys(&mut app, "ggVGp");
        assert_eq!(app.document.text(), "uno");

        // Paragraphs over a piece of text: below what is left of it.
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "jyykwvep");
        assert_eq!(app.document.text(), "uno \ntres\ntres");
        assert_eq!(cursor(&app), (1, 0));

        // A piece of text over paragraphs: it gets a paragraph of its own.
        let mut app = app_showing("uno dos\ntres\ncuatro");
        press_keys(&mut app, "veyjVjp");
        assert_eq!(app.document.text(), "uno dos\nuno");
        // Text from another program the same.
        press_keys(&mut app, "ggV");
        app.on_paste("fuera", WIDE);
        assert_eq!(app.document.text(), "fuera\nuno");
    }

    #[test]
    fn while_typing_whole_paragraphs_are_pasted_at_the_cursor() {
        let mut app = app_showing("uno\ndos tres");
        press_keys(&mut app, "yyjwi");
        press_ctrl(&mut app, KeyCode::Char('v'));
        // As in Word: the paragraph and its break go in where the cursor
        // is, and what was after the cursor starts a new paragraph.
        assert_eq!(app.document.text(), "uno\ndos uno\ntres");
        assert_eq!((app.mode, cursor(&app)), (Mode::Insert, (2, 0)));
        // In Normal mode Ctrl+V puts them above, like `P`.
        press(&mut app, KeyCode::Esc);
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno\ndos uno\nuno\ntres");
        assert_eq!(cursor(&app), (2, 0));
    }

    #[test]
    fn formats_and_styles_reach_every_paragraph_selected_whole() {
        let mut app = app_showing("uno dos\n\ntres");
        press_keys(&mut app, "VG");
        press_ctrl(&mut app, KeyCode::Char('b'));
        press_ctrl(&mut app, KeyCode::Char('e'));
        assert_eq!(marked(&app), "(C){B:uno dos}|(C)|(C){B:tres}");
        // The selection is still there for the next command.
        assert_eq!((app.mode, lines(&app)), (Mode::Visual, Some((0, 2))));
        // Through the command line too, which gives the selection back.
        press_keys(&mut app, ":numbers");
        press(&mut app, KeyCode::Enter);
        assert_eq!(marked(&app), "(C)# {B:uno dos}|(C)# |(C)# {B:tres}");
        assert_eq!((app.mode, lines(&app)), (Mode::Visual, Some((0, 2))));
        // An empty paragraph selected whole can be cut.
        let mut app = app_showing("uno\n\ntres");
        press_keys(&mut app, "jVd");
        assert_eq!(app.document.text(), "uno\ntres");
    }

    #[test]
    fn a_triple_click_while_typing_selects_the_text_of_the_paragraph() {
        let mut app = app_with("uno dos\ntres");
        for _ in 0..3 {
            click_sheet(&mut app, 10 + 2, 6);
        }
        assert_eq!((app.mode, app.lines), (Mode::Insert, false));
        assert_eq!(selected(&app), "uno dos");
        assert_eq!(cursor(&app), (0, 7));
        // Typing replaces it, as with any selection.
        type_text(&mut app, "x");
        assert_eq!(app.document.text(), "x\ntres");
        // A drag after a triple click selects by characters again.
        let mut app = app_showing("uno dos\ntres");
        for _ in 0..3 {
            click_sheet(&mut app, 10 + 2, 6);
        }
        assert!(app.lines);
        drag(&mut app, (2, 0), (5, 0));
        assert_eq!((app.lines, selected(&app).as_str()), (false, "o do"));
    }

    // ----- Tables -----

    /// The document as text, with each table row on a line of its own,
    /// `[a|b|c]`, and each picture as its size in cells before the text of
    /// its paragraph: `{10x6}caption`.
    fn shape(app: &App) -> String {
        let document = &app.document;
        let mut lines = Vec::new();
        let mut index = 0;
        while index < document.paragraphs().len() {
            match document.row_of(index) {
                Some(row) if row.start == index => {
                    let cells: Vec<String> = document.paragraphs()[row.clone()]
                        .iter()
                        .map(|cell| cell.text())
                        .collect();
                    lines.push(format!("[{}]", cells.join("|")));
                    index = row.end;
                }
                _ => {
                    let paragraph = &document.paragraphs()[index];
                    let picture = paragraph.picture().map_or(String::new(), |picture| {
                        format!("{{{}x{}}}", picture.cols, picture.rows)
                    });
                    lines.push(format!("{picture}{}", paragraph.text()));
                    index += 1;
                }
            }
        }
        assert!(document.is_well_formed(), "{lines:?}");
        lines.join("\n")
    }

    /// An app whose document is "antes", a table of two columns whose
    /// cells hold `cells` in reading order, and "después". The cursor is
    /// at the start of the first cell, in Normal mode.
    fn app_with_table(cells: &[&str]) -> App {
        let mut app = app_showing("antes\ndespués");
        press_keys(&mut app, "j");
        command(&mut app, &format!("table 2x{}", cells.len() / 2));
        press_keys(&mut app, "i");
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                press(&mut app, KeyCode::Tab);
            }
            type_text(&mut app, cell);
        }
        press(&mut app, KeyCode::Esc);
        app.move_to(TextPosition::new(1, 0));
        app
    }

    #[test]
    fn the_table_command_puts_a_table_in_at_the_cursor() {
        let mut app = app_showing("uno");
        command(&mut app, "table 2x2");
        assert_eq!(shape(&app), "[|]\n[|]\nuno");
        assert_eq!((cursor(&app), app.mode), ((0, 0), Mode::Normal));
        assert_eq!(
            info(&app),
            "Table of 2 columns and 2 rows. Tab goes to the next cell"
        );
        assert!(app.modified);
        // One step for undo.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno");
        press_keys(&mut app, "U");
        assert_eq!(shape(&app), "[|]\n[|]\nuno");

        // In the middle of a paragraph: it is cut in two around the table.
        let mut app = app_showing("unodos");
        press_keys(&mut app, "lll");
        command(&mut app, "table 1 1");
        assert_eq!(shape(&app), "uno\n[]\ndos");
        assert_eq!(cursor(&app), (1, 0));
        // Without a size: three columns and two rows. With one number:
        // that many columns.
        let mut app = app_showing("");
        command(&mut app, "table");
        assert_eq!(shape(&app), "[||]\n[||]\n");
        let mut app = app_showing("");
        command(&mut app, "table 4");
        assert_eq!(shape(&app), "[|||]\n[|||]\n");
        assert_eq!(
            info(&app),
            "Table of 4 columns and 2 rows. Tab goes to the next cell"
        );

        // What cannot be made says why, and nothing changes.
        for (size, problem) in [
            ("0", "Usage: :table COLUMNS ROWS, as in :table 3x4"),
            ("2x0", "Usage: :table COLUMNS ROWS, as in :table 3x4"),
            ("dos", "Usage: :table COLUMNS ROWS, as in :table 3x4"),
            ("2x2x2", "Usage: :table COLUMNS ROWS, as in :table 3x4"),
            ("2x999", "Usage: :table COLUMNS ROWS, as in :table 3x4"),
            ("17x2", "Too many columns: at most 16 fit on the page"),
        ] {
            let mut app = app_showing("uno");
            command(&mut app, &format!("table {size}"));
            assert_eq!(error(&app), Some(problem), "{size}");
            assert_eq!(shape(&app), "uno");
            assert!(!app.modified);
        }
        let mut app = app_with_table(&["a", "b"]);
        command(&mut app, "table 2x2");
        assert_eq!(error(&app), Some("A table cannot go inside another table"));
        assert_eq!(shape(&app), "antes\n[a|b]\ndespués");
    }

    #[test]
    fn tab_goes_from_cell_to_cell_and_adds_a_row_after_the_last() {
        let mut app = app_showing("");
        command(&mut app, "table 2x1");
        press_keys(&mut app, "i");
        type_text(&mut app, "a");
        press(&mut app, KeyCode::Tab);
        assert_eq!(cursor(&app), (1, 0));
        type_text(&mut app, "b");
        // After the last cell: a new row, and its first cell.
        press(&mut app, KeyCode::Tab);
        assert_eq!(shape(&app), "[a|b]\n[|]\n");
        assert_eq!((cursor(&app), app.mode), ((2, 0), Mode::Insert));
        type_text(&mut app, "c");
        // Back, while typing: after the text that is there, to go on.
        press(&mut app, KeyCode::BackTab);
        assert_eq!(cursor(&app), (1, 1));
        press(&mut app, KeyCode::BackTab);
        assert_eq!(cursor(&app), (0, 1));
        // Before the first cell there is nowhere to go.
        press(&mut app, KeyCode::BackTab);
        assert_eq!(cursor(&app), (0, 1));
        assert_eq!(shape(&app), "[a|b]\n[c|]\n");
        // The new row is its own step for undo, apart from what is typed.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "[a|b]\n[|]\n");
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "[a|b]\n");

        // In Normal mode Tab goes to the start of the cell.
        let mut app = app_with_table(&["uno", "dos", "tres", "cuatro"]);
        press(&mut app, KeyCode::Tab);
        assert_eq!(cursor(&app), (2, 0));
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        assert_eq!(cursor(&app), (4, 0));
        press(&mut app, KeyCode::BackTab);
        assert_eq!(cursor(&app), (3, 0));
        // With a selection open, a new row lets go of it: the text it
        // was anchored to has moved down.
        app.move_to(TextPosition::new(5, 0));
        press_keys(&mut app, "vh");
        assert_eq!((app.mode, cursor(&app)), (Mode::Visual, (4, 6)));
        press(&mut app, KeyCode::Tab);
        assert_eq!(
            (app.mode, app.anchor, cursor(&app)),
            (Mode::Normal, None, (5, 0))
        );
        press_keys(&mut app, "u");
        // Outside a table, Tab does nothing.
        press_keys(&mut app, "gg");
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(cursor(&app), (0, 0));
        assert_eq!(shape(&app), "antes\n[uno|dos]\n[tres|cuatro]\ndespués");
    }

    #[test]
    fn enter_in_a_cell_goes_to_the_cell_below_and_then_out_of_the_table() {
        let mut app = app_with_table(&["a", "b", "c", "d"]);
        press(&mut app, KeyCode::Tab);
        press_keys(&mut app, "i");
        press(&mut app, KeyCode::Enter);
        // Same column, next row, after its text.
        assert_eq!(cursor(&app), (4, 1));
        // From the last row: the paragraph after the table.
        press(&mut app, KeyCode::Enter);
        assert_eq!(cursor(&app), (5, 7));
        assert_eq!(shape(&app), "antes\n[a|b]\n[c|d]\ndespués");
        assert!(!app.history.can_undo() || app.document.paragraphs().len() == 6);

        // A table that ends the document (rows can be pasted there): Enter
        // in its last row makes a paragraph to go on writing in.
        let mut app = app_with_table(&["a", "b"]);
        press_keys(&mut app, "yyGp");
        assert_eq!(shape(&app), "antes\n[a|b]\ndespués\n[a|b]");
        press_keys(&mut app, "i");
        press(&mut app, KeyCode::Enter);
        assert_eq!(shape(&app), "antes\n[a|b]\ndespués\n[a|b]\n");
        assert_eq!(cursor(&app), (6, 0));
        type_text(&mut app, "x");
        assert_eq!(app.document.paragraphs()[6].cell(), None);
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "uu");
        assert_eq!(shape(&app), "antes\n[a|b]\ndespués\n[a|b]");

        // Over a selection, Enter empties it first, as anywhere.
        let mut app = app_with_table(&["uno", "dos"]);
        press_keys(&mut app, "i");
        app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT), WIDE);
        press(&mut app, KeyCode::Enter);
        assert_eq!(shape(&app), "antes\n[no|dos]\ndespués");
        assert_eq!(cursor(&app), (3, 7));
    }

    #[test]
    fn in_a_table_the_lines_of_vim_are_rows() {
        let mut app = app_with_table(&["a", "b", "c", "d", "e", "f"]);
        // `dd` takes the row of the cursor, whatever cell it is in.
        press(&mut app, KeyCode::Tab);
        press_keys(&mut app, "dd");
        assert_eq!(shape(&app), "antes\n[c|d]\n[e|f]\ndespués");
        assert_eq!(info(&app), "Cut 1 row");
        assert_eq!(cursor(&app), (1, 0));
        // `p` puts it back below the row of the cursor, `P` above it.
        press(&mut app, KeyCode::Tab);
        press_keys(&mut app, "p");
        assert_eq!(shape(&app), "antes\n[c|d]\n[a|b]\n[e|f]\ndespués");
        assert_eq!(cursor(&app), (3, 0));
        press_keys(&mut app, "lP");
        assert_eq!(shape(&app), "antes\n[c|d]\n[a|b]\n[a|b]\n[e|f]\ndespués");
        press_keys(&mut app, "uu");
        assert_eq!(shape(&app), "antes\n[c|d]\n[e|f]\ndespués");

        // `yy` copies a row; `dj` takes it and the one below.
        press_keys(&mut app, "yy");
        assert_eq!(info(&app), "Copied 1 row");
        press_keys(&mut app, "dj");
        assert_eq!(info(&app), "Cut 2 rows");
        assert_eq!(shape(&app), "antes\ndespués");
        press_keys(&mut app, "u");

        // `V` selects whole rows, and shows them selected whole.
        app.move_to(TextPosition::new(2, 0));
        press_keys(&mut app, "V");
        assert_eq!(app.selected_paragraphs(), Some((1, 2)));
        assert_eq!(
            app.highlight(),
            Some((TextPosition::new(1, 0), TextPosition::new(2, 2)))
        );
        press_keys(&mut app, "j");
        assert_eq!(app.selected_paragraphs(), Some((1, 4)));
        press_keys(&mut app, "d");
        assert_eq!(shape(&app), "antes\ndespués");
        press_keys(&mut app, "u");
        // Down from text into a table, the row it reaches is taken whole.
        press_keys(&mut app, "ggVjd");
        assert_eq!(shape(&app), "[e|f]\ndespués");
        press_keys(&mut app, "u");

        // `cc` empties the row and leaves the cursor in its first cell.
        app.move_to(TextPosition::new(4, 1));
        press_keys(&mut app, "cc");
        assert_eq!(shape(&app), "antes\n[c|d]\n[|]\ndespués");
        assert_eq!((cursor(&app), app.mode), ((3, 0), Mode::Insert));
        type_text(&mut app, "x");
        press(&mut app, KeyCode::Esc);
        // `o` and `O` open a row below and above, ready to type in.
        press_keys(&mut app, "oy");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "antes\n[c|d]\n[x|]\n[y|]\ndespués");
        press(&mut app, KeyCode::Tab);
        press_keys(&mut app, "Oz");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "antes\n[c|d]\n[x|]\n[z|]\n[y|]\ndespués");
        // As with `o` on a paragraph, what is typed and the row are two
        // steps for undo.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "antes\n[c|d]\n[x|]\n[|]\n[y|]\ndespués");
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "antes\n[c|d]\n[x|]\n[y|]\ndespués");
        // Outside the table they open paragraphs, as always.
        press_keys(&mut app, "ggOw");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "w\nantes\n[c|d]\n[x|]\n[y|]\ndespués");
    }

    #[test]
    fn editing_inside_a_table_never_breaks_its_rows() {
        let mut app = app_with_table(&["uno", "dos", "tres", "cuatro"]);
        let before = app.document.clone();
        // Backspace at the start of a cell and Delete at its end: nothing.
        press_keys(&mut app, "i");
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Delete);
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "$x");
        assert_eq!(shape(&app), "antes\n[uno|dos]\n[tres|cuatro]\ndespués");
        assert_eq!(app.document, before);

        // A selection from one cell into the next row: `d` empties what
        // it covers and the cells stay.
        press_keys(&mut app, "0lvjd");
        assert_eq!(shape(&app), "antes\n[u|]\n[es|cuatro]\ndespués");
        press_keys(&mut app, "u");
        // `dw` on the last word of a cell does not reach into the next.
        app.move_to(TextPosition::new(1, 0));
        press_keys(&mut app, "dw");
        assert_eq!(shape(&app), "antes\n[|dos]\n[tres|cuatro]\ndespués");
        press_keys(&mut app, "u");

        // The marks that start a list are just text in a cell, and the
        // list buttons have nothing to act on there.
        app.move_to(TextPosition::new(1, 0));
        press_keys(&mut app, "cc");
        type_text(&mut app, "- uno");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "antes\n[- uno|]\n[tres|cuatro]\ndespués");
        assert!(!app.is_ready(Command::Bullets) && !app.is_on(Command::Bullets));
        assert!(!app.is_ready(Command::InsertTable));
        command(&mut app, "bullets");
        assert_eq!(info(&app), "The cells of a table cannot be a list");
        assert!(app.document.is_well_formed());
        // With text outside the table selected too, that text is listed.
        press_keys(&mut app, "ggVj");
        assert!(app.is_ready(Command::Bullets));
        type_text(&mut app, ":bullets\n");
        assert_eq!(app.document.paragraphs()[0].list(), Some(List::Bullets));
        assert!(app.document.is_well_formed());

        // Text with line breaks pasted into a cell stays in the cell.
        let mut app = app_with_table(&["a", "b"]);
        app.on_paste("x\ny\nz", WIDE);
        assert_eq!(shape(&app), "antes\n[x y za|b]\ndespués");
        // Alignment works on cells as on any paragraph.
        press_ctrl(&mut app, KeyCode::Char('r'));
        assert_eq!(app.document.paragraphs()[1].alignment(), Alignment::Right);
        assert!(app.document.is_well_formed());
    }

    #[test]
    fn the_arrows_and_the_mouse_find_their_way_around_a_table() {
        let mut app = app_with_table(&["a", "bb", "c", "dd"]);
        // Down the first column and out, and back up.
        press_keys(&mut app, "ggj");
        assert_eq!(cursor(&app), (1, 0));
        press_keys(&mut app, "j");
        assert_eq!(cursor(&app), (3, 0));
        press_keys(&mut app, "j");
        assert_eq!(cursor(&app), (5, 0));
        press_keys(&mut app, "kk");
        assert_eq!(cursor(&app), (1, 0));
        // Along the row: the end of a cell is followed by the next cell.
        press_keys(&mut app, "ll");
        assert_eq!(cursor(&app), (2, 0));
        press_keys(&mut app, "j");
        assert_eq!(cursor(&app), (4, 0));

        // A click on the text of a cell, on its blank room, and on a rule.
        let widths = even_widths(2, 65).unwrap();
        let second = 2 + i64::from(widths[0]) + 3;
        let none = KeyModifiers::NONE;
        let down = MouseEventKind::Down(MouseButton::Left);
        // Sheet cells: the text area starts at column 10, row 6; "antes"
        // is on row 6, the rule on 7, the first row of the table on 8.
        mouse(&mut app, down, 10 + second + 1, 8, none);
        assert_eq!(cursor(&app), (2, 1));
        mouse(&mut app, down, 10 + second + 9, 10, none);
        assert_eq!(cursor(&app), (4, 2));
        mouse(&mut app, down, 10 + 5, 9, none);
        assert_eq!(cursor(&app), (3, 1));
        mouse(&mut app, down, 10 + 3, 7, none);
        assert_eq!(cursor(&app), (1, 1));
    }

    #[test]
    fn columns_are_added_and_taken_away_and_share_the_page_again() {
        let mut app = app_with_table(&["a", "b", "c", "d"]);
        // After the column of the cursor, which goes to the new cell.
        command(&mut app, "col");
        assert_eq!(shape(&app), "antes\n[a||b]\n[c||d]\ndespués");
        assert_eq!(cursor(&app), (2, 0));
        assert_eq!(info(&app), "Column added: 3 columns now");
        assert_eq!(app.document.table_of(1).unwrap().widths, [19, 18, 18]);
        press_keys(&mut app, "ix");
        press(&mut app, KeyCode::Esc);
        // Before it.
        command(&mut app, "col before");
        assert_eq!(shape(&app), "antes\n[a||x|b]\n[c|||d]\ndespués");
        assert_eq!(cursor(&app), (2, 0));
        assert_eq!(info(&app), "Column added: 4 columns now");
        // One step for undo each.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "antes\n[a|x|b]\n[c||d]\ndespués");
        // Taking a column away takes its text; the cursor stays in place.
        app.move_to(TextPosition::new(5, 0));
        command(&mut app, "col del");
        assert_eq!(shape(&app), "antes\n[a|b]\n[c|d]\ndespués");
        assert_eq!(cursor(&app), (4, 0));
        assert_eq!(info(&app), "Column removed: 2 columns left");
        assert_eq!(app.document.table_of(1).unwrap().widths, [29, 29]);
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "antes\n[a|x|b]\n[c||d]\ndespués");
        press_keys(&mut app, "U");
        // The long names work too.
        command(&mut app, "column delete");
        assert_eq!(shape(&app), "antes\n[a]\n[c]\ndespués");
        // The only column takes the table with it.
        command(&mut app, "col del");
        assert_eq!(shape(&app), "antes\ndespués");
        assert_eq!(info(&app), "Table removed with its only column");
        assert_eq!(cursor(&app), (1, 0));

        // What cannot be done says why.
        command(&mut app, "col");
        assert_eq!(error(&app), Some("The cursor is not in a table"));
        let mut app = app_with_table(&["a", "b"]);
        command(&mut app, "col nada");
        assert_eq!(error(&app), Some("Usage: :col, :col before or :col del"));
        let mut app = app_showing("");
        command(&mut app, "table 16x1");
        command(&mut app, "col");
        assert_eq!(
            error(&app),
            Some("No room for another column: the page holds 16 at most")
        );
        assert_eq!(app.document.table_of(0).unwrap().columns(), 16);
    }

    #[test]
    fn the_insert_tab_shapes_the_table_of_the_cursor() {
        let mut app = app_with_table(&["a", "b", "c", "d"]);
        let shaping = [
            Command::AddRow,
            Command::AddColumn,
            Command::DeleteRow,
            Command::DeleteColumn,
        ];
        assert!(shaping.iter().all(|&command| app.is_ready(command)));
        // Space, n for the Insert tab, and the letter of the button.
        press_keys(&mut app, " nc");
        assert_eq!(shape(&app), "antes\n[a||b]\n[c||d]\ndespués");
        assert_eq!((app.tab, app.menu), (Tab::Home, false));
        press_keys(&mut app, " nr");
        assert_eq!(shape(&app), "antes\n[a||b]\n[||]\n[c||d]\ndespués");
        assert_eq!((cursor(&app), app.mode), ((4, 0), Mode::Normal));
        // Taking a row away this way leaves the clipboard as it was.
        press_keys(&mut app, "jyy");
        let copied = app.clipboard.clone();
        press_keys(&mut app, "k nd");
        assert_eq!(shape(&app), "antes\n[a||b]\n[c||d]\ndespués");
        assert_eq!(app.clipboard, copied);
        press_keys(&mut app, " nx");
        assert_eq!(shape(&app), "antes\n[|b]\n[|d]\ndespués");
        // `:row` does the same from the command line.
        app.move_to(TextPosition::new(1, 0));
        command(&mut app, "row above");
        assert_eq!(shape(&app), "antes\n[|]\n[|b]\n[|d]\ndespués");
        assert_eq!(cursor(&app), (1, 0));
        command(&mut app, "row");
        assert_eq!(shape(&app), "antes\n[|]\n[|]\n[|b]\n[|d]\ndespués");
        assert_eq!(cursor(&app), (3, 0));
        command(&mut app, "row del");
        press_keys(&mut app, "k");
        command(&mut app, "row del");
        assert_eq!(shape(&app), "antes\n[|b]\n[|d]\ndespués");
        command(&mut app, "row nada");
        assert_eq!(error(&app), Some("Usage: :row, :row above or :row del"));

        // Outside a table the buttons have nothing to act on, and say so.
        press_keys(&mut app, "gg");
        assert!(shaping.iter().all(|&command| !app.is_ready(command)));
        assert!(app.is_ready(Command::InsertTable));
        press_keys(&mut app, " nc");
        assert_eq!(error(&app), Some("The cursor is not in a table"));
        command(&mut app, "row");
        assert_eq!(error(&app), Some("The cursor is not in a table"));
        assert_eq!(shape(&app), "antes\n[|b]\n[|d]\ndespués");
    }

    #[test]
    fn a_table_is_saved_opened_and_exported_like_the_rest_of_the_document() {
        let folder = TestFolder::new("table-files");
        let mut app = app_with_table(&["uno", "dos", "tres", ""]);
        press_ctrl(&mut app, KeyCode::Char('b'));
        for name in ["tabla.odt", "tabla.fodt"] {
            command(&mut app, &format!("w {}", folder.file(name)));
            assert!(error(&app).is_none(), "{name}");
            let mut opened = App::new();
            command(&mut opened, &format!("e {}", folder.file(name)));
            assert_eq!(opened.document, app.document, "{name}");
            assert!(opened.lost.is_empty(), "{name}");
            assert_eq!(shape(&opened), "antes\n[uno|dos]\n[tres|]\ndespués");
        }
        command(&mut app, "pdf");
        assert_eq!(
            info(&app),
            format!("Exported {} (1 page)", folder.file("tabla.pdf"))
        );
    }

    // ----- Spelling -----

    /// Two tiny dictionaries in place of the system's. `/S` lets a word
    /// take a plural. Asking for French fails, as a missing one would.
    pub(crate) fn tiny_speller(languages: &[&str]) -> Result<Speller, String> {
        const AFF: &str = "SET UTF-8\nTRY aeiouslnrdtcmp\nSFX S Y 1\nSFX S 0 s [aeiou]\n";
        let wants = |language: &str| languages.is_empty() || languages.contains(&language);
        let mut speller = Speller::new();
        if wants("es") {
            speller.add_dictionary("es_XX", AFF, "6\nhola\ncasa/S\nmundo/S\nuno\ndos\ntres\n")?;
        }
        if wants("en") {
            speller.add_dictionary("en_XX", AFF, "3\nhello\nworld\nhouse/S\n")?;
        }
        if speller.languages().is_empty() {
            return Err("No dictionary for \"fr\". Install one, such as hunspell-fr".to_string());
        }
        Ok(speller)
    }

    /// An app that checks spelling with the tiny dictionaries.
    fn app_spelling(text: &str) -> App {
        let mut app = app_showing(text);
        app.load_speller = tiny_speller;
        app.start_spelling();
        app
    }

    /// The wrong words of a paragraph, as text.
    fn wrong(app: &App, paragraph: usize) -> Vec<String> {
        let characters = app.document.paragraphs()[paragraph].chars();
        app.misspelled(paragraph)
            .into_iter()
            .map(|word| characters[word].iter().collect())
            .collect()
    }

    #[test]
    fn spelling_is_on_from_the_start_only_if_there_are_dictionaries() {
        // Nothing to check with: the program starts as always, and says
        // what would be needed.
        let mut app = app_showing("holaa");
        app.start_spelling();
        assert!(!app.spelling && app.speller.is_none());
        assert_eq!(
            (info(&app), error(&app)),
            ("No dictionaries to check spelling with", None)
        );
        assert!(wrong(&app, 0).is_empty());
        // Asked for, the same is an error.
        command(&mut app, "spell");
        assert_eq!(error(&app), Some("No dictionaries to check spelling with"));
        assert!(!app.spelling);

        let app = app_spelling("holaa");
        assert!(app.spelling);
        assert_eq!(info(&app), "");
        assert_eq!(wrong(&app, 0), ["holaa"]);
        assert!(!app.modified);
    }

    #[test]
    fn with_one_of_the_two_languages_missing_spelling_waits_to_be_asked() {
        // English alone: a text in Spanish would be all marks.
        fn english_alone(languages: &[&str]) -> Result<Speller, String> {
            let mut speller = tiny_speller(if languages.is_empty() {
                &["en"]
            } else {
                languages
            })?;
            if languages.is_empty() {
                speller.note_missing("es");
            }
            Ok(speller)
        }
        let mut app = app_showing("hola hello");
        app.load_speller = english_alone;
        app.start_spelling();
        assert!(!app.spelling && wrong(&app, 0).is_empty());
        assert_eq!(
            info(&app),
            "Spelling is off: no dictionary for es. Install hunspell-es_mx, or :spell for en_XX alone"
        );
        // Asked for, it checks with what there is and says what is not.
        command(&mut app, "spell");
        assert_eq!(
            info(&app),
            "Spelling on: en_XX. For es, install hunspell-es_mx"
        );
        assert_eq!(wrong(&app, 0), ["hola"]);
        command(&mut app, "spell");
        assert_eq!(info(&app), "Spelling off");
        // A language asked for by name is not one of the missing ones.
        command(&mut app, "spell en");
        assert_eq!(info(&app), "Spelling on: en_XX");
    }

    #[test]
    fn a_word_is_wrong_when_no_language_has_it() {
        let app = app_spelling("Hola mundoo, hello wrold: casas y houses.\nPDF 3D x uno-dso");
        assert_eq!(wrong(&app, 0), ["mundoo", "wrold"]);
        assert_eq!(app.misspelled(0), [5..11, 19..24]);
        // Initials, numbers and single letters are left alone, and the
        // two halves of a hyphenated word are checked one by one.
        assert_eq!(wrong(&app, 1), ["dso"]);
    }

    #[test]
    fn spell_turns_it_off_and_on_and_chooses_the_languages() {
        let mut app = app_spelling("hola hello holaa");
        command(&mut app, "spell");
        assert_eq!(info(&app), "Spelling off");
        assert!(!app.spelling && wrong(&app, 0).is_empty());
        command(&mut app, "spell");
        assert_eq!(info(&app), "Spelling on: es_XX, en_XX");
        assert_eq!(wrong(&app, 0), ["holaa"]);

        // One language only: the words of the other are wrong now.
        command(&mut app, "spell es");
        assert_eq!(info(&app), "Spelling on: es_XX");
        assert_eq!(wrong(&app, 0), ["hello", "holaa"]);
        // A language with no dictionary changes nothing.
        command(&mut app, "spell fr");
        assert!(error(&app).is_some_and(|text| text.starts_with("No dictionary for \"fr\"")));
        assert_eq!(wrong(&app, 0), ["hello", "holaa"]);
        command(&mut app, "spell es en");
        assert_eq!(wrong(&app, 0), ["holaa"]);

        command(&mut app, "nospell");
        assert!(!app.spelling);
        command(&mut app, "spell off");
        assert_eq!(info(&app), "Spelling off");
        // Opening another document leaves spelling as it was.
        command(&mut app, "spell");
        let folder = TestFolder::new("spell-open");
        command(&mut app, &format!("e {}", folder.file("otro")));
        assert!(app.spelling && app.speller.is_some());
    }

    #[test]
    fn a_word_is_not_wrong_until_it_is_finished() {
        let mut app = app_spelling("");
        press_keys(&mut app, "i");
        type_text(&mut app, "hol");
        assert!(wrong(&app, 0).is_empty());
        type_text(&mut app, "x");
        assert!(wrong(&app, 0).is_empty());
        // A space ends the word, and so does leaving Insert mode.
        type_text(&mut app, " ");
        assert_eq!(wrong(&app, 0), ["holx"]);
        type_text(&mut app, "mundoo");
        assert_eq!(wrong(&app, 0), ["holx"]);
        press(&mut app, KeyCode::Esc);
        assert_eq!(wrong(&app, 0), ["holx", "mundoo"]);
        // Going back into a word to mend it hides its mark meanwhile.
        press_keys(&mut app, "0i");
        assert_eq!(wrong(&app, 0), ["mundoo"]);
    }

    #[test]
    fn the_cursor_jumps_from_one_wrong_word_to_the_next() {
        let mut app = app_spelling("hola xx1 mundoo\ncasa wrold\nuno");
        press_keys(&mut app, "]s");
        assert_eq!(cursor(&app), (0, 9));
        press_keys(&mut app, "]s");
        assert_eq!(cursor(&app), (1, 5));
        // After the last one it goes on from the top, and back.
        press_keys(&mut app, "]s");
        assert_eq!(cursor(&app), (0, 9));
        press_keys(&mut app, "[s");
        assert_eq!(cursor(&app), (1, 5));
        press_keys(&mut app, "[s");
        assert_eq!(cursor(&app), (0, 9));
        // From the middle of a wrong word, `[s` goes to its start.
        press_keys(&mut app, "ll[s");
        assert_eq!(cursor(&app), (0, 9));
        assert_eq!(info(&app), "");

        // With a single wrong word, both keys land on it from anywhere.
        let mut app = app_spelling("hola mundoo uno");
        press_keys(&mut app, "]s]s");
        assert_eq!(cursor(&app), (0, 5));
        press_keys(&mut app, "$[s[s");
        assert_eq!(cursor(&app), (0, 5));
        // Nothing wrong, or spelling off: it says so and stays put.
        let mut app = app_spelling("hola mundo");
        press_keys(&mut app, "]s");
        assert_eq!((info(&app), cursor(&app)), ("No misspelled words", (0, 0)));
        command(&mut app, "spell off");
        press_keys(&mut app, "[s");
        assert_eq!(info(&app), "Spelling is off. :spell turns it on");
    }

    #[test]
    fn a_correction_is_chosen_by_its_number() {
        let mut app = app_spelling("hla mundo");
        press_ctrl(&mut app, KeyCode::Char('b'));
        press_keys(&mut app, "lz=");
        let offered = app.corrections.clone().expect("corrections on offer");
        assert_eq!(offered.options.first().map(String::as_str), Some("hola"));
        assert!(offered.options.len() <= 9);
        assert_eq!(app.document.text(), "hla mundo");
        press_keys(&mut app, "1");
        // The new word looks like the old one, and the cursor is on it.
        assert_eq!(marked(&app), "{B:hola} mundo");
        assert_eq!((cursor(&app), app.mode), ((0, 0), Mode::Normal));
        assert!(app.corrections.is_none() && wrong(&app, 0).is_empty());
        // One step for undo.
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "{B:hla} mundo");

        // Any other key, or a number past the list, leaves the word alone
        // and is not taken as a command.
        for other in ["x", "0", "9", " ", "d"] {
            press_keys(&mut app, "0z=");
            assert!(app.corrections.is_some(), "{other}");
            press_keys(&mut app, other);
            assert!(app.corrections.is_none(), "{other}");
            assert_eq!(app.document.text(), "hla mundo", "{other}");
            assert_eq!((app.menu, app.operator), (false, None), "{other}");
        }
        press_keys(&mut app, "z=");
        press(&mut app, KeyCode::Esc);
        assert!(app.corrections.is_none());

        // On a word that is right there is nothing to offer.
        press_keys(&mut app, "wz=");
        assert_eq!(info(&app), "No misspelled word under the cursor");
        assert!(app.corrections.is_none());
        // A word nothing resembles still gets the list, with the one row
        // that is always there: the one that takes the word as right.
        let mut app = app_spelling("qqqqqqqqqq");
        press_keys(&mut app, "z=");
        assert!(app.corrections.as_ref().unwrap().options.is_empty());
        assert_eq!(app.corrections_box(WIDE).unwrap().height, 1);
        press_keys(&mut app, "1");
        assert_eq!(app.document.text(), "qqqqqqqqqq");
        press_keys(&mut app, "z=a");
        assert_eq!(info(&app), "Added \"qqqqqqqqqq\" to your words");
        assert!(app.corrections.is_none() && wrong(&app, 0).is_empty());
    }

    #[test]
    fn f7_walks_through_the_wrong_words() {
        let f7 = KeyCode::F(7);
        let offered = |app: &App| app.corrections.as_ref().map(|list| list.word.clone());
        let mut app = app_spelling("hla mundo mundoo\ncasa wrold");
        // The word under the cursor first, then the next one each time,
        // and round again after the last.
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), cursor(&app)),
            (Some("hla"), (0, 0))
        );
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), cursor(&app)),
            (Some("mundoo"), (0, 10))
        );
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), cursor(&app)),
            (Some("wrold"), (1, 5))
        );
        press(&mut app, f7);
        assert_eq!(offered(&app).as_deref(), Some("hla"));
        assert_eq!(app.document.text(), "hla mundo mundoo\ncasa wrold");

        // A number corrects, `a` takes the word as right, and F7 goes on.
        press_keys(&mut app, "1");
        assert_eq!(app.document.text(), "hola mundo mundoo\ncasa wrold");
        press(&mut app, f7);
        assert_eq!(offered(&app).as_deref(), Some("mundoo"));
        press_keys(&mut app, "a");
        assert_eq!(info(&app), "Added \"mundoo\" to your words");
        assert_eq!(wrong(&app, 0), [] as [&str; 0]);
        press(&mut app, f7);
        assert_eq!(offered(&app).as_deref(), Some("wrold"));
        // Esc stops. F7 after it starts again with the same word.
        press(&mut app, KeyCode::Esc);
        assert_eq!(offered(&app), None);
        press(&mut app, f7);
        assert_eq!(offered(&app).as_deref(), Some("wrold"));
        // The only wrong word left: going on comes back to it.
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), cursor(&app)),
            (Some("wrold"), (1, 5))
        );
        press_keys(&mut app, "1");
        assert_eq!(app.document.text(), "hola mundo mundoo\ncasa world");
        // Nothing left to correct.
        press(&mut app, f7);
        assert_eq!((offered(&app), info(&app)), (None, "No misspelled words"));

        // While typing, F7 ends the word and offers its corrections.
        let mut app = app_spelling("");
        press_keys(&mut app, "i");
        type_text(&mut app, "hola hla");
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), app.mode),
            (Some("hla"), Mode::Normal)
        );
        press_keys(&mut app, "1");
        assert_eq!(app.document.text(), "hola hola");
        // From a selection too, and the selection is let go.
        let mut app = app_spelling("uno hla");
        press_keys(&mut app, "vl");
        press(&mut app, f7);
        assert_eq!(
            (offered(&app).as_deref(), app.mode),
            (Some("hla"), Mode::Normal)
        );
        assert!(app.anchor.is_none());
        // With spelling off it says how to turn it on.
        press(&mut app, KeyCode::Esc);
        command(&mut app, "spell off");
        press(&mut app, f7);
        assert_eq!(
            (offered(&app), info(&app)),
            (None, "Spelling is off. :spell turns it on")
        );
    }

    #[test]
    fn zg_takes_a_word_as_right_from_then_on() {
        let mut app = app_spelling("kitty y Kitty\nkitty");
        assert_eq!(wrong(&app, 0), ["kitty", "Kitty"]);
        press_keys(&mut app, "zg");
        assert_eq!(info(&app), "Added \"kitty\" to your words");
        assert!(wrong(&app, 0).is_empty() && wrong(&app, 1).is_empty());
        assert!(!app.modified);
        press_keys(&mut app, "zg");
        assert_eq!(info(&app), "No misspelled word under the cursor");
    }

    #[test]
    fn the_word_just_typed_can_be_corrected_without_moving() {
        let mut app = app_spelling("");
        press_keys(&mut app, "i");
        type_text(&mut app, "hola hla");
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "z=1");
        assert_eq!(app.document.text(), "hola hola");
        // The same after the word and its space is a different matter.
        let mut app = app_spelling("hla mundo");
        press_keys(&mut app, "lllz=");
        assert_eq!(cursor(&app), (0, 3));
        assert!(app.corrections.is_some());
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "lz=");
        assert!(app.corrections.is_none());
    }

    /// Presses the keys of `keys` on a screen whose canvas is `canvas`.
    fn press_keys_on(app: &mut App, canvas: Rect, keys: &str) {
        for character in keys.chars() {
            app.on_key(
                KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
                canvas,
            );
        }
    }

    #[test]
    fn the_list_of_corrections_hangs_from_the_word() {
        let mut app = app_spelling("hola hla mundo");
        press_keys(&mut app, "wz=");
        let offered = app.corrections.clone().expect("corrections on offer");
        assert_eq!(offered.word, "hla");
        let count = offered.options.len() as u16;
        let widest = offered
            .options
            .iter()
            .map(|option| option.chars().count())
            .max()
            .unwrap() as u16;
        // Under the word, with the corrections lined up with it: three
        // cells before them for the number, one after the widest. One
        // more row takes the word as right, and it is the widest here.
        assert!(widest < ADD_WORD.len() as u16);
        let (x, y) = app.viewport(WIDE).to_screen(0, 10 + 5, 6).unwrap();
        assert_eq!(
            app.corrections_box(WIDE),
            Some(Rect::new(
                x - 3,
                y + 1,
                ADD_WORD.len() as u16 + 4,
                count + 1
            ))
        );
        // No list, no box.
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.corrections_box(WIDE), None);

        // On the last row of the screen there is no room under the word:
        // the list goes over it.
        let mut app = app_spelling(&("uno\n".repeat(30) + "hla"));
        press_keys_on(&mut app, SMALL, "Gz=");
        let count = app.corrections.as_ref().unwrap().options.len() as u16;
        let (_, y) = app.viewport(SMALL).to_screen(0, 10, 6 + 30).unwrap();
        assert_eq!(y, SMALL.bottom() - 1);
        let menu = app.corrections_box(SMALL).unwrap();
        assert_eq!((menu.y, menu.height), (y - count - 1, count + 1));

        // A word at the left or right edge of the screen: the list stays
        // inside the canvas.
        let mut app = app_spelling("hla");
        press_keys_on(&mut app, SMALL, "z=");
        app.scroll_col = 12;
        let (x, _) = app.viewport(SMALL).to_screen(0, 10, 6).unwrap();
        assert_eq!(x, SMALL.left());
        assert_eq!(app.corrections_box(SMALL).unwrap().x, SMALL.left());
        let mut app = app_spelling(&("uno ".repeat(15) + "hla"));
        press_keys_on(&mut app, SMALL, "$z=");
        let menu = app.corrections_box(SMALL).unwrap();
        assert_eq!(menu.right(), SMALL.right());

        // On a screen with few rows, only the corrections that fit are
        // offered: a number must not choose what cannot be seen.
        let low = Rect::new(0, 2, 60, 3);
        let mut app = app_spelling("uno\nuno\nhla\nuno\nuno");
        press_keys_on(&mut app, low, "jjz=");
        let offered = app.corrections.clone().expect("corrections on offer");
        assert_eq!(offered.options, ["hola"]);
        let menu = app.corrections_box(low).unwrap();
        assert!(menu.top() >= low.top() && menu.bottom() <= low.bottom());
        // With room, the same word gets more.
        let mut app = app_spelling("uno\nuno\nhla\nuno\nuno");
        press_keys(&mut app, "jjz=");
        assert!(app.corrections.unwrap().options.len() > 1);
    }

    #[test]
    fn the_mouse_chooses_a_correction_and_the_right_button_asks_for_them() {
        let right = MouseEventKind::Down(MouseButton::Right);
        let none = KeyModifiers::NONE;
        let mut app = app_spelling("hola hla mundo\nmundoo casa");
        // The right button on a wrong word opens its list, from any mode.
        press_keys(&mut app, "i");
        mouse(&mut app, right, 10 + 6, 6, none);
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (0, 6)));
        let offered = app.corrections.clone().expect("corrections on offer");
        assert_eq!(offered.word, "hla");
        assert!(offered.options.len() > 1);
        // On another wrong word it moves there.
        mouse(&mut app, right, 10 + 2, 7, none);
        assert_eq!(app.corrections.as_ref().unwrap().word, "mundoo");
        // On a word that is right, or off the text, it only closes it.
        mouse(&mut app, right, 10 + 8, 7, none);
        assert!(app.corrections.is_none());
        assert_eq!(cursor(&app), (1, 2));
        mouse(&mut app, right, 10, 6, none);
        assert!(app.corrections.is_none() && info(&app).is_empty());

        // A click on the last row takes the word as right.
        mouse(&mut app, right, 10 + 2, 7, none);
        let menu = app.corrections_box(WIDE).unwrap();
        click(&mut app, WIDE, menu.x + 4, menu.bottom() - 1);
        assert_eq!(info(&app), "Added \"mundoo\" to your words");
        assert!(app.corrections.is_none() && wrong(&app, 1).is_empty());
        assert_eq!(app.document.text(), "hola hla mundo\nmundoo casa");

        // A click on a correction puts it in, as one step for undo.
        mouse(&mut app, right, 10 + 6, 6, none);
        let menu = app.corrections_box(WIDE).unwrap();
        click(&mut app, WIDE, menu.x + 1, menu.y + 1);
        assert_eq!(
            app.document.text(),
            format!("hola {} mundo\nmundoo casa", offered.options[1])
        );
        assert!(app.corrections.is_none() && app.anchor.is_none());
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "hola hla mundo\nmundoo casa");

        // A click anywhere else closes the list and is an ordinary click.
        press_keys(&mut app, "ggwz=");
        assert!(app.corrections.is_some());
        mouse(
            &mut app,
            MouseEventKind::Down(MouseButton::Left),
            10 + 12,
            6,
            none,
        );
        assert!(app.corrections.is_none());
        assert_eq!(cursor(&app), (0, 12));
        assert_eq!(app.document.text(), "hola hla mundo\nmundoo casa");
        // And so does the wheel: the list would be left behind.
        press_keys(&mut app, "ggwz=");
        wheel(&mut app, WIDE, MouseEventKind::ScrollDown);
        assert!(app.corrections.is_none());

        // With spelling off there are no wrong words to ask about.
        command(&mut app, "spell off");
        mouse(&mut app, right, 10 + 6, 6, none);
        assert!(app.corrections.is_none());
    }

    // ----- Operators: d, c and y with a movement -----

    /// What is on the clipboard, as plain text.
    fn clipboard(app: &App) -> String {
        app.clipboard.text()
    }

    #[test]
    fn d_with_a_movement_cuts_what_the_movement_covers() {
        let mut app = app_showing("uno dos tres\ncuatro");
        // dw: to the start of the next word, the space with it.
        press_keys(&mut app, "dw");
        assert_eq!(app.document.text(), "dos tres\ncuatro");
        assert_eq!((clipboard(&app).as_str(), cursor(&app)), ("uno ", (0, 0)));
        assert_eq!(info(&app), "Cut 4 characters");
        // de: to the end of the word, the last letter included.
        press_keys(&mut app, "de");
        assert_eq!(
            (app.document.text().as_str(), clipboard(&app).as_str()),
            (" tres\ncuatro", "dos")
        );
        // On the last word of a paragraph, dw stops at its end: the
        // paragraphs are not joined.
        press_keys(&mut app, "wdw");
        assert_eq!(app.document.text(), " \ncuatro");
        assert_eq!(clipboard(&app), "tres");
        // One `u` for each.
        press_keys(&mut app, "uuu");
        assert_eq!(app.document.text(), "uno dos tres\ncuatro");
        assert!(!app.modified);
    }

    #[test]
    fn d_reaches_back_and_to_the_ends_of_the_line() {
        let mut app = app_showing("uno dos tres");
        // db: back to the start of the word before.
        press_keys(&mut app, "wwdb");
        assert_eq!(
            (app.document.text().as_str(), cursor(&app)),
            ("uno tres", (0, 4))
        );
        // d0 and d$: to the start and to the end of the line.
        press_keys(&mut app, "ld0");
        assert_eq!(
            (app.document.text().as_str(), cursor(&app)),
            ("res", (0, 0))
        );
        press_keys(&mut app, "ld$");
        assert_eq!((app.document.text().as_str(), cursor(&app)), ("r", (0, 1)));
        // dl is the character under the cursor, dh the one before.
        let mut app = app_showing("abcd");
        press_keys(&mut app, "ldl");
        assert_eq!(app.document.text(), "acd");
        press_keys(&mut app, "dh");
        assert_eq!(app.document.text(), "cd");
        // At the edges of the line there is nothing to take, and nothing
        // from the paragraph next to it is touched.
        let mut app = app_showing("ab\ncd");
        press_keys(&mut app, "jdh");
        press(&mut app, KeyCode::End);
        press_keys(&mut app, "dl");
        assert_eq!(app.document.text(), "ab\ncd");
        assert!(!app.modified);
        // D is d$.
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "wD");
        assert_eq!(
            (app.document.text().as_str(), clipboard(&app).as_str()),
            ("uno \ntres", "dos")
        );
    }

    #[test]
    fn on_a_wrapped_paragraph_the_line_is_the_row_on_screen() {
        // Two rows: 65 cells hold "aaaa " thirteen times.
        let mut app = app_showing(&"aaaa ".repeat(14));
        press_keys(&mut app, "jd$");
        assert_eq!(app.document.text(), "aaaa ".repeat(13));
        press_keys(&mut app, "ggwd0");
        assert_eq!(app.document.text(), "aaaa ".repeat(12));
    }

    #[test]
    fn c_cuts_and_goes_on_to_type() {
        let mut app = app_showing("uno dos tres");
        // cw changes the word and leaves the space after it alone.
        press_keys(&mut app, "wcw");
        assert_eq!(
            (app.mode, app.document.text().as_str()),
            (Mode::Insert, "uno  tres")
        );
        type_text(&mut app, "DOS");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.document.text(), "uno DOS tres");
        // On a space, cw takes the spaces up to the next word.
        press_keys(&mut app, "0lllcw");
        type_text(&mut app, "-");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.document.text(), "uno-DOS tres");
        // C changes to the end of the line; c$ is the same.
        press_keys(&mut app, "0wC");
        type_text(&mut app, "fin");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.document.text(), "uno-DOS fin");
        // With nothing to change, c still means "type here".
        press(&mut app, KeyCode::End);
        press_keys(&mut app, "c$");
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, "!");
        assert_eq!(app.document.text(), "uno-DOS fin!");
    }

    #[test]
    fn what_is_typed_after_c_looks_like_what_was_there() {
        let mut app = app_showing("uno dos");
        press_ctrl(&mut app, KeyCode::Char('b'));
        press_keys(&mut app, "cw");
        type_text(&mut app, "UNO");
        press(&mut app, KeyCode::Esc);
        assert_eq!(marked(&app), "{B:UNO} dos");
        // And what d cut comes back with its format.
        press_keys(&mut app, "0dw$p");
        assert_eq!(marked(&app), "dos{B:UNO} ");
    }

    #[test]
    fn y_with_a_movement_copies_and_changes_nothing() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wyw");
        assert_eq!((clipboard(&app).as_str(), cursor(&app)), ("dos ", (0, 4)));
        assert_eq!(info(&app), "Copied 4 characters");
        assert_eq!(app.take_copied().as_deref(), Some("dos "));
        // Copying backwards leaves the cursor where the copy starts.
        press_keys(&mut app, "wyb");
        assert_eq!((clipboard(&app).as_str(), cursor(&app)), ("dos ", (0, 4)));
        press_keys(&mut app, "y$");
        assert_eq!(clipboard(&app), "dos tres");
        assert_eq!(app.document.text(), "uno dos tres");
        assert!(!app.modified && !app.clipboard_lines);
        press_keys(&mut app, "P");
        assert_eq!(app.document.text(), "uno dos tresdos tres");
    }

    #[test]
    fn up_down_and_the_ends_of_the_document_take_whole_paragraphs() {
        let text = "uno\ndos\ntres\ncuatro\ncinco";
        // dj: this paragraph and the next one.
        let mut app = app_showing(text);
        press_keys(&mut app, "jdj");
        assert_eq!(app.document.text(), "uno\ncuatro\ncinco");
        assert_eq!(info(&app), "Cut 2 paragraphs");
        assert!(app.clipboard_lines);
        // dk: this one and the one before.
        press_keys(&mut app, "jdk");
        assert_eq!(app.document.text(), "uno");
        // With no paragraph that way, nothing happens.
        press_keys(&mut app, "djdk");
        assert_eq!(app.document.text(), "uno");

        // dG and dgg: to the end and to the start of the document.
        let mut app = app_showing(text);
        press_keys(&mut app, "jjjdG");
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        press_keys(&mut app, "kdgg");
        assert_eq!(app.document.text(), "tres");

        // y the same, without changing anything; Y is yy.
        let mut app = app_showing(text);
        press_keys(&mut app, "jjyk");
        assert_eq!(
            (clipboard(&app).as_str(), cursor(&app)),
            ("dos\ntres", (1, 0))
        );
        press_keys(&mut app, "GY");
        assert_eq!(clipboard(&app), "cinco");
        assert_eq!(app.document.text(), text);
        // cc and cj leave one empty paragraph to type in.
        press_keys(&mut app, "ggjcj");
        type_text(&mut app, "X");
        assert_eq!(app.document.text(), "uno\nX\ncuatro\ncinco");
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "cc");
        type_text(&mut app, "Y");
        assert_eq!(app.document.text(), "uno\nY\ncuatro\ncinco");
    }

    #[test]
    fn an_operator_waits_for_its_movement_and_anything_else_cancels_it() {
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "d");
        assert_eq!(app.operator, Some(Operator::Cut));
        assert_eq!(app.document.text(), "uno dos\ntres");
        // A movement of two keys is waited for too.
        press_keys(&mut app, "g");
        assert_eq!(app.operator, Some(Operator::Cut));
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.operator, app.mode), (None, Mode::Normal));

        // Esc, another operator, a command that is not a movement, a key
        // that means nothing: the operator is dropped and nothing is done.
        for second in ["y", "x", "p", "u", "q", " ", "i", "v", ":"] {
            let mut app = app_showing("uno dos\ntres");
            press_keys(&mut app, "wd");
            press_keys(&mut app, second);
            assert_eq!(app.operator, None, "d{second}");
            assert_eq!(app.document.text(), "uno dos\ntres", "d{second}");
            assert_eq!(
                (app.mode, app.menu, cursor(&app)),
                (Mode::Normal, false, (0, 4)),
                "d{second}"
            );
            // The next key is an ordinary command again.
            press_keys(&mut app, "w");
            assert_eq!(cursor(&app), (1, 0), "d{second}");
        }
        // A click or a paste end the wait as well.
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "d");
        click_sheet(&mut app, 10 + 4, 6);
        assert_eq!((app.operator, cursor(&app)), (None, (0, 4)));
        press_keys(&mut app, "d");
        app.on_paste("x", WIDE);
        assert_eq!(app.operator, None);
        assert_eq!(app.document.text(), "uno xdos\ntres");
    }

    #[test]
    fn d_c_and_y_are_operators_only_in_normal_mode() {
        // With a selection they act on it at once.
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "ved");
        assert_eq!((app.document.text().as_str(), app.operator), (" dos", None));
        // While typing they are letters.
        let mut app = app_with("");
        type_text(&mut app, "dcy");
        assert_eq!((app.document.text().as_str(), app.operator), ("dcy", None));
    }

    // ----- The system clipboard -----

    thread_local! {
        /// What the pretend system clipboard of a test holds. Each test
        /// runs on its own thread, so each has its own.
        static OUTSIDE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    }

    /// Another program copies `text`. `None`: the clipboard cannot be read.
    fn copy_outside(text: Option<&str>) {
        OUTSIDE.with(|held| *held.borrow_mut() = text.map(str::to_string));
    }

    /// An app that reads the pretend system clipboard.
    fn app_on_a_desktop(text: &str) -> App {
        let mut app = app_showing(text);
        app.read_clipboard = || OUTSIDE.with(|held| held.borrow().clone());
        app
    }

    /// What copying does besides remembering: the text goes out to the
    /// system clipboard, as `main.rs` does with it.
    fn send_out(app: &mut App) {
        let text = app.take_copied();
        copy_outside(text.as_deref());
    }

    #[test]
    fn p_pastes_what_another_program_copied() {
        let mut app = app_on_a_desktop("uno");
        copy_outside(Some("fuera"));
        // `p` after the character under the cursor, `P` before it.
        press_keys(&mut app, "p");
        assert_eq!(app.document.text(), "ufuerano");
        assert_eq!(cursor(&app), (0, 5));
        press_keys(&mut app, "ggP");
        assert_eq!(app.document.text(), "fueraufuerano");
        // One step for undo each.
        press_keys(&mut app, "u");
        assert_eq!(app.document.text(), "ufuerano");
        // Ctrl+V while typing, and the Paste button, read it too.
        press_keys(&mut app, "i");
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "fueraufuerano");
        copy_outside(Some("X"));
        click_button(&mut app, "Paste");
        assert_eq!(app.document.text(), "fueraXufuerano");
    }

    #[test]
    fn text_from_outside_takes_the_format_of_where_it_lands() {
        let mut app = app_on_a_desktop("uno dos");
        press_ctrl(&mut app, KeyCode::Char('b'));
        copy_outside(Some("X\nY"));
        press_keys(&mut app, "p");
        assert_eq!(marked(&app), "{B:uX}|{B:Yno} dos");
        // Over a selection, it replaces it.
        copy_outside(Some("tres"));
        press_keys(&mut app, "wvep");
        assert_eq!(marked(&app), "{B:uX}|{B:Yno} tres");
        // Characters that do not fit in a cell are left out, and said so.
        copy_outside(Some("a😀b"));
        press_keys(&mut app, "P");
        assert_eq!(
            error(&app),
            Some("Left out 1 character that do not fit in one cell")
        );
        assert!(app.document.text().ends_with("tresab"));
    }

    #[test]
    fn what_was_copied_here_is_pasted_with_its_formats() {
        let mut app = app_on_a_desktop("uno dos");
        press_ctrl(&mut app, KeyCode::Char('b'));
        press_keys(&mut app, "vey");
        // The text went out to the system clipboard, and is still there.
        send_out(&mut app);
        OUTSIDE.with(|held| assert_eq!(held.borrow().as_deref(), Some("uno")));
        press_keys(&mut app, "$p");
        assert_eq!(marked(&app), "{B:uno} dos{B:uno}");

        // Until another program copies something: that is newer.
        copy_outside(Some("otro"));
        press_keys(&mut app, "p");
        assert_eq!(marked(&app), "{B:uno} dos{B:unootro}");
        // Copying here again makes ours the newest.
        press_keys(&mut app, "0vey");
        send_out(&mut app);
        press_keys(&mut app, "P");
        assert_eq!(marked(&app), "{B:unouno} dos{B:unootro}");
    }

    #[test]
    fn whole_paragraphs_come_back_whole_through_the_system_clipboard() {
        let mut app = app_on_a_desktop("Titulo\ndos");
        press_ctrl(&mut app, KeyCode::Char('e'));
        press_keys(&mut app, "yy");
        send_out(&mut app);
        // Outside it is a line of text ending in a line break.
        OUTSIDE.with(|held| assert_eq!(held.borrow().as_deref(), Some("Titulo\n")));
        // Here it is still a centered paragraph, put in as a paragraph.
        press_keys(&mut app, "Gp");
        assert_eq!(marked(&app), "(C)Titulo|dos|(C)Titulo");

        // Whole lines copied in another program, vim for one, go in as
        // paragraphs too, with the style of the place.
        copy_outside(Some("de vim\notra\n"));
        press_keys(&mut app, "ggp");
        assert_eq!(marked(&app), "(C)Titulo|(C)de vim|(C)otra|dos|(C)Titulo");
        assert_eq!(cursor(&app), (1, 0));
        press_keys(&mut app, "GP");
        assert_eq!(
            app.document.text(),
            "Titulo\nde vim\notra\ndos\nde vim\notra\nTitulo"
        );
        // While typing they go in at the cursor, break and all.
        let mut app = app_on_a_desktop("uno dos");
        copy_outside(Some("X\n"));
        press_keys(&mut app, "wi");
        press_ctrl(&mut app, KeyCode::Char('v'));
        assert_eq!(app.document.text(), "uno X\ndos");
    }

    #[test]
    fn without_a_way_to_read_the_system_clipboard_only_our_own_is_pasted() {
        // No tool installed, or no desktop: nothing can be read.
        let mut app = app_on_a_desktop("uno");
        copy_outside(None);
        press_keys(&mut app, "p");
        assert!(info(&app).starts_with("Nothing to paste."));
        press_keys(&mut app, "veyp");
        assert_eq!(app.document.text(), "uunono");
        // An empty clipboard, or one that holds a picture, the same.
        copy_outside(Some(""));
        press_keys(&mut app, "P");
        assert_eq!(app.document.text(), "uununoono");
        // An app that was never plugged in reads nothing.
        let mut app = app_showing("uno");
        copy_outside(Some("fuera"));
        press_keys(&mut app, "p");
        assert_eq!(app.document.text(), "uno");
    }

    #[test]
    fn opening_another_document_keeps_the_clipboards_plugged_in() {
        let folder = TestFolder::new("clipboard-open");
        let mut app = app_on_a_desktop("uno");
        press_keys(&mut app, "yy");
        send_out(&mut app);
        command(&mut app, &format!("e {}", folder.file("otro")));
        // Our own copy survives, with its kind.
        press_keys(&mut app, "p");
        assert_eq!(app.document.text(), "\nuno");
        // And the system clipboard is still read.
        copy_outside(Some("fuera"));
        press_keys(&mut app, "P");
        assert_eq!(app.document.text(), "\nfuerauno");
    }

    // ----- Exporting to PDF -----

    #[test]
    fn pdf_exports_next_to_the_document_under_its_name() {
        let folder = TestFolder::new("pdf");
        let mut app = app_with("Hola mundo");
        // Without a name there is nowhere to put it yet.
        command(&mut app, "pdf");
        assert_eq!(error(&app), Some("No file name yet. Type :pdf name"));

        command(&mut app, &format!("w {}", folder.file("carta")));
        command(&mut app, "pdf");
        assert_eq!(error(&app), None);
        assert_eq!(
            info(&app),
            format!("Exported {} (1 page)", folder.file("carta.pdf"))
        );
        let pdf = fs::read(folder.file("carta.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf).into_owned();
        assert!(text.contains("(Hola mundo) Tj"));
        // The document is untouched: still saved, still an `.odt`.
        assert!(!app.modified);
        assert_eq!(
            app.file.as_deref(),
            Some(Path::new(&folder.file("carta.odt")))
        );

        // What is exported is what is on screen, saved or not; and the
        // PDF this document made is replaced without asking.
        press(&mut app, KeyCode::End);
        press_keys(&mut app, "i!");
        command(&mut app, "pdf");
        assert_eq!(error(&app), None);
        let text =
            String::from_utf8_lossy(&fs::read(folder.file("carta.pdf")).unwrap()).into_owned();
        assert!(text.contains("(Hola mundo!) Tj"));
        assert!(app.modified);
    }

    #[test]
    fn pdf_takes_a_name_and_only_a_pdf_name() {
        let folder = TestFolder::new("pdf-name");
        let mut app = app_with("uno");
        command(&mut app, &format!("pdf {}", folder.file("copia")));
        assert_eq!(
            info(&app),
            format!("Exported {} (1 page)", folder.file("copia.pdf"))
        );
        command(&mut app, &format!("pdf {}", folder.file("otra.PDF")));
        assert!(Path::new(&folder.file("otra.PDF")).exists());
        // Never over a document, whatever is typed.
        command(&mut app, &format!("w {}", folder.file("carta")));
        command(&mut app, &format!("pdf {}", folder.file("carta.odt")));
        assert_eq!(
            error(&app),
            Some("A PDF cannot be called .odt. Type :pdf name")
        );
        assert_eq!(saved_text(&folder.file("carta.odt")), "uno");
        // The document has not been given another name by exporting.
        assert_eq!(
            app.file.as_deref(),
            Some(Path::new(&folder.file("carta.odt")))
        );

        let path = |name| pdf_path(name, Some("/home/omar"));
        assert_eq!(path("carta"), Ok(PathBuf::from("carta.pdf")));
        assert_eq!(
            path("~/docs/carta.pdf"),
            Ok(PathBuf::from("/home/omar/docs/carta.pdf"))
        );
        assert!(path("carta.fodt").is_err());
    }

    #[test]
    fn a_pdf_that_was_already_there_is_replaced_only_when_told() {
        let folder = TestFolder::new("pdf-exists");
        fs::write(folder.file("carta.pdf"), "el PDF de otra cosa").unwrap();
        let mut app = app_with("uno");
        command(&mut app, &format!("w {}", folder.file("carta")));

        command(&mut app, "pdf");
        let expected = format!(
            "{} already exists. Use :pdf! to replace it",
            folder.file("carta.pdf")
        );
        assert_eq!(error(&app), Some(expected.as_str()));
        assert_eq!(
            fs::read(folder.file("carta.pdf")).unwrap(),
            b"el PDF de otra cosa"
        );

        command(&mut app, "pdf!");
        assert_eq!(error(&app), None);
        assert!(
            fs::read(folder.file("carta.pdf"))
                .unwrap()
                .starts_with(b"%PDF")
        );
        // From now on it is this document's PDF.
        command(&mut app, "pdf");
        assert_eq!(error(&app), None);
        // Opening another document forgets that.
        command(&mut app, &format!("e {}", folder.file("carta")));
        command(&mut app, "pdf");
        assert_eq!(error(&app), Some(expected.as_str()));
    }

    #[test]
    fn the_export_says_how_many_pages_and_what_the_pdf_font_lacks() {
        let folder = TestFolder::new("pdf-note");
        let mut app = app_showing(&"linea\n".repeat(60));
        command(&mut app, &format!("pdf {}", folder.file("largo")));
        assert_eq!(
            info(&app),
            format!("Exported {} (2 pages)", folder.file("largo.pdf"))
        );
        let mut app = app_showing("alfa α, beta β");
        command(&mut app, &format!("pdf {}", folder.file("griego")));
        assert_eq!(
            info(&app),
            format!(
                "Exported {} (1 page). 2 characters not in the PDF font, shown as ?",
                folder.file("griego.pdf")
            )
        );
        // A folder that is not there.
        command(&mut app, &format!("pdf {}", folder.file("no/hay/x")));
        assert!(error(&app).is_some_and(|text| text.starts_with("Could not export ")));
    }

    #[test]
    fn the_pdf_button_exports_or_asks_for_a_name() {
        let folder = TestFolder::new("pdf-button");
        let mut app = app_with("uno");
        app.tab = Tab::File;
        click_button(&mut app, "To PDF");
        assert_eq!(
            (app.mode, app.command_line.as_str()),
            (Mode::Command, "pdf ")
        );
        type_text(&mut app, &folder.file("suelto"));
        press(&mut app, KeyCode::Enter);
        assert!(Path::new(&folder.file("suelto.pdf")).exists());
        // Exporting did not give the document a name.
        assert!(app.file.is_none() && app.modified);

        // Once the document has a name, the button and Space f p just export.
        command(&mut app, &format!("w {}", folder.file("carta")));
        app.tab = Tab::File;
        click_button(&mut app, "To PDF");
        assert_eq!(app.mode, Mode::Normal);
        assert!(Path::new(&folder.file("carta.pdf")).exists());
        fs::remove_file(folder.file("carta.pdf")).unwrap();
        press_keys(&mut app, " fp");
        assert_eq!(
            info(&app),
            format!("Exported {} (1 page)", folder.file("carta.pdf"))
        );
    }

    // ----- The ribbon from the keyboard -----

    #[test]
    fn space_lights_the_letters_and_a_letter_presses_its_button() {
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, " ");
        assert!(app.menu);
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (0, 0)));
        assert!(!app.modified);
        press_keys(&mut app, "b");
        assert!(!app.menu);
        assert_eq!(marked(&app), "{B:uno} dos|tres");
        // Space e centers. The marks that start a list while typing are
        // the letters of the lists.
        press_keys(&mut app, " e -");
        assert_eq!(marked(&app), "(C)* {B:uno} dos|tres");
        press_keys(&mut app, " 1");
        assert_eq!(marked(&app), "(C)# {B:uno} dos|tres");
        // Each one is a step for undo, like the key it stands for.
        press_keys(&mut app, " z");
        assert_eq!(marked(&app), "(C)* {B:uno} dos|tres");
        press_keys(&mut app, " y");
        assert_eq!(marked(&app), "(C)# {B:uno} dos|tres");
    }

    #[test]
    fn the_menu_acts_on_the_selection_and_leaves_it_selected() {
        let mut app = app_showing("uno dos\ntres");
        // Select "dos", then Space u.
        press_keys(&mut app, "wve u");
        assert_eq!(marked(&app), "uno {U:dos}|tres");
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Visual, "dos"));
        press_keys(&mut app, " i r");
        assert_eq!(marked(&app), "(R)uno {IU:dos}|tres");
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Visual, "dos"));
        // Cutting ends the selection, as `d` does; pasting brings it back.
        press_keys(&mut app, " x");
        assert_eq!(
            (marked(&app).as_str(), app.mode),
            ("(R)uno |tres", Mode::Normal)
        );
        press_keys(&mut app, " v");
        assert_eq!(marked(&app), "(R)uno {IU:dos}|tres");
    }

    #[test]
    fn space_f_opens_the_file_tab_for_one_button() {
        let mut app = app_showing("uno");
        press_keys(&mut app, " f");
        assert!(app.menu);
        assert_eq!((app.tab, app.mode), (Tab::File, Mode::Normal));
        // `h` goes back, and the letters are those of the Home tab again.
        press_keys(&mut app, "h");
        assert_eq!((app.tab, app.menu), (Tab::Home, true));
        press_keys(&mut app, "fa");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "w "));
        // With the button pressed, the ribbon is back on the Home tab.
        assert_eq!((app.tab, app.menu), (Tab::Home, false));
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, " fo");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "e "));
        press(&mut app, KeyCode::Esc);
        // A document without a name yet: the PDF needs one.
        press_keys(&mut app, " fp");
        assert_eq!(
            (app.mode, app.command_line.as_str()),
            (Mode::Command, "pdf ")
        );
        assert_eq!((app.tab, app.menu), (Tab::Home, false));
        press(&mut app, KeyCode::Esc);

        // `s` is Save on the File tab only: on the Home tab it is no button.
        press_keys(&mut app, " s");
        assert_eq!((app.mode, app.menu), (Mode::Normal, false));
        press_keys(&mut app, " fs");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "w "));
        press(&mut app, KeyCode::Esc);
        assert!(app.running);
        press_keys(&mut app, " fq");
        assert!(!app.running);
    }

    #[test]
    fn any_other_key_closes_the_menu_and_does_nothing_else() {
        let mut app = app_showing("uno dos\ntres");
        press_keys(&mut app, "l");
        for code in [
            KeyCode::Esc,
            KeyCode::Char(' '),
            KeyCode::Char('k'),
            KeyCode::Char('w'),
            KeyCode::Char(':'),
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::Backspace,
        ] {
            press_keys(&mut app, " ");
            assert!(app.menu, "{code:?}");
            press(&mut app, code);
            assert!(!app.menu, "{code:?}");
            assert_eq!((cursor(&app), app.mode), ((0, 1), Mode::Normal), "{code:?}");
        }
        // Ctrl with a letter is not that letter.
        press_keys(&mut app, " ");
        press_ctrl(&mut app, KeyCode::Char('b'));
        assert!(!app.menu);
        assert_eq!(marked(&app), "uno dos|tres");
        assert!(!app.modified);
        // Closed from the File tab, the ribbon goes back to the Home tab.
        press_keys(&mut app, " f");
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.tab, app.menu), (Tab::Home, false));
        // And the keys are commands again.
        press_keys(&mut app, "x");
        assert_eq!(marked(&app), "uo dos|tres");
    }

    #[test]
    fn space_starts_on_the_home_tab_whatever_tab_was_open() {
        let mut app = app_showing("uno");
        click_at(&mut app, &whole_screen(), 16, 0);
        assert_eq!(app.tab, Tab::File);
        press_keys(&mut app, " ");
        assert_eq!((app.tab, app.menu), (Tab::Home, true));
        press_keys(&mut app, "b");
        assert_eq!(marked(&app), "{B:uno}");
    }

    #[test]
    fn capital_letters_press_the_same_buttons() {
        // With Caps Lock on, or Shift held.
        let mut app = app_showing("uno");
        press_keys(&mut app, " B E");
        assert_eq!(marked(&app), "(C){B:uno}");
        press_keys(&mut app, " FA");
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, "w "));
    }

    #[test]
    fn space_is_a_menu_only_where_letters_are_commands() {
        // While typing it types a space.
        let mut app = app_with("uno");
        press_keys(&mut app, " b");
        assert!(!app.menu);
        assert_eq!(marked(&app), "uno b");
        // On the command line it is part of the command.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, ":w a");
        assert!(!app.menu);
        assert_eq!(app.command_line, "w a");
    }

    #[test]
    fn the_mouse_and_a_paste_take_over_from_the_menu() {
        let mut app = app_showing("uno dos");
        // A click on a button presses it, and the menu is over: `b` is a
        // movement again.
        press_keys(&mut app, " ");
        click_button(&mut app, "Bold");
        assert!(!app.menu);
        press_keys(&mut app, "b");
        assert_eq!(marked(&app), "{B:uno} dos");
        // A click on the sheet moves the cursor, as always.
        press_keys(&mut app, " ");
        click_sheet(&mut app, 10 + 5, 6);
        assert!(!app.menu);
        assert_eq!(cursor(&app), (0, 5));
        // A click on a tab opens it, and it stays open.
        press_keys(&mut app, " ");
        click_at(&mut app, &whole_screen(), 16, 0);
        assert_eq!((app.tab, app.menu), (Tab::File, false));
        // Pasted text goes to the page, not to the menu.
        press_keys(&mut app, " ");
        app.on_paste("b", WIDE);
        assert!(!app.menu);
        assert_eq!(marked(&app), "{B:uno} dbos");
    }

    // ----- Everything together -----

    /// A small repeatable source of "random" numbers, so that a failure can
    /// be reproduced from its seed.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            // The constants of Knuth's MMIX generator.
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % sides
        }
    }

    #[test]
    fn random_input_never_breaks_the_document_and_undo_gives_back_the_original() {
        let original = "uno dos tres\n\nsegundo párrafo, algo más largo que el primero\nfin";
        let plain = "hjklwbe0$GgvVydxcpiao PuU ñ.-1";
        let special = [
            KeyCode::Esc,
            KeyCode::Enter,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::F(7),
            KeyCode::Tab,
            KeyCode::BackTab,
        ];
        let modifiers = [
            KeyModifiers::NONE,
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
            KeyModifiers::SHIFT.union(KeyModifiers::CONTROL),
        ];
        // No Ctrl+S, Ctrl+O, Ctrl+Q or `:` here: they would write files or quit.
        let with_ctrl = "acxvzybiulerj";
        let pasted = ["x", "dos\rtres", "", "a\tb 😀\n"];
        let home_buttons: Vec<&Button> = Tab::Home.groups().iter().copied().flatten().collect();
        let buttons = [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::ScrollDown,
            MouseEventKind::ScrollUp,
        ];

        let folder = TestFolder::new("random-input");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let wide = picture_file(&folder, "ancha.jpg", 300, 60);

        for seed in 1..=20 {
            let mut dice = Dice(seed);
            // Every run starts with a system clipboard that cannot be read.
            copy_outside(None);
            let mut app = app_on_a_desktop(original);
            app.load_speller = tiny_speller;
            app.start_spelling();
            // Every other run is in a terminal that draws images itself.
            app.images.found(seed % 2 == 0);
            for step in 0..400 {
                match dice.roll(10) {
                    0..=4 => {
                        let character = plain.chars().nth(dice.roll(plain.chars().count()));
                        press(&mut app, KeyCode::Char(character.unwrap()));
                    }
                    5 | 6 => {
                        let code = special[dice.roll(special.len())];
                        app.on_key(KeyEvent::new(code, modifiers[dice.roll(4)]), SMALL);
                    }
                    7 => {
                        let character = with_ctrl.chars().nth(dice.roll(with_ctrl.len()));
                        press_ctrl(&mut app, KeyCode::Char(character.unwrap()));
                    }
                    8 => {
                        let event = MouseEvent {
                            kind: buttons[dice.roll(buttons.len())],
                            column: dice.roll(60) as u16,
                            row: dice.roll(24) as u16,
                            modifiers: modifiers[dice.roll(2)],
                        };
                        app.on_mouse(event, &bare(SMALL));
                    }
                    9 if dice.roll(4) == 0 => {
                        // Another program copies something, the clipboard
                        // stops being readable, or what was copied here
                        // reaches the system clipboard.
                        let texts = ["x", "dos\ntres", "linea\n", "a\nb\n", "😀\n", ""];
                        match dice.roll(texts.len() + 2) {
                            pick if pick < texts.len() => copy_outside(Some(texts[pick])),
                            pick if pick == texts.len() => copy_outside(None),
                            _ => send_out(&mut app),
                        }
                    }
                    9 if dice.roll(4) == 0 => {
                        // Spelling: jump to a wrong word, correct it, take
                        // it as right, or switch the marks off and on.
                        let keys = ["]s", "[s", "z=", "z=1", "]sz=2", "zg", "z=a"];
                        match dice.roll(keys.len() + 2) {
                            pick if pick < keys.len() => press_keys(&mut app, keys[pick]),
                            pick if pick == keys.len() => app.set_spelling(""),
                            // The right button on the cursor's word, and a
                            // click on one of the corrections if it has any.
                            _ => {
                                if let Some((column, row)) = app.screen_cell_of(app.cursor, SMALL) {
                                    let event = MouseEvent {
                                        kind: MouseEventKind::Down(MouseButton::Right),
                                        column,
                                        row,
                                        modifiers: KeyModifiers::NONE,
                                    };
                                    app.on_mouse(event, &bare(SMALL));
                                }
                                if let Some(menu) = app.corrections_box(SMALL) {
                                    let row = menu.y + dice.roll(usize::from(menu.height)) as u16;
                                    click(&mut app, SMALL, menu.x, row);
                                    assert!(app.corrections.is_none());
                                }
                            }
                        }
                    }
                    9 if dice.roll(4) == 0 => {
                        // Two keys in a row: whole paragraphs, in Normal mode.
                        let twice = if dice.roll(2) == 0 { 'd' } else { 'y' };
                        press(&mut app, KeyCode::Char(twice));
                        press(&mut app, KeyCode::Char(twice));
                    }
                    9 if dice.roll(4) == 0 => {
                        // The commands that have no key of their own yet.
                        let names = [
                            "bullets",
                            "numbers",
                            "table 2x2",
                            "table 3",
                            "table 1x1",
                            "table 16 1",
                            "col",
                            "col before",
                            "col del",
                            "row above",
                            "row del",
                            "image 12",
                            "image 200",
                            "image del",
                            &format!("image {square}"),
                            &format!("image {wide} 30"),
                            "graphics kitty",
                            "graphics konsole",
                            "graphics blocks",
                            "help",
                            "help tables",
                            "math x^2",
                            "math \\frac{a}{b} + \\sqrt{c}",
                            "math! y_i = \\sum_k a_k",
                            "math del",
                            "math \\frac{a",
                        ];
                        app.history.close_step();
                        app.execute(names[dice.roll(names.len())]);
                    }
                    9 if dice.roll(4) == 0 => {
                        // Tab in the command line. It only looks: at the
                        // files of this crate, where the tests run.
                        let lines = ["e ", "image s", "w src/", "pdf ../", "e src/zz", "bold"];
                        let press = |app: &mut App, code| {
                            app.on_key(KeyEvent::new(code, KeyModifiers::NONE), SMALL);
                        };
                        press(&mut app, KeyCode::Esc);
                        app.open_command_line(lines[dice.roll(lines.len())]);
                        for _ in 0..dice.roll(5) {
                            let code = if dice.roll(3) == 0 {
                                KeyCode::BackTab
                            } else {
                                KeyCode::Tab
                            };
                            press(&mut app, code);
                            let length = app.command_line.chars().count();
                            assert!(app.command_cursor <= length);
                        }
                        press(&mut app, KeyCode::Esc);
                        assert_eq!(app.completions(), None);
                    }
                    9 if dice.roll(3) == 0 => {
                        // A button of the Home tab. (Those of the File tab
                        // would write files or quit.)
                        let button = home_buttons[dice.roll(home_buttons.len())];
                        app.press_button(button, SMALL);
                    }
                    _ => app.on_paste(pasted[dice.roll(pasted.len())], SMALL),
                }

                let context = format!("seed {seed}, step {step}");
                assert_eq!(app.cursor, app.document.clamp(app.cursor), "{context}");
                // No table row is ever left with a cell missing.
                assert!(app.document.is_well_formed(), "{context}");
                if let Some(anchor) = app.anchor {
                    assert_eq!(anchor, app.document.clamp(anchor), "{context}");
                    assert!(matches!(app.mode, Mode::Visual | Mode::Insert), "{context}");
                }
                let fresh = Layout::new(&app.document);
                assert_eq!(app.layout.lines(), fresh.lines(), "{context}");
                // Every picture on the pages is where it belongs and has
                // been made ready to draw.
                assert_eq!(app.layout.pictures(), fresh.pictures(), "{context}");
                for placed in app.layout.pictures() {
                    let is_ready = app.preview(placed.picture).is_some()
                        || app.formula_drawing(placed.picture).is_some();
                    assert!(is_ready, "{context}");
                }
                // What `main.rs` does before every draw: a terminal that
                // draws images has every one in view, and what is written
                // to it is whole messages.
                app.clamp_scroll(SMALL);
                app.prepare_pictures(SMALL);
                let viewport = app.viewport(SMALL);
                for placed in app.layout.pictures() {
                    let is_selected = app.is_picture_selected(placed.paragraph);
                    let number = app.images.number_of(placed.picture, is_selected);
                    let in_view = view::is_picture_in_view(&app, &viewport, placed);
                    // (A formula is characters: it is never handed over.)
                    let is_formula = app.formula_drawing(placed.picture).is_some();
                    if app.images.is_on() && in_view && !is_formula {
                        assert!(number.is_some(), "{context}");
                    } else if !app.images.is_on() || is_formula {
                        assert!(number.is_none(), "{context}");
                    }
                }
                let written = app.images.take_output();
                if !written.is_empty() {
                    // With the images off, all that is written takes them
                    // back, and the last message is one that does.
                    let text = String::from_utf8_lossy(&written);
                    let last = text.rsplit("\x1b_G").next().unwrap_or_default();
                    assert!(
                        app.images.is_on() || last.starts_with("a=d,d=I,"),
                        "{context}"
                    );
                    assert!(written.starts_with(b"\x1b_G"), "{context}");
                    assert!(written.ends_with(b"\x1b\\"), "{context}");
                }
                assert!(app.running, "{context}");
                // No random key reaches the File tab, whose buttons write
                // files and quit: `f` is not among them. Nor the command
                // line: the only line that Enter or two clicks can open
                // is the one of a formula, where nothing is a command.
                let is_typing_a_command =
                    app.mode == Mode::Command && app.prompt == Prompt::Command;
                assert_eq!(
                    (app.tab, is_typing_a_command),
                    (Tab::Home, false),
                    "{context}"
                );
                // Every character has a format, no more and no fewer.
                for paragraph in app.document.paragraphs() {
                    assert_eq!(paragraph.formats().len(), paragraph.len(), "{context}");
                }
            }

            // Undoing everything gives back the original, and redoing
            // everything gives back the result. (The random keys may have
            // ended on an undo: redo first, so that "everything" is the same
            // both times.) Esc twice: the first one may only close the
            // menu of the ribbon, which leaves a selection as it was.
            press(&mut app, KeyCode::Esc);
            press(&mut app, KeyCode::Esc);
            assert_eq!((app.mode, app.menu), (Mode::Normal, false), "seed {seed}");
            for _ in 0..2000 {
                press(&mut app, KeyCode::Char('U'));
            }
            let result = app.document.clone();
            // Whatever the keys made, both kinds of file hold all of it.
            let flat = retro_odf::fodt::from_fodt(&retro_odf::fodt::to_fodt(&result)).unwrap();
            assert_eq!(flat.lost, Vec::<String>::new(), "seed {seed}");
            assert_eq!(flat.document, result, "seed {seed}");
            let packed = retro_odf::odt::to_odt(&result).unwrap();
            let unpacked = retro_odf::odt::from_odt(&packed).unwrap();
            assert_eq!(unpacked.lost, Vec::<String>::new(), "seed {seed}");
            assert_eq!(unpacked.document, result, "seed {seed}");

            for _ in 0..2000 {
                press(&mut app, KeyCode::Char('u'));
            }
            assert_eq!(app.document, app_showing(original).document, "seed {seed}");
            assert!(!app.modified, "seed {seed}");
            for _ in 0..2000 {
                press(&mut app, KeyCode::Char('U'));
            }
            // Text and formats alike.
            assert_eq!(app.document, result, "seed {seed}");
        }
    }

    // ----- Bold, italic and underline -----

    /// The text with its formats marked: `uno {B:dos} tres`, paragraphs
    /// separated by `|`. A paragraph that is not aligned left starts with
    /// `(C)`, `(R)` or `(J)`, and an item of a list with `* ` (bullets) or
    /// `# ` (numbers).
    fn marked(app: &App) -> String {
        let mut text = String::new();
        for (index, paragraph) in app.document.paragraphs().iter().enumerate() {
            if index > 0 {
                text.push('|');
            }
            text.push_str(match paragraph.alignment() {
                Alignment::Left => "",
                Alignment::Center => "(C)",
                Alignment::Right => "(R)",
                Alignment::Justified => "(J)",
            });
            text.push_str(match paragraph.list() {
                Some(List::Bullets) => "* ",
                Some(List::Numbers) => "# ",
                None => "",
            });
            let mut open = Format::default();
            for (&character, &format) in paragraph.chars().iter().zip(paragraph.formats()) {
                if format != open {
                    if !open.is_plain() {
                        text.push('}');
                    }
                    if !format.is_plain() {
                        text.push('{');
                        for (attribute, letter) in Attribute::ALL.into_iter().zip(['B', 'I', 'U']) {
                            if format.has(attribute) {
                                text.push(letter);
                            }
                        }
                        text.push(':');
                    }
                    open = format;
                }
                text.push(character);
            }
            if !open.is_plain() {
                text.push('}');
            }
        }
        text
    }

    fn ctrl(app: &mut App, letter: char) {
        press_ctrl(app, KeyCode::Char(letter));
    }

    #[test]
    fn ctrl_b_formats_the_selection_and_keeps_it_selected() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "uno {B:dos} tres");
        // Still selected, to give it another format right away.
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Visual, "dos"));
        ctrl(&mut app, 'u');
        assert_eq!(marked(&app), "uno {BU:dos} tres");
        assert!(app.modified);
        // The text itself did not change.
        assert_eq!(app.document.text(), "uno dos tres");
    }

    #[test]
    fn formatting_twice_takes_the_format_away() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'i');
        ctrl(&mut app, 'i');
        assert_eq!(marked(&app), "uno dos tres");
    }

    #[test]
    fn a_selection_with_only_part_in_a_format_gets_it_all_over() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);
        // "dos tres": half bold, half not. The first Ctrl+B makes all of it
        // bold; the second takes it away from all of it.
        press_keys(&mut app, "0wv$");
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "uno {B:dos tres}");
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "uno dos tres");
    }

    #[test]
    fn each_format_is_one_undo_step() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        ctrl(&mut app, 'i');
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "uno {B:dos} tres");
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "uno dos tres");
        assert!(!app.modified);
        press_keys(&mut app, "UU");
        assert_eq!(marked(&app), "uno {BI:dos} tres");
    }

    #[test]
    fn with_nothing_selected_normal_mode_formats_the_word_under_the_cursor() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wl");
        ctrl(&mut app, 'u');
        assert_eq!(marked(&app), "uno {U:dos} tres");
        // Nothing got selected and the cursor did not move.
        assert_eq!(
            (app.mode, app.anchor, cursor(&app)),
            (Mode::Normal, None, (0, 5))
        );

        // In an empty paragraph there is nothing to format.
        let mut app = App::new();
        ctrl(&mut app, 'b');
        assert_eq!(info(&app), "Nothing to format here");
        assert!(!app.modified);
    }

    #[test]
    fn while_typing_ctrl_b_changes_what_comes_next() {
        let mut app = app_with("uno ");
        ctrl(&mut app, 'b');
        assert!(app.typing_format().bold);
        // Nothing changed yet.
        assert!(!app.modified || app.document.text() == "uno ");
        type_text(&mut app, "dos");
        ctrl(&mut app, 'b');
        type_text(&mut app, " tres");
        assert_eq!(marked(&app), "uno {B:dos} tres");

        // Several at once.
        ctrl(&mut app, 'i');
        ctrl(&mut app, 'u');
        type_text(&mut app, "!");
        assert_eq!(marked(&app), "uno {B:dos} tres{IU:!}");
    }

    #[test]
    fn new_text_looks_like_the_text_before_it() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);

        // After the bold word: bold. (`a` puts the cursor after the "s".)
        press_keys(&mut app, "a");
        type_text(&mut app, "X");
        assert_eq!(marked(&app), "uno {B:dosX} tres");
        // Before the bold word the character before is a plain space.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "0wi");
        type_text(&mut app, "Y");
        assert_eq!(marked(&app), "uno Y{B:dosX} tres");

        // At the start of a paragraph there is nothing before: it looks
        // like what follows.
        let mut app = app_showing("uno");
        press_keys(&mut app, "ve");
        ctrl(&mut app, 'i');
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "0i");
        type_text(&mut app, "Z");
        assert_eq!(marked(&app), "{I:Zuno}");
    }

    #[test]
    fn moving_the_cursor_forgets_the_format_chosen_for_typing() {
        let mut app = app_with("uno dos");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Left);
        type_text(&mut app, "X");
        assert_eq!(marked(&app), "uno doXs");

        // So does leaving Insert mode.
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "i");
        type_text(&mut app, "Y");
        assert_eq!(marked(&app), "uno doXYs");
    }

    #[test]
    fn backspace_and_enter_keep_the_format_being_typed() {
        let mut app = app_with("uno ");
        ctrl(&mut app, 'b');
        type_text(&mut app, "x");
        // The only bold letter is deleted; what replaces it is still bold.
        press(&mut app, KeyCode::Backspace);
        type_text(&mut app, "dos");
        assert_eq!(marked(&app), "uno {B:dos}");
        // A new paragraph carries on in bold.
        type_text(&mut app, "\ntres");
        assert_eq!(marked(&app), "uno {B:dos}|{B:tres}");
    }

    #[test]
    fn typing_over_a_selection_takes_the_format_of_what_it_replaces() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        // `c` cuts the bold word and types in its place.
        press_keys(&mut app, "c");
        type_text(&mut app, "2");
        assert_eq!(marked(&app), "uno {B:2} tres");

        // The same with a selection made while typing.
        press_shift(&mut app, KeyCode::Left);
        type_text(&mut app, "dos");
        assert_eq!(marked(&app), "uno {B:dos} tres");
    }

    #[test]
    fn formats_can_be_given_to_a_selection_made_while_typing() {
        let mut app = app_with("uno dos");
        for _ in 0..3 {
            press_shift(&mut app, KeyCode::Left);
        }
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "uno {B:dos}");
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Insert, "dos"));
    }

    #[test]
    fn copied_text_keeps_its_formats_and_pasted_text_from_outside_takes_them() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        // Copy "o dos t": plain, bold and plain again.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "0llvwwy");
        // The system clipboard gets the plain text.
        assert_eq!(app.take_copied().as_deref(), Some("o dos t"));
        press_keys(&mut app, "$p");
        assert_eq!(marked(&app), "uno {B:dos} treso {B:dos} t");

        // Text pasted by the terminal has no format of its own: it takes
        // the one of the place it lands in.
        press_keys(&mut app, "0wa");
        app.on_paste("X", WIDE);
        assert_eq!(marked(&app), "uno {B:dXos} treso {B:dos} t");
    }

    #[test]
    fn the_format_commands_act_on_the_selection_and_keep_it() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "wve");
        type_text(&mut app, ":");
        // The selection is still there while the command is typed.
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Command, "dos"));
        type_text(&mut app, "bold\n");
        assert_eq!(marked(&app), "uno {B:dos} tres");
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Visual, "dos"));
        type_text(&mut app, ":underline\n");
        assert_eq!(marked(&app), "uno {BU:dos} tres");

        // Esc on the command line goes back to the selection.
        type_text(&mut app, ":ital");
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.mode, selected(&app).as_str()), (Mode::Visual, "dos"));
        assert_eq!(marked(&app), "uno {BU:dos} tres");

        // One undo for each command.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "uno {B:dos} tres");
    }

    #[test]
    fn the_format_commands_without_a_selection_act_on_the_word() {
        let mut app = app_showing("uno dos tres");
        press_keys(&mut app, "w");
        type_text(&mut app, ":italic\n");
        assert_eq!(marked(&app), "uno {I:dos} tres");
        assert_eq!((app.mode, app.anchor), (Mode::Normal, None));
    }

    #[test]
    fn the_character_under_the_cursor_decides_for_its_whole_word() {
        // A bold word followed by a comma: the commonest case there is.
        // The comma belongs to the word and was never bold.
        let mut app = app_showing("uno, dos");
        press_keys(&mut app, "vll");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);
        assert_eq!(marked(&app), "{B:uno}, dos");
        assert_eq!(cursor(&app), (0, 2));
        // On a bold letter, Ctrl+B takes bold away at the first press.
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "uno, dos");
        // On a plain letter it gives bold to the whole word, comma and all.
        ctrl(&mut app, 'b');
        assert_eq!(marked(&app), "{B:uno,} dos");
        // On the plain comma of a bold word, it gives; on the bold word, it
        // takes away from the comma too.
        press_keys(&mut app, "0vll");
        ctrl(&mut app, 'i');
        press(&mut app, KeyCode::Esc);
        assert_eq!(marked(&app), "{BI:uno}{B:,} dos");
        press_keys(&mut app, "l");
        assert_eq!(cursor(&app), (0, 3));
        ctrl(&mut app, 'i');
        assert_eq!(marked(&app), "{BI:uno,} dos");
        ctrl(&mut app, 'i');
        assert_eq!(marked(&app), "{B:uno,} dos");
        // Each press is one step for undo.
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "{BI:uno,} dos");
    }

    #[test]
    fn formats_are_saved_and_opened_again() {
        let folder = TestFolder::new("formats");
        let mut app = app_showing("uno dos tres\ncuatro");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "jv$");
        ctrl(&mut app, 'i');
        ctrl(&mut app, 'u');
        command(&mut app, &format!("w {}", folder.file("formato")));
        assert!(error(&app).is_none());

        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("formato")));
        assert_eq!(marked(&other), "uno {B:dos} tres|{IU:cuatro}");
        assert!(other.lost.is_empty());
        assert_eq!(other.document, app.document);
    }

    #[test]
    fn the_status_bar_is_told_the_format_at_the_cursor() {
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "wve");
        ctrl(&mut app, 'b');
        press(&mut app, KeyCode::Esc);
        // Normal mode: the character under the cursor.
        assert!(app.format_at_cursor().bold);
        press_keys(&mut app, "0");
        assert!(app.format_at_cursor().is_plain());
        // Insert mode: what is about to be typed.
        press_keys(&mut app, "i");
        ctrl(&mut app, 'u');
        assert!(app.format_at_cursor().underline);
    }

    // ----- Alignment -----

    #[test]
    fn the_word_shortcuts_align_the_paragraph_of_the_cursor() {
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "j");
        ctrl(&mut app, 'e');
        assert_eq!(marked(&app), "uno|(C)dos|tres");
        ctrl(&mut app, 'r');
        assert_eq!(marked(&app), "uno|(R)dos|tres");
        ctrl(&mut app, 'j');
        assert_eq!(marked(&app), "uno|(J)dos|tres");
        ctrl(&mut app, 'l');
        assert_eq!(marked(&app), "uno|dos|tres");
        assert!(app.modified);
        // The text and the cursor are where they were.
        assert_eq!(app.document.text(), "uno\ndos\ntres");
        assert_eq!((app.mode, cursor(&app)), (Mode::Normal, (1, 0)));
    }

    #[test]
    fn asking_for_the_alignment_a_paragraph_already_has_puts_it_back_left() {
        let mut app = app_showing("uno");
        ctrl(&mut app, 'e');
        ctrl(&mut app, 'e');
        assert_eq!(marked(&app), "uno");
        // Left on left changes nothing, and is not a change to undo.
        ctrl(&mut app, 'l');
        press_keys(&mut app, "uu");
        assert_eq!(marked(&app), "uno");
        press_keys(&mut app, "u");
        assert_eq!(info(&app), "Nothing to undo");
    }

    #[test]
    fn a_selection_aligns_every_paragraph_it_touches_and_stays_selected() {
        let mut app = app_showing("uno\ndos\ntres\ncuatro");
        // From the middle of "dos" to the middle of "tres".
        press_keys(&mut app, "jlvj");
        ctrl(&mut app, 'e');
        assert_eq!(marked(&app), "uno|(C)dos|(C)tres|cuatro");
        assert_eq!(
            (app.mode, selected(&app).as_str()),
            (Mode::Visual, "os\ntr")
        );
        // Some centered and some not: the same key centers them all.
        press_keys(&mut app, "j");
        ctrl(&mut app, 'e');
        assert_eq!(marked(&app), "uno|(C)dos|(C)tres|(C)cuatro");
        // All centered: now it takes the centering away.
        ctrl(&mut app, 'e');
        assert_eq!(marked(&app), "uno|dos|tres|cuatro");
    }

    #[test]
    fn a_selection_that_ends_at_a_paragraph_break_does_not_reach_the_next_one() {
        let mut app = app_showing("uno\ndos");
        // "uno" and its break: the cursor sits on the break.
        press_keys(&mut app, "v$");
        assert_eq!(selected(&app), "uno\n");
        ctrl(&mut app, 'r');
        assert_eq!(marked(&app), "(R)uno|dos");
    }

    #[test]
    fn each_alignment_is_one_undo_step() {
        let mut app = app_showing("uno\ndos");
        press_keys(&mut app, "vj");
        ctrl(&mut app, 'e');
        ctrl(&mut app, 'r');
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "(C)uno|(C)dos");
        press_keys(&mut app, "u");
        assert_eq!(marked(&app), "uno|dos");
        assert!(!app.modified);
        press_keys(&mut app, "UU");
        assert_eq!(marked(&app), "(R)uno|(R)dos");
    }

    #[test]
    fn the_alignment_commands_work_from_the_command_line() {
        let mut app = app_showing("uno\ndos\ntres");
        type_text(&mut app, ":center\n");
        assert_eq!(marked(&app), "(C)uno|dos|tres");
        // On a selection, which stays selected.
        press_keys(&mut app, "jvj");
        type_text(&mut app, ":right\n");
        assert_eq!(marked(&app), "(C)uno|(R)dos|(R)tres");
        assert_eq!(app.mode, Mode::Visual);
        type_text(&mut app, ":justify\n");
        assert_eq!(marked(&app), "(C)uno|(J)dos|(J)tres");
        type_text(&mut app, ":left\n");
        assert_eq!(marked(&app), "(C)uno|dos|tres");
    }

    #[test]
    fn aligning_while_typing_keeps_typing_and_the_new_paragraphs_follow() {
        let mut app = app_with("Titulo");
        ctrl(&mut app, 'e');
        assert_eq!(app.mode, Mode::Insert);
        // Enter carries the alignment on to the next paragraph.
        type_text(&mut app, "\nsubtitulo\n");
        ctrl(&mut app, 'l');
        type_text(&mut app, "cuerpo");
        assert_eq!(marked(&app), "(C)Titulo|(C)subtitulo|cuerpo");

        // The format chosen for typing is not lost by aligning.
        ctrl(&mut app, 'b');
        ctrl(&mut app, 'j');
        type_text(&mut app, "!");
        assert_eq!(marked(&app), "(C)Titulo|(C)subtitulo|(J)cuerpo{B:!}");
    }

    #[test]
    fn the_cursor_and_the_mouse_follow_the_alignment() {
        let mut app = app_showing("uno");
        ctrl(&mut app, 'r');
        // "uno" now ends at the right margin: columns 62, 63 and 64 of 65.
        let cell = app.layout.cell_of(app.cursor);
        assert_eq!((cell.row, cell.col), (0, 62));
        press_keys(&mut app, "$");
        assert_eq!(app.layout.cell_of(app.cursor).col, 65);

        // A click on the "n", where it is now drawn.
        click_sheet(&mut app, 10 + 63, 6);
        assert_eq!(cursor(&app), (0, 1));
        // A click on the blank part of the line goes to its start.
        click_sheet(&mut app, 10 + 20, 6);
        assert_eq!(cursor(&app), (0, 0));
    }

    #[test]
    fn up_and_down_keep_the_column_across_differently_aligned_paragraphs() {
        let mut app = app_showing("uno dos tres cuatro\nabajo");
        press_keys(&mut app, "j");
        ctrl(&mut app, 'r');
        // "abajo" takes columns 60 to 64. From its "b" (column 61) up to
        // the first paragraph, which is too short to reach that far.
        press_keys(&mut app, "l");
        press_keys(&mut app, "k");
        assert_eq!(cursor(&app), (0, 19));
        // And down again to the same column, not to the same offset.
        press_keys(&mut app, "j");
        assert_eq!(cursor(&app), (1, 1));
    }

    #[test]
    fn alignment_is_saved_and_opened_again() {
        let folder = TestFolder::new("alignment");
        let mut app = app_showing("Titulo\n\ncuerpo del texto\nfirma");
        ctrl(&mut app, 'e');
        press_keys(&mut app, "jj");
        ctrl(&mut app, 'j');
        press_keys(&mut app, "j");
        ctrl(&mut app, 'r');
        command(&mut app, &format!("w {}", folder.file("alineado")));
        assert!(error(&app).is_none());

        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("alineado")));
        assert_eq!(marked(&other), "(C)Titulo||(J)cuerpo del texto|(R)firma");
        assert!(other.lost.is_empty());
        assert_eq!(other.document, app.document);
    }

    #[test]
    fn a_whole_paragraph_keeps_its_alignment_when_copied_and_pasted() {
        let mut app = app_showing("Titulo\ncuerpo");
        ctrl(&mut app, 'e');
        // "Titulo" with its paragraph break, pasted before "cuerpo".
        press_keys(&mut app, "v$y");
        press_keys(&mut app, "j0P");
        assert_eq!(marked(&app), "(C)Titulo|(C)Titulo|cuerpo");
        // Cut back out, it leaves things as they were.
        press_keys(&mut app, "kv$d");
        assert_eq!(marked(&app), "(C)Titulo|cuerpo");
    }

    // ----- Lists -----

    #[test]
    fn the_list_commands_make_items_of_the_paragraph_of_the_cursor() {
        let mut app = app_showing("uno\ndos\ntres");
        press_keys(&mut app, "j");
        type_text(&mut app, ":bullets\n");
        assert_eq!(marked(&app), "uno|* dos|tres");
        // From one kind to the other, and off by asking again.
        type_text(&mut app, ":numbers\n");
        assert_eq!(marked(&app), "uno|# dos|tres");
        type_text(&mut app, ":numbers\n");
        assert_eq!(marked(&app), "uno|dos|tres");
        assert!(app.modified);
        assert_eq!(app.document.text(), "uno\ndos\ntres");
    }

    #[test]
    fn a_selection_makes_a_list_of_every_paragraph_it_touches() {
        let mut app = app_showing("uno\ndos\ntres\ncuatro");
        press_keys(&mut app, "vj");
        type_text(&mut app, ":numbers\n");
        assert_eq!(marked(&app), "# uno|# dos|tres|cuatro");
        assert_eq!(app.mode, Mode::Visual);
        // Part of the selection already numbered: the same command numbers
        // the rest; asked once more, it takes the numbers away from all.
        press_keys(&mut app, "j");
        type_text(&mut app, ":numbers\n");
        assert_eq!(marked(&app), "# uno|# dos|# tres|cuatro");
        type_text(&mut app, ":numbers\n");
        assert_eq!(marked(&app), "uno|dos|tres|cuatro");

        // One undo for each command.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "uu");
        assert_eq!(marked(&app), "# uno|# dos|tres|cuatro");
    }

    #[test]
    fn enter_in_an_item_starts_the_next_one() {
        let mut app = app_showing("uno");
        type_text(&mut app, ":bullets\n");
        // To the end of the item, and into Insert mode after its last letter.
        press_keys(&mut app, "$a");
        type_text(&mut app, "\ndos\ntres");
        assert_eq!(marked(&app), "* uno|* dos|* tres");
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        let mut app = app_showing("");
        type_text(&mut app, ":numbers\n");
        press_keys(&mut app, "i");
        type_text(&mut app, "uno\ndos\n");
        assert_eq!(marked(&app), "# uno|# dos|# ");
        // The empty third item becomes an ordinary paragraph; no new one.
        type_text(&mut app, "\n");
        assert_eq!(marked(&app), "# uno|# dos|");
        assert_eq!(cursor(&app), (2, 0));
        type_text(&mut app, "fuera");
        assert_eq!(marked(&app), "# uno|# dos|fuera");

        // Ending the list is one step of undo.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "uu");
        assert_eq!(marked(&app), "# uno|# dos|# ");
    }

    #[test]
    fn backspace_at_the_start_of_an_item_takes_its_bullet_first() {
        let mut app = app_showing("uno\ndos");
        press_keys(&mut app, "j");
        type_text(&mut app, ":bullets\n");
        press_keys(&mut app, "i");
        press(&mut app, KeyCode::Backspace);
        // The text is where it was, without its bullet.
        assert_eq!(marked(&app), "uno|dos");
        assert_eq!(cursor(&app), (1, 0));
        // Once more, and it joins the paragraph above as always.
        press(&mut app, KeyCode::Backspace);
        assert_eq!(marked(&app), "unodos");

        press_ctrl(&mut app, KeyCode::Char('z'));
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(marked(&app), "uno|* dos");
    }

    #[test]
    fn typing_a_dash_and_a_space_starts_a_bullet_list() {
        for marks in ["- ", "* "] {
            let mut app = app_with("");
            type_text(&mut app, marks);
            assert_eq!(marked(&app), "* ", "{marks:?}");
            assert_eq!(cursor(&app), (0, 0));
            type_text(&mut app, "uno\ndos");
            assert_eq!(marked(&app), "* uno|* dos");
        }
    }

    #[test]
    fn typing_a_one_and_a_dot_starts_a_numbered_list() {
        for marks in ["1. ", "1) "] {
            let mut app = app_with("antes\n");
            type_text(&mut app, marks);
            type_text(&mut app, "uno");
            assert_eq!(marked(&app), "antes|# uno", "{marks:?}");
        }
    }

    #[test]
    fn undoing_once_gives_back_the_marks_as_they_were_typed() {
        let mut app = app_with("");
        type_text(&mut app, "- ");
        press_ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(marked(&app), "- ");
        assert_eq!(cursor(&app), (0, 2));
        // And typing goes on as plain text: the list is not started again.
        type_text(&mut app, "no era una lista");
        assert_eq!(marked(&app), "- no era una lista");
    }

    #[test]
    fn the_marks_start_a_list_only_at_the_start_of_a_paragraph_that_is_not_one() {
        // In the middle of a line they are text.
        let mut app = app_with("a - b * c 1. d");
        assert_eq!(marked(&app), "a - b * c 1. d");
        // Other numbers are text too.
        let mut numbers = app_with("2. dos");
        assert_eq!(marked(&numbers), "2. dos");
        press(&mut numbers, KeyCode::Esc);

        // Before text that was already there, they do start one.
        press(&mut app, KeyCode::Home);
        type_text(&mut app, "- ");
        assert_eq!(marked(&app), "* a - b * c 1. d");
        // Inside an item they are text.
        type_text(&mut app, "- ");
        assert_eq!(marked(&app), "* - a - b * c 1. d");
    }

    #[test]
    fn the_cursor_of_an_item_starts_where_its_text_does() {
        let mut app = app_showing("uno");
        type_text(&mut app, ":bullets\n");
        assert_eq!(app.layout.cell_of(app.cursor).col, 5);
        // A click on the bullet goes to the start of the text.
        press_keys(&mut app, "$");
        click_sheet(&mut app, 10 + 3, 6);
        assert_eq!(cursor(&app), (0, 0));
        click_sheet(&mut app, 10 + 6, 6);
        assert_eq!(cursor(&app), (0, 1));
    }

    #[test]
    fn lists_are_saved_and_opened_again() {
        let folder = TestFolder::new("lists");
        // Enter on the empty item after "leche" ends the list; one more
        // leaves a blank line.
        let mut app = app_with("Compras:\n- pan\nleche\n\n\nPasos:\n1. abrir\ncerrar");
        assert_eq!(
            marked(&app),
            "Compras:|* pan|* leche||Pasos:|# abrir|# cerrar"
        );
        command(&mut app, &format!("w {}", folder.file("listas")));
        assert!(error(&app).is_none());

        let mut other = App::new();
        command(&mut other, &format!("e {}", folder.file("listas")));
        assert_eq!(
            marked(&other),
            "Compras:|* pan|* leche||Pasos:|# abrir|# cerrar"
        );
        assert!(other.lost.is_empty());
        assert_eq!(other.document, app.document);
    }

    #[test]
    fn whole_items_are_still_items_when_copied_and_pasted() {
        let mut app = app_showing("uno\ndos\nfin");
        press_keys(&mut app, "vj");
        type_text(&mut app, ":bullets\n");
        press(&mut app, KeyCode::Esc);
        // The first item with its break, pasted before "fin".
        press_keys(&mut app, "ggv$y");
        press_keys(&mut app, "G0P");
        assert_eq!(marked(&app), "* uno|* dos|* uno|fin");
    }

    #[test]
    fn a_selection_with_nothing_in_it_does_not_swallow_what_is_typed_next() {
        // Selecting one way and back leaves nothing selected.
        let mut app = app_with("uno");
        press_shift(&mut app, KeyCode::Left);
        press_shift(&mut app, KeyCode::Right);
        assert_eq!(selected(&app), "");
        type_text(&mut app, "ab");
        assert_eq!(app.document.text(), "unoab");
        assert_eq!(app.anchor, None);

        // So does Shift with a movement that has nowhere to go.
        let mut app = app_with("");
        press_shift(&mut app, KeyCode::Left);
        type_text(&mut app, "ab");
        assert_eq!(app.document.text(), "ab");
    }

    // ----- Pictures -----

    /// Writes a picture of `width` by `height` pixels in a folder, as a
    /// PNG or a JPEG according to its name, and returns its full path.
    pub(crate) fn picture_file(folder: &TestFolder, name: &str, width: u32, height: u32) -> String {
        let picture = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x * 255 / width) as u8, (y * 255 / height) as u8, 160])
        });
        let path = folder.file(name);
        picture.save(&path).unwrap();
        path
    }

    /// An app showing "uno", an empty paragraph and "tres", with the
    /// cursor on the empty one: where the tests put their pictures.
    fn app_for_pictures() -> App {
        let mut app = app_showing("uno\n\ntres");
        press_keys(&mut app, "j");
        app
    }

    #[test]
    fn an_image_is_put_in_at_the_cursor_at_its_natural_size() {
        let folder = TestFolder::new("image-natural");
        // 96 pixels are an inch: ten cells across, and six rows down.
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");
        assert_eq!((cursor(&app), app.mode), ((1, 0), Mode::Normal));
        assert!(
            info(&app).starts_with("Image of 10 by 6 cells. "),
            "{}",
            info(&app)
        );
        assert!(app.modified);
        // It is on the page, under "uno", and ready to be drawn.
        let [placed] = app.layout.pictures() else {
            panic!("one picture expected");
        };
        assert_eq!((placed.paragraph, placed.top, placed.col), (1, 1, 0));
        assert!(app.preview(placed.picture).is_some());
        assert_eq!(app.document.pictures_in_use().len(), 1);

        // What is typed there is its caption; the text goes on below.
        press_keys(&mut app, "iFigura 1");
        press(&mut app, KeyCode::Enter);
        press_keys(&mut app, "dos");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "uno\n{10x6}Figura 1\ndos\ntres");
        // Each thing is undone on its own, the image last.
        press_keys(&mut app, "uu");
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n\ntres");
        assert!(app.layout.pictures().is_empty());
        press_keys(&mut app, "U");
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");

        // In the middle of a line, the text after the cursor goes below.
        let mut app = app_showing("uno dos");
        press_keys(&mut app, "w");
        command(&mut app, &format!("img {square}"));
        assert_eq!(shape(&app), "uno \n{10x6}\ndos");
        assert_eq!(cursor(&app), (1, 0));
        // It is aligned like the text it was put in.
        let mut app = app_for_pictures();
        command(&mut app, "center");
        command(&mut app, &format!("image {square}"));
        assert_eq!(app.layout.pictures()[0].col, 28);
    }

    #[test]
    fn the_view_follows_the_cursor_after_a_command() {
        let folder = TestFolder::new("image-view");
        let tall = picture_file(&folder, "alta.png", 300, 400);
        // Forty lines, and then an image too tall for what is left of
        // the page: it goes to the next one with its caption.
        let mut app = app_showing(&"renglón\n".repeat(40));
        app.on_key(KeyEvent::new(KeyCode::Char('G'), KeyModifiers::NONE), SMALL);
        assert!(app.screen_cell_of(app.cursor, SMALL).is_some());
        for character in format!(":image {tall}").chars() {
            app.on_key(
                KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
                SMALL,
            );
        }
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), SMALL);
        assert_eq!(app.layout.cell_of(app.cursor).page, 1);
        // The caption, where the cursor is, is on screen.
        assert!(app.screen_cell_of(app.cursor, SMALL).is_some());
    }

    #[test]
    fn an_image_can_be_given_a_width_and_never_outgrows_the_page() {
        let folder = TestFolder::new("image-width");
        let wide = picture_file(&folder, "ancha.jpg", 400, 100);
        let tall = picture_file(&folder, "alta.png", 50, 400);
        let spaced = picture_file(&folder, "mi foto.png", 96, 96);
        let put = |argument: &str| {
            let mut app = app_for_pictures();
            command(&mut app, &format!("image {argument}"));
            assert_eq!(error(&app), None);
            shape(&app)
        };
        // Four times as wide as tall: 0.6 rows a column, over four.
        assert_eq!(put(&format!("{wide} 40")), "uno\n{40x6}\ntres");
        assert_eq!(put(&wide), "uno\n{42x6}\ntres");
        // Never wider than the text, which is 65 cells across.
        assert_eq!(put(&format!("{wide} 200")), "uno\n{65x10}\ntres");
        // One too tall is made narrower: it takes 53 rows at the most,
        // a page less the first line of its caption.
        assert_eq!(put(&format!("{tall} 30")), "uno\n{11x53}\ntres");
        // A name with spaces, alone, with a width, and in quotes.
        assert_eq!(put(&spaced), "uno\n{10x6}\ntres");
        assert_eq!(put(&format!("{spaced} 20")), "uno\n{20x12}\ntres");
        assert_eq!(put(&format!("\"{spaced}\" 20")), "uno\n{20x12}\ntres");
    }

    #[test]
    fn what_cannot_be_an_image_is_refused_and_changes_nothing() {
        let folder = TestFolder::new("image-refused");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        let refused = |app: &mut App, argument: &str| {
            command(app, &format!("image {argument}"));
            assert_eq!(shape(app), "uno\n\ntres", "{argument}");
            assert!(!app.modified && app.document.pictures_in_use().is_empty());
            error(app).unwrap_or_default().to_string()
        };
        let missing = folder.file("nada.png");
        let problem = refused(&mut app, &missing);
        assert!(
            problem.starts_with(&format!("Cannot read {missing}: ")),
            "{problem}"
        );
        let notes = folder.file("notas.txt");
        fs::write(&notes, "hola").unwrap();
        assert_eq!(
            refused(&mut app, &notes),
            format!("{notes} is not a PNG or JPEG picture")
        );
        // A file that starts as a picture and is cut short.
        let cut = folder.file("rota.png");
        fs::write(&cut, &fs::read(&square).unwrap()[..60]).unwrap();
        let problem = refused(&mut app, &cut);
        assert!(
            problem.starts_with("The PNG picture cannot be read: "),
            "{problem}"
        );
        // With nothing to work on.
        assert_eq!(
            refused(&mut app, ""),
            "Usage: :image FILE, or :image FILE 40 for 40 cells across"
        );
        assert_eq!(refused(&mut app, "30"), NOT_ON_AN_IMAGE);
        assert_eq!(refused(&mut app, "del"), NOT_ON_AN_IMAGE);

        // Not inside a table, by the command or by the button.
        let mut app = app_with_table(&["a", "b"]);
        command(&mut app, &format!("image {square}"));
        assert_eq!(error(&app), Some("An image cannot go inside a table"));
        assert_eq!(shape(&app), "antes\n[a|b]\ndespués");
        assert!(!app.is_ready(Command::InsertImage));
        press_keys(&mut app, " ni");
        assert_eq!(info(&app), "An image cannot go inside a table");
        assert_eq!(app.mode, Mode::Normal);
        // Outside it, the button asks for the name of the file.
        press_keys(&mut app, "gg ni");
        assert_eq!(
            (app.mode, app.command_line.as_str()),
            (Mode::Command, "image ")
        );
        assert!(app.is_ready(Command::InsertImage));
    }

    #[test]
    fn an_image_changes_width_says_what_it_is_and_goes_away() {
        let folder = TestFolder::new("image-resize");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        press_keys(&mut app, "ipie");
        press(&mut app, KeyCode::Esc);

        command(&mut app, "image 20");
        assert_eq!(shape(&app), "uno\n{20x12}pie\ntres");
        assert_eq!(info(&app), "Image of 20 by 12 cells");
        assert_eq!(cursor(&app), (1, 3));
        // The new size is ready to draw too.
        assert!(app.preview(app.layout.pictures()[0].picture).is_some());
        command(&mut app, "image 20");
        assert_eq!(info(&app), "The image is 20 by 12 cells already");
        command(&mut app, "image");
        assert_eq!(
            info(&app),
            "Image of 20 by 12 cells (PNG, 96 x 96 pixels). :image 30 makes it wider"
        );
        // A change of size is one step for undo.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");
        press_keys(&mut app, "U");

        // Taken away, it leaves its caption as ordinary text.
        command(&mut app, "image del");
        assert_eq!(shape(&app), "uno\npie\ntres");
        assert_eq!(
            info(&app),
            "Image removed. Its caption stays, as ordinary text"
        );
        assert!(app.layout.pictures().is_empty());
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n{20x12}pie\ntres");
    }

    #[test]
    fn the_keys_treat_an_image_as_the_start_of_its_paragraph() {
        let folder = TestFolder::new("image-keys");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let fresh = || {
            let mut app = app_for_pictures();
            command(&mut app, &format!("image {square}"));
            press_keys(&mut app, "ipie");
            press(&mut app, KeyCode::Esc);
            app.history.close_step();
            assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");
            app
        };
        // Enter leaves the image above; `o` and `O` open plain paragraphs.
        let mut app = fresh();
        press_keys(&mut app, "0lli");
        press(&mut app, KeyCode::Enter);
        assert_eq!(shape(&app), "uno\n{10x6}pi\ne\ntres");
        let mut app = fresh();
        press_keys(&mut app, "ox");
        assert_eq!(shape(&app), "uno\n{10x6}pie\nx\ntres");
        let mut app = fresh();
        press_keys(&mut app, "Ox");
        assert_eq!(shape(&app), "uno\nx\n{10x6}pie\ntres");
        assert_eq!(cursor(&app), (1, 1));
        // Opening the line and typing in it are two steps for undo.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "uu");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");

        // Backspace at the start of the caption takes the image and
        // nothing else; the cursor stays. Again, and the lines join.
        let mut app = fresh();
        press_keys(&mut app, "0i");
        press(&mut app, KeyCode::Backspace);
        assert_eq!(shape(&app), "uno\npie\ntres");
        assert_eq!(cursor(&app), (1, 0));
        press(&mut app, KeyCode::Backspace);
        assert_eq!(shape(&app), "unopie\ntres");
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\npie\ntres");
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");
        // Delete at the end of the line above does the same.
        let mut app = fresh();
        press_keys(&mut app, "kA");
        press(&mut app, KeyCode::Delete);
        assert_eq!(shape(&app), "uno\npie\ntres");
        assert_eq!(cursor(&app), (0, 3));
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");

        // By whole lines, the image goes and comes with its paragraph.
        let mut app = fresh();
        press_keys(&mut app, "dd");
        assert_eq!(shape(&app), "uno\ntres");
        press_keys(&mut app, "p");
        assert_eq!(shape(&app), "uno\ntres\n{10x6}pie");
        press_keys(&mut app, "ggP");
        assert_eq!(shape(&app), "{10x6}pie\nuno\ntres\n{10x6}pie");
        assert_eq!(app.document.pictures_in_use().len(), 1);
        // The line above it goes without touching it.
        let mut app = fresh();
        press_keys(&mut app, "kdd");
        assert_eq!(shape(&app), "{10x6}pie\ntres");
        // `cc` empties the caption and keeps the image.
        let mut app = fresh();
        press_keys(&mut app, "ccotro");
        assert_eq!(shape(&app), "uno\n{10x6}otro\ntres");

        // A selection that runs over the start of the caption has the
        // image in it; one inside the caption does not.
        let mut app = fresh();
        press_keys(&mut app, "0vl");
        assert!(!app.is_picture_selected(1));
        press_keys(&mut app, "d");
        assert_eq!(shape(&app), "uno\n{10x6}e\ntres");
        let mut app = fresh();
        press_keys(&mut app, "ggvjl");
        assert!(app.is_picture_selected(1));
        press_keys(&mut app, "y");
        // (The block cursor of Visual mode is on the "i", which is
        // selected too.)
        press_keys(&mut app, "ggvjld");
        assert_eq!(shape(&app), "e\ntres");
        // Pasted, it comes back with the image.
        press_keys(&mut app, "P");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");
        // Whole lines selected with `V` have their images.
        let mut app = fresh();
        press_keys(&mut app, "V");
        assert!(app.is_picture_selected(1));
        assert!(!app.is_picture_selected(0));

        // Operators with a movement stop at the end of the line above,
        // as they always did: they do not reach the image.
        for keys in ["k0dw", "k0d$", "k0dwdw", "k0cw", "k$x", "k0de", "k$dw"] {
            let mut app = fresh();
            press_keys(&mut app, keys);
            let lines = shape(&app);
            assert!(lines.ends_with("\n{10x6}pie\ntres"), "{keys}: {lines}");
        }
        // By lines they take it with its paragraph.
        let mut app = fresh();
        press_keys(&mut app, "kdj");
        assert_eq!(shape(&app), "tres");
        let mut app = fresh();
        press_keys(&mut app, "dk");
        assert_eq!(shape(&app), "tres");

        // An image is not an item of a list.
        let mut app = fresh();
        assert!(!app.is_ready(Command::Bullets));
        command(&mut app, "bullets");
        assert_eq!(shape(&app), "uno\n{10x6}pie\ntres");
        assert!(app.document.paragraphs()[1].list().is_none());
    }

    #[test]
    fn images_are_saved_in_the_file_and_come_back_when_it_is_opened() {
        let folder = TestFolder::new("image-files");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let photo = picture_file(&folder, "foto.jpg", 300, 200);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        command(&mut app, "center");
        press_keys(&mut app, "iFigura 1");
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "G");
        command(&mut app, &format!("image {photo} 30"));
        let written = "uno\n{10x6}Figura 1\ntres\n{30x12}";
        assert_eq!(shape(&app), written);
        let original = app.document.clone();

        // Both kinds of file hold the document whole, pictures and all.
        for name in ["fotos.odt", "fotos.fodt"] {
            let path = folder.file(name);
            command(&mut app, &format!("w {path}"));
            assert_eq!(info(&app), format!("Saved {path}"));
            assert_eq!(error(&app), None);
            assert!(!app.modified);

            let mut reader = App::new();
            assert!(reader.open(&path, false));
            assert_eq!(info(&reader), format!("Opened {path}"));
            assert_eq!(reader.lost, Vec::<String>::new());
            assert_eq!(shape(&reader), written);
            assert_eq!(reader.document, original);
            // They are on the page, in place and ready to draw.
            let placed = reader.layout.pictures();
            assert_eq!((placed[0].col, placed[1].col), (28, 0));
            assert!(
                placed
                    .iter()
                    .all(|placed| reader.preview(placed.picture).is_some())
            );
            // The files themselves came back, byte for byte.
            let kept = reader.document.picture_data(placed[1].picture.id).unwrap();
            assert_eq!(kept.bytes(), fs::read(&photo).unwrap());
        }
        // Saved, the document can be left.
        command(&mut app, "q");
        assert!(!app.running);

        // The PDF has them too, and nothing to say about it.
        let pdf = folder.file("fotos.pdf");
        let mut app = App::new();
        assert!(app.open(&folder.file("fotos.odt"), false));
        command(&mut app, &format!("pdf {pdf}"));
        assert_eq!(info(&app), format!("Exported {pdf} (1 page)"));
        let bytes = fs::read(&pdf).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text.matches("/Subtype /Image").count(), 2);
        assert!(text.contains("/Filter /DCTDecode") && text.contains("/Filter /FlateDecode"));
    }

    #[test]
    fn a_damaged_image_in_a_file_is_shown_as_a_block_and_said_when_exporting() {
        let folder = TestFolder::new("image-damaged");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        let path = folder.file("rota.fodt");
        command(&mut app, &format!("w {path}"));
        // The same file with the picture cut short: its start still says
        // it is a PNG of 96 by 96, but its pixels are not there.
        let xml = fs::read_to_string(&path).unwrap();
        let start = xml.find("<office:binary-data>").unwrap() + "<office:binary-data>".len();
        let end = xml.find("</office:binary-data>").unwrap();
        let cut = format!(
            "{}{}{}",
            &xml[..start],
            &xml[start..start + 80],
            &xml[end..]
        );
        fs::write(&path, cut).unwrap();

        let mut app = App::new();
        assert!(app.open(&path, false));
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");
        let placed = app.layout.pictures()[0];
        assert!(app.preview(placed.picture).is_none());
        let pdf = folder.file("rota.pdf");
        command(&mut app, &format!("pdf {pdf}"));
        assert_eq!(
            info(&app),
            format!("Exported {pdf} (1 page). 1 image could not be read: its room is left empty")
        );
    }

    #[test]
    fn a_copied_image_can_be_pasted_into_another_document() {
        let folder = TestFolder::new("image-carried");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        press_keys(&mut app, "yy");
        command(&mut app, &format!("e! {}", folder.file("otro.odt")));
        assert_eq!(shape(&app), "");
        press_keys(&mut app, "p");
        assert_eq!(shape(&app), "\n{10x6}");
        // The picture itself came along, not only its name.
        let placed = app.layout.pictures()[0];
        assert!(app.document.picture_data(placed.picture.id).is_some());
        assert!(app.preview(placed.picture).is_some());
    }

    // ----- Images drawn by the terminal -----

    /// What is waiting to be written to the terminal, as text.
    fn for_the_terminal(app: &mut App) -> String {
        String::from_utf8(app.images.take_output()).unwrap()
    }

    #[test]
    fn a_terminal_that_draws_images_is_handed_the_ones_in_view() {
        let folder = TestFolder::new("image-terminal");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        let picture = app.layout.pictures()[0].picture;

        // Nothing is known about the terminal: blocks, and nothing sent.
        app.prepare_pictures(WIDE);
        assert_eq!(for_the_terminal(&mut app), "");
        assert_eq!(app.images.number_of(picture, false), None);

        // One that draws them gets the picture at the pixels of its ten
        // cells by six, each taken as 10 by 20 until the terminal says.
        app.images.found(true);
        app.prepare_pictures(WIDE);
        let sent = for_the_terminal(&mut app);
        let start = "\x1b_Ga=T,U=1,q=2,f=24,o=z,i=1,s=100,v=120,c=10,r=6,m=";
        assert!(
            sent.starts_with(start),
            "{}",
            &sent[..start.len().min(sent.len())]
        );
        assert!(sent.ends_with("\x1b\\"));
        assert_eq!(app.images.number_of(picture, false), Some(1));
        // Only once, however many times the screen is drawn.
        app.prepare_pictures(WIDE);
        assert_eq!(for_the_terminal(&mut app), "");

        // Selected, it is sent again tinted, as another picture.
        press_keys(&mut app, "V");
        assert!(app.is_picture_selected(1));
        app.prepare_pictures(WIDE);
        assert!(for_the_terminal(&mut app).starts_with("\x1b_Ga=T,U=1,q=2,f=24,o=z,i=2,"));
        assert_eq!(app.images.number_of(picture, true), Some(2));
        press(&mut app, KeyCode::Esc);

        // At another width it is another picture too.
        command(&mut app, "image 20");
        let wider = app.layout.pictures()[0].picture;
        app.prepare_pictures(WIDE);
        let sent = for_the_terminal(&mut app);
        assert!(sent.starts_with("\x1b_Ga=T,U=1,q=2,f=24,o=z,i=3,s=200,v=240,c=20,r=12,"));
        assert_eq!(app.images.number_of(wider, false), Some(3));

        // The terminal says its cells are 8 by 16 pixels: what it has is
        // taken back, and what is in view sent again at that size.
        app.images.set_cell((8, 16));
        app.prepare_pictures(WIDE);
        let sent = for_the_terminal(&mut app);
        let taken_back =
            "\x1b_Ga=d,d=I,i=1,q=2\x1b\\\x1b_Ga=d,d=I,i=2,q=2\x1b\\\x1b_Ga=d,d=I,i=3,q=2\x1b\\";
        let again = "\x1b_Ga=T,U=1,q=2,f=24,o=z,i=4,s=160,v=192,c=20,r=12,";
        assert!(
            sent.starts_with(&format!("{taken_back}{again}")),
            "{sent:.150}"
        );
    }

    #[test]
    fn an_image_is_not_sent_to_the_terminal_until_it_comes_into_view() {
        let folder = TestFolder::new("image-out-of-view");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        // Seventy lines: the last ones are on the second sheet.
        let mut app = app_showing(&"renglón\n".repeat(70));
        app.images.found(true);
        press_keys(&mut app, "G");
        command(&mut app, &format!("image {square}"));
        let picture = app.layout.pictures()[0].picture;
        // Back at the top of the first sheet, it is far below the screen.
        press_keys(&mut app, "gg");
        app.prepare_pictures(WIDE);
        assert_eq!(for_the_terminal(&mut app), "");
        assert_eq!(app.images.number_of(picture, false), None);
        // At the end of the document it is on screen.
        press_keys(&mut app, "G");
        app.prepare_pictures(WIDE);
        assert!(for_the_terminal(&mut app).starts_with("\x1b_Ga=T,"));
        assert_eq!(app.images.number_of(picture, false), Some(1));
    }

    #[test]
    fn graphics_says_what_draws_the_images_and_changes_it() {
        let folder = TestFolder::new("image-graphics");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        command(&mut app, &format!("image {square}"));
        let picture = app.layout.pictures()[0].picture;

        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn with blocks in this terminal. :graphics kitty or konsole tries full \
             pixels"
        );
        command(&mut app, "graphics kitty");
        assert_eq!(
            info(&app),
            "Images are now drawn by the terminal, as kitty takes them. If they do not show, \
             :graphics konsole or blocks"
        );
        assert!(app.images.is_on());
        app.prepare_pictures(WIDE);
        assert!(for_the_terminal(&mut app).starts_with("\x1b_Ga=T,"));
        assert_eq!(app.images.number_of(picture, false), Some(1));
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by the terminal, as asked. :graphics auto or blocks changes it"
        );

        // Back to blocks: the terminal is told to forget the picture.
        command(&mut app, "graphics blocks");
        assert_eq!(info(&app), "Images are now drawn with blocks");
        assert!(!app.images.is_on());
        assert_eq!(for_the_terminal(&mut app), "\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
        assert_eq!(app.images.number_of(picture, false), None);
        app.prepare_pictures(WIDE);
        assert_eq!(for_the_terminal(&mut app), "");
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn with blocks, as asked. :graphics auto, kitty or konsole changes it"
        );

        // Left to the terminal, it goes by what the terminal is.
        command(&mut app, "graphics auto");
        assert_eq!(
            info(&app),
            "Images are now drawn with blocks: this terminal is not known to draw them"
        );
        app.images.found(true);
        command(&mut app, "graphics auto");
        assert_eq!(info(&app), "Images are now drawn by the terminal, in full");
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by the terminal, in full. :graphics blocks changes it"
        );
        assert!(app.images.is_on());

        command(&mut app, "graphics sixel");
        assert_eq!(
            error(&app),
            Some(
                "Unknown way to draw images: sixel. It is :graphics auto, kitty, konsole or blocks"
            )
        );
        assert!(app.images.is_on());
        // None of this is a change to the document.
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");
    }

    #[test]
    fn help_opens_in_place_of_the_page_and_is_left_as_in_vim() {
        let mut app = app_with("uno dos");
        assert_eq!(app.help, None);
        command(&mut app, "help");
        assert_eq!((app.help, app.mode), (Some(0), Mode::Normal));

        // The keys move through the help and do nothing to the document.
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.help, Some(3));
        press(&mut app, KeyCode::Char('k'));
        assert_eq!(app.help, Some(2));
        for key in ['x', 'i', 'd', 'd', 'p', 'u'] {
            press(&mut app, KeyCode::Char(key));
        }
        assert_eq!(shape(&app), "uno dos");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.help.is_some());
        // The ends: it stops with its last line at the bottom.
        press(&mut app, KeyCode::Char('G'));
        let last = app.help.unwrap();
        assert!(last > 0 && last < help::count());
        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.help, Some(last));
        press(&mut app, KeyCode::Char('b'));
        assert!(app.help.unwrap() < last);
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(app.help, Some(0));
        press(&mut app, KeyCode::Char('k'));
        assert_eq!(app.help, Some(0));

        // What is pasted does not go into the document behind it.
        app.on_paste("tres", WIDE);
        assert_eq!(shape(&app), "uno dos");

        // `q` and Esc put it away.
        press(&mut app, KeyCode::Char('q'));
        assert_eq!(app.help, None);
        command(&mut app, "h");
        assert_eq!(app.help, Some(0));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.help, None);

        // And so does `:q`, which with the help open does not leave the
        // program, even with the document not saved.
        type_text(&mut app, "i!");
        press(&mut app, KeyCode::Esc);
        command(&mut app, "help");
        press(&mut app, KeyCode::Char(':'));
        assert_eq!(app.mode, Mode::Command);
        type_text(&mut app, "q");
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            (app.help, app.running, app.mode),
            (None, true, Mode::Normal)
        );
        assert_eq!(error(&app), None);
        assert_eq!(shape(&app), "uno dos!");
    }

    #[test]
    fn help_with_a_word_opens_at_what_tells_about_it() {
        let mut app = app_with("uno");
        command(&mut app, "help tables");
        let line = |app: &App| help::TEXT.lines().nth(app.help.unwrap()).unwrap();
        assert_eq!(line(&app), "TABLES");
        // Asked again from inside the help, it goes to the other part.
        press(&mut app, KeyCode::Char(':'));
        type_text(&mut app, "help :pdf");
        press(&mut app, KeyCode::Enter);
        assert!(line(&app).contains(":pdf   :pdf NAME"));
        // A word it does not have is said, and the help stays where it was.
        let before = app.help;
        press(&mut app, KeyCode::Char(':'));
        type_text(&mut app, "help xyzzy");
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            error(&app),
            Some("No help for xyzzy. :help alone opens it at the top")
        );
        assert_eq!(app.help, before);

        // The wheel moves it, and a click does not reach the page.
        let mut app = app_with("uno dos tres");
        command(&mut app, "help");
        let none = KeyModifiers::NONE;
        mouse(&mut app, MouseEventKind::ScrollDown, 10, 10, none);
        assert_eq!(app.help, Some(3));
        mouse(&mut app, MouseEventKind::ScrollUp, 10, 10, none);
        mouse(&mut app, MouseEventKind::ScrollUp, 10, 10, none);
        assert_eq!(app.help, Some(0));
        let cursor = app.cursor;
        mouse(
            &mut app,
            MouseEventKind::Down(MouseButton::Left),
            20,
            8,
            none,
        );
        assert_eq!((app.cursor, app.mode), (cursor, Mode::Normal));
    }

    #[test]
    fn graphics_calls_the_terminal_by_its_name() {
        // Ghostty draws the images, as kitty does.
        let mut app = app_for_pictures();
        app.images.set_terminal(Terminal::Ghostty);
        app.images.found(true);
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by Ghostty, in full. :graphics blocks changes it"
        );
        command(&mut app, "graphics auto");
        assert_eq!(info(&app), "Images are now drawn by Ghostty, in full");
        command(&mut app, "graphics kitty");
        assert_eq!(
            info(&app),
            "Images are now drawn by Ghostty, as kitty takes them. If they do not show, :graphics \
             konsole or blocks"
        );
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by Ghostty, as asked. :graphics auto or blocks changes it"
        );

        // Konsole draws them too, told where each goes.
        let mut app = app_for_pictures();
        app.images.set_terminal(Terminal::Konsole);
        app.images.found_way(Way::Placed);
        assert!(app.images.is_on());
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by Konsole, in full. :graphics blocks changes it"
        );
        command(&mut app, "graphics blocks");
        assert!(!app.images.is_on());
        command(&mut app, "graphics konsole");
        assert_eq!(app.images.way(), Way::Placed);
        assert_eq!(
            info(&app),
            "Images are now drawn by Konsole, as Konsole takes them. If they do not show, \
             :graphics kitty or blocks"
        );
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn by Konsole, as asked. :graphics auto or blocks changes it"
        );
        command(&mut app, "graphics auto");
        assert_eq!(info(&app), "Images are now drawn by Konsole, in full");
        assert_eq!(app.images.way(), Way::Placed);

        // GNOME Terminal has no way to: it gets blocks, and is not
        // offered something to try that would not work in it.
        let mut app = app_for_pictures();
        app.images.set_terminal(Terminal::Gnome);
        assert!(!app.images.is_on());
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn with blocks: GNOME Terminal has no way to draw them in full"
        );
        command(&mut app, "graphics auto");
        assert_eq!(
            info(&app),
            "Images are now drawn with blocks: GNOME Terminal has no way to draw them in full"
        );
        // Asked for, they are handed over all the same.
        command(&mut app, "graphics kitty");
        assert!(app.images.is_on());

        // kitty inside tmux is kitty, but the images do not get through.
        let mut app = app_for_pictures();
        app.images.set_terminal(Terminal::Kitty);
        command(&mut app, "graphics");
        assert_eq!(
            info(&app),
            "Images are drawn with blocks in this terminal. :graphics kitty or konsole tries full \
             pixels"
        );
    }

    #[test]
    fn opening_another_document_takes_back_the_images_of_the_one_left() {
        let folder = TestFolder::new("image-left");
        let square = picture_file(&folder, "cuadro.png", 96, 96);
        let mut app = app_for_pictures();
        app.images.choose(Choice::Kitty);
        app.images.set_cell((8, 16));
        command(&mut app, &format!("image {square}"));
        app.prepare_pictures(WIDE);
        assert!(for_the_terminal(&mut app).starts_with("\x1b_Ga=T,"));

        command(&mut app, &format!("w {}", folder.file("con-imagen.odt")));
        command(&mut app, &format!("e {}", folder.file("otro.odt")));
        assert_eq!(shape(&app), "");
        assert_eq!(for_the_terminal(&mut app), "\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
        // The terminal still draws the images, and its cells are the same.
        assert_eq!(app.images.choice(), Choice::Kitty);
        command(&mut app, &format!("e {}", folder.file("con-imagen.odt")));
        assert_eq!(shape(&app), "uno\n{10x6}\ntres");
        app.prepare_pictures(WIDE);
        let sent = for_the_terminal(&mut app);
        assert!(sent.starts_with("\x1b_Ga=T,U=1,q=2,f=24,o=z,i=2,s=80,v=96,c=10,r=6,"));
    }

    // ----- Formulas -----

    #[test]
    fn a_formula_is_put_in_at_the_cursor_drawn_with_characters() {
        let mut app = app_for_pictures();
        command(&mut app, "math x = \\frac{a}{b}");
        // Like an image, it is a paragraph: the formula above, and its
        // caption, still empty, where the cursor is.
        assert_eq!(shape(&app), "uno\n{5x3}\ntres");
        assert_eq!(cursor(&app), (1, 0));
        assert_eq!(
            info(&app),
            "Formula of 5 by 3 cells. Enter on its line opens it to change it"
        );
        let picture = app.layout.pictures()[0].picture;
        let drawing = app.formula_drawing(picture).unwrap();
        assert_eq!(drawing.lines(), ["    a", "x = ─", "    b"]);
        // What the document keeps is the text it was written with.
        let data = app.document.picture_data(picture.id).unwrap();
        assert_eq!(data.formula(), Some("x = \\frac{a}{b}"));
        // It is not an image: it has no preview of colors.
        assert!(app.preview(picture).is_none());

        // Putting it in is one step to undo.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n\ntres");
        press_keys(&mut app, "U");
        assert_eq!(shape(&app), "uno\n{5x3}\ntres");

        // The caption is typed like any text, and Enter goes on below.
        type_text(&mut app, "i(1)\nmás");
        press(&mut app, KeyCode::Esc);
        assert_eq!(shape(&app), "uno\n{5x3}(1)\nmás\ntres");

        // In the middle of a paragraph, the text before it stays above.
        let mut app = app_showing("antes después");
        press_keys(&mut app, "w");
        command(&mut app, "math E = mc^2");
        assert_eq!(shape(&app), "antes \n{7x1}\ndespués");
        // It is cut and pasted with its paragraph, like an image.
        press_keys(&mut app, "ddGp");
        assert_eq!(shape(&app), "antes \ndespués\n{7x1}");
        assert!(
            app.formula_drawing(app.layout.pictures()[0].picture)
                .is_some()
        );
    }

    #[test]
    fn a_formula_is_opened_to_be_changed_and_taken_away() {
        let mut app = app_for_pictures();
        command(&mut app, "math x^2");
        assert_eq!(shape(&app), "uno\n{2x1}\ntres");
        // `:math` alone opens the line with the formula as it was
        // written, to be written back in its place.
        command(&mut app, "math");
        assert_eq!(
            (app.mode, app.command_line.as_str(), app.prompt),
            (Mode::Command, "x^2", Prompt::Formula { in_place: true })
        );
        type_text(&mut app, " + 1\n");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(shape(&app), "uno\n{6x1}\ntres");
        assert_eq!(info(&app), "Formula of 6 by 1 cells");
        let picture = app.layout.pictures()[0].picture;
        assert_eq!(app.formula_drawing(picture).unwrap().lines(), ["x² + 1"]);
        command(&mut app, "math! x^2 + 1");
        assert_eq!(info(&app), "The formula is that already");
        // Changing it is one step to undo.
        press_keys(&mut app, "u");
        assert_eq!(shape(&app), "uno\n{2x1}\ntres");
        press_keys(&mut app, "U");

        // With a caption, taking the formula away leaves the caption.
        type_text(&mut app, "ipie");
        press(&mut app, KeyCode::Esc);
        command(&mut app, "math del");
        assert_eq!(shape(&app), "uno\npie\ntres");
        assert_eq!(
            info(&app),
            "Formula removed. Its caption stays, as ordinary text"
        );

        // Where there is no formula, there is nothing to change.
        for line in ["math del", "math! x"] {
            command(&mut app, line);
            assert_eq!(error(&app), Some(NOT_ON_A_FORMULA), "{line}");
        }
        command(&mut app, "math");
        assert_eq!(
            error(&app),
            Some("Usage: :math FORMULA, written as in LaTeX: :math x = \\frac{a}{b}")
        );
        assert_eq!(shape(&app), "uno\npie\ntres");
    }

    #[test]
    fn a_formula_with_a_mistake_is_refused_and_the_up_key_brings_it_back() {
        let mut app = app_for_pictures();
        command(&mut app, "math \\frac{a}{b");
        assert_eq!(
            error(&app),
            Some("Formula: a { is never closed. (: and the Up key bring it back)")
        );
        assert_eq!(shape(&app), "uno\n\ntres");
        assert!(!app.modified);
        // The line comes back to be mended.
        press_keys(&mut app, ":");
        press(&mut app, KeyCode::Up);
        assert_eq!(app.command_line, "math \\frac{a}{b");
        type_text(&mut app, "}\n");
        assert_eq!(shape(&app), "uno\n{1x3}\ntres");

        // One wider than the text of the page, or taller, is refused.
        let wide = format!("math {}1", "x+".repeat(40));
        command(&mut app, &wide);
        assert_eq!(
            error(&app),
            Some("The formula takes 161 by 1 cells, and the page has room for 65 by 53")
        );
        assert_eq!(shape(&app), "uno\n{1x3}\ntres");

        // A table has no room for one.
        let mut app = app_with_table(&["a", "b"]);
        command(&mut app, "math x");
        assert_eq!(error(&app), Some("A formula cannot go inside a table"));
    }

    #[test]
    fn the_commands_for_images_leave_a_formula_to_its_own() {
        let mut app = app_for_pictures();
        command(&mut app, "math x^2");
        for line in ["image", "image 30"] {
            command(&mut app, line);
            assert_eq!(error(&app), Some(ON_A_FORMULA), "{line}");
            assert_eq!(shape(&app), "uno\n{2x1}\ntres");
        }
        command(&mut app, "image del");
        assert_eq!(shape(&app), "uno\n\ntres");
        assert_eq!(
            info(&app),
            "Formula removed. Its caption stays, as ordinary text"
        );
    }

    #[test]
    fn formulas_are_saved_and_come_back_as_they_were_written() {
        let folder = TestFolder::new("formula-saved");
        let mut app = app_for_pictures();
        command(&mut app, "math x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}");
        type_text(&mut app, "i(1)");
        press(&mut app, KeyCode::Esc);
        command(&mut app, "center");
        assert_eq!(shape(&app), "uno\n{19x4}(1)\ntres");

        for name in ["con-formula.odt", "con-formula.fodt"] {
            let file = folder.file(name);
            command(&mut app, &format!("w {file}"));
            assert_eq!(info(&app), format!("Saved {file}"), "{name}");
            assert!(!app.modified);
            // Opened again, nothing is missing: the formula is there, as
            // it was written, and so are its caption and its place.
            let mut other = app_showing("");
            command(&mut other, &format!("e {file}"));
            assert_eq!(other.lost, Vec::<String>::new(), "{name}");
            assert_eq!(other.document, app.document, "{name}");
            assert_eq!(shape(&other), "uno\n{19x4}(1)\ntres");
            let picture = other.layout.pictures()[0].picture;
            assert_eq!(
                other.formula_of(1).as_deref(),
                Some("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}")
            );
            assert_eq!(other.formula_drawing(picture).unwrap().cols(), 19);
            // And it can be changed there, from its caption.
            press_keys(&mut other, "j");
            command(&mut other, "math! y");
            assert_eq!(shape(&other), "uno\n{1x1}(1)\ntres");
        }

        // The PDF has it too, with nothing to say about it.
        let pdf = folder.file("con-formula.pdf");
        command(&mut app, &format!("pdf {pdf}"));
        assert_eq!(info(&app), format!("Exported {pdf} (1 page)"));
        command(&mut app, "q");
        assert!(!app.running);
    }

    #[test]
    fn the_command_line_has_a_cursor_that_moves() {
        let mut app = app_showing("uno");
        press_keys(&mut app, ":bold");
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("bold", 4));
        // Left and right, and typing where the cursor is.
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Left);
        press_keys(&mut app, "ñ");
        assert_eq!(
            (app.command_line.as_str(), app.command_cursor),
            ("boñld", 3)
        );
        // Backspace takes the character before it, and Delete the one on it.
        press(&mut app, KeyCode::Backspace);
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("bold", 2));
        press(&mut app, KeyCode::Delete);
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("bod", 2));
        // The ends.
        press(&mut app, KeyCode::Home);
        assert_eq!(app.command_cursor, 0);
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Backspace);
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("bod", 0));
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Delete);
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("bod", 3));
        // What is pasted goes where the cursor is, too.
        press(&mut app, KeyCode::Home);
        app.on_paste("a\tá\nno", WIDE);
        assert_eq!(
            (app.command_line.as_str(), app.command_cursor),
            ("aábod", 2)
        );
        // With nothing left, Backspace closes the line.
        press(&mut app, KeyCode::End);
        for _ in 0..5 {
            press(&mut app, KeyCode::Backspace);
        }
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, ""));
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.mode, Mode::Normal);
    }

    // ----- The line of a formula -----

    #[test]
    fn enter_on_a_formula_opens_it_as_it_was_written_to_be_changed() {
        let mut app = app_for_pictures();
        command(&mut app, "math x = \\frac{a}{b}");
        assert_eq!(shape(&app), "uno\n{5x3}\ntres");
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{b}"));
        // Enter, in Normal mode, with the cursor on the formula.
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            (app.mode, app.command_line.as_str(), app.prompt),
            (
                Mode::Command,
                "x = \\frac{a}{b}",
                Prompt::Formula { in_place: true }
            )
        );
        assert_eq!(app.command_cursor, 15);
        // It is mended with the keys of the command line, and Enter
        // writes it in place of the old one.
        for _ in 0..2 {
            press(&mut app, KeyCode::Backspace);
        }
        type_text(&mut app, "c}\n");
        assert_eq!((app.mode, app.prompt), (Mode::Normal, Prompt::Command));
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{c}"));
        assert_eq!(shape(&app), "uno\n{5x3}\ntres");
        // One step to undo.
        press_keys(&mut app, "u");
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{b}"));

        // Esc leaves the formula as it was.
        press(&mut app, KeyCode::Enter);
        type_text(&mut app, " + 1");
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.mode, app.prompt), (Mode::Normal, Prompt::Command));
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{b}"));
        // And so does Enter with nothing in the line, or with the same.
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Enter);
        assert_eq!(info(&app), "The formula is that already");
        press(&mut app, KeyCode::Enter);
        for _ in 0..15 {
            press(&mut app, KeyCode::Backspace);
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{b}"));

        // Where there is no formula, Enter does nothing.
        press_keys(&mut app, "gg");
        assert_eq!(app.formula_at_cursor(), None);
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.mode, app.cursor.paragraph), (Mode::Normal, 0));
        // And in Insert mode it is the Enter of always.
        press_keys(&mut app, "j");
        type_text(&mut app, "i\n");
        assert_eq!(app.mode, Mode::Insert);
    }

    #[test]
    fn a_formula_with_a_mistake_stays_in_its_line_with_what_is_wrong_beside_it() {
        let mut app = app_for_pictures();
        command(&mut app, "math x^2");
        press(&mut app, KeyCode::Enter);
        type_text(&mut app, " + \\frac{a\n");
        // Still there, to be mended.
        assert_eq!(
            (app.mode, app.command_line.as_str()),
            (Mode::Command, "x^2 + \\frac{a")
        );
        assert_eq!(app.prompt_note.as_deref(), Some("a { is never closed"));
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x^2"));
        // The next key takes the note away.
        type_text(&mut app, "}");
        assert_eq!(app.prompt_note, None);
        type_text(&mut app, "{b}\n");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.formula_at_cursor().as_deref(),
            Some("x^2 + \\frac{a}{b}")
        );

        // What is typed there is a formula and nothing else: `del` is
        // three letters, not the command that takes the formula away.
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Home);
        for _ in 0..17 {
            press(&mut app, KeyCode::Delete);
        }
        assert_eq!((app.mode, app.command_line.as_str()), (Mode::Command, ""));
        type_text(&mut app, "del\n");
        assert_eq!(app.formula_at_cursor().as_deref(), Some("del"));
        // Tab and the Up key, which are for commands, do nothing there.
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.command_line, "del");
        assert_eq!(app.completions(), None);
        press(&mut app, KeyCode::Esc);
        // But the Up key of the command line has the formula, as the
        // command that writes it.
        press_keys(&mut app, ":");
        press(&mut app, KeyCode::Up);
        assert_eq!(app.command_line, "math! del");
    }

    #[test]
    fn two_clicks_on_the_drawing_of_a_formula_open_it() {
        // The sheet: `uno` on row 6, the formula on rows 7 to 9, its
        // caption on row 10.
        let mut app = app_for_pictures();
        command(&mut app, "math x = \\frac{a}{b}");
        type_text(&mut app, "i(1) uno");
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, "gg");
        // One click on the drawing puts the cursor in its caption...
        click_sheet(&mut app, 10 + 2, 6 + 2);
        assert_eq!((app.mode, app.cursor.paragraph), (Mode::Normal, 1));
        // ...and a second one opens the formula.
        click_sheet(&mut app, 10 + 2, 6 + 2);
        assert_eq!(
            (app.mode, app.command_line.as_str(), app.prompt),
            (
                Mode::Command,
                "x = \\frac{a}{b}",
                Prompt::Formula { in_place: true }
            )
        );
        assert_eq!(app.anchor, None);
        // A click while the line is open only moves the cursor: with it
        // off the formula, Enter has nothing to write over.
        click_sheet(&mut app, 10 + 1, 6);
        type_text(&mut app, "+ 1\n");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.message.as_ref().is_some_and(|message| message.is_error));
        press_keys(&mut app, "j");
        assert_eq!(app.formula_at_cursor().as_deref(), Some("x = \\frac{a}{b}"));

        // A drag of the mouse that was going on when the line opened
        // selects nothing more: the button is down on the caption, Enter
        // opens the formula, and the mouse moves.
        let (none, left) = (KeyModifiers::NONE, MouseButton::Left);
        mouse(&mut app, MouseEventKind::Down(left), 10 + 1, 6 + 4, none);
        press(&mut app, KeyCode::Enter);
        mouse(&mut app, MouseEventKind::Drag(left), 10 + 2, 6, none);
        assert_eq!((app.mode, app.anchor), (Mode::Command, None));
        press(&mut app, KeyCode::Esc);
        mouse(&mut app, MouseEventKind::Up(left), 10 + 2, 6, none);

        // On the caption, two clicks select a word, as on any text.
        click_sheet(&mut app, 10 + 5, 6 + 4);
        click_sheet(&mut app, 10 + 5, 6 + 4);
        assert_eq!(app.mode, Mode::Visual);
        assert_eq!(selected(&app), "uno");
        press(&mut app, KeyCode::Esc);
        // Beside the drawing, on its rows, nothing opens.
        click_sheet(&mut app, 10 + 30, 6 + 2);
        click_sheet(&mut app, 10 + 30, 6 + 2);
        assert_ne!(app.mode, Mode::Command);
    }

    #[test]
    fn the_button_for_formulas_opens_an_empty_line_for_a_new_one() {
        let mut app = app_for_pictures();
        app.run(Command::InsertFormula, false, WIDE);
        assert_eq!(
            (app.mode, app.command_line.as_str(), app.prompt),
            (Mode::Command, "", Prompt::Formula { in_place: false })
        );
        type_text(&mut app, "E = mc^2\n");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.formula_at_cursor().as_deref(), Some("E = mc^2"));
        // On a formula it is still for a new one, which goes after it.
        app.run(Command::InsertFormula, false, WIDE);
        assert_eq!(app.command_line, "");
        type_text(&mut app, "x\n");
        let formulas = app.layout.pictures().len();
        assert_eq!(formulas, 2);
        // With nothing typed, Enter closes the line and nothing is put in.
        app.run(Command::InsertFormula, false, WIDE);
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.mode, app.layout.pictures().len()), (Mode::Normal, 2));
        // A mistake stays in the line here too.
        app.run(Command::InsertFormula, false, WIDE);
        type_text(&mut app, "\\foo\n");
        assert_eq!(app.mode, Mode::Command);
        assert_eq!(app.prompt_note.as_deref(), Some("\\foo is not known"));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.layout.pictures().len(), 2);
    }

    // ----- Tab in the command line -----

    /// A folder with documents, pictures and a folder inside, and its
    /// path as it is typed, with a `/` after it.
    pub(crate) fn folder_of_files(test: &str) -> (TestFolder, String) {
        let folder = TestFolder::new(test);
        for name in [
            "informe.odt",
            "informe-2.fodt",
            "notas.txt",
            "foto.png",
            "imagenes/lago.jpg",
        ] {
            let path = PathBuf::from(folder.file(name));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
        let path = folder.file("");
        let path = format!("{}/", path.trim_end_matches('/'));
        (folder, path)
    }

    #[test]
    fn tab_finishes_the_name_of_the_only_file_that_fits() {
        let (_folder, path) = folder_of_files("tab-one");
        let mut app = app_showing("uno");
        press_keys(&mut app, &format!(":e {path}informe."));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}informe.odt"));
        assert_eq!(app.command_cursor, app.command_line.chars().count());
        // With one, there is nothing to go through.
        assert_eq!(app.completions(), None);
        assert_eq!(app.mode, Mode::Command);

        // A folder gets its `/`, and the next Tab looks inside it.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":image {path}im"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}imagenes/"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}imagenes/lago.jpg"));

        // What was finished is a line like any other: Enter runs it.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":w {path}nuevo"));
        press(&mut app, KeyCode::Enter);
        press_keys(&mut app, &format!(":e {path}nue"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}nuevo.odt"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.file, Some(PathBuf::from(format!("{path}nuevo.odt"))));
    }

    #[test]
    fn tab_goes_through_the_names_when_several_fit() {
        let (_folder, path) = folder_of_files("tab-several");
        let mut app = app_showing("uno");
        press_keys(&mut app, &format!(":e {path}inf"));
        // What they all start with is written, and they are on offer.
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}informe"));
        assert_eq!(app.command_cursor, app.command_line.chars().count());
        let names = vec!["informe-2.fodt", "informe.odt"];
        assert_eq!(app.completions(), Some((names.clone(), None)));
        // Each Tab writes the next one, around.
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}informe-2.fodt"));
        assert_eq!(app.completions(), Some((names.clone(), Some(0))));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}informe.odt"));
        assert_eq!(app.completions(), Some((names.clone(), Some(1))));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}informe-2.fodt"));
        // With Shift, the one before.
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.command_line, format!("e {path}informe.odt"));
        assert_eq!(app.command_cursor, app.command_line.chars().count());
        // Any other key keeps what is in the line and leaves the list.
        press(&mut app, KeyCode::Left);
        assert_eq!(app.completions(), None);
        assert_eq!(app.command_line, format!("e {path}informe.odt"));

        // From the list, Shift and Tab starts with the last.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":e {path}inf"));
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.command_line, format!("e {path}informe.odt"));

        // A folder with nothing typed after it: all it has for the
        // command, and the line as it was.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":image {path}"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}"));
        assert_eq!(
            app.completions(),
            Some((vec!["foto.png", "imagenes/"], None))
        );
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}foto.png"));
    }

    #[test]
    fn tab_says_when_no_file_fits_and_leaves_other_commands_alone() {
        let (_folder, path) = folder_of_files("tab-none");
        let mut app = app_showing("uno");
        press_keys(&mut app, &format!(":e {path}zzz"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}zzz"));
        assert_eq!(app.completions(), Some((vec![], None)));
        // Tab again looks again.
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.completions(), Some((vec![], None)));
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.completions(), None);
        // A file of another kind is not one for this command.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":e {path}fo"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("e {path}fo"));

        // Commands that take no file, and a command with no name yet.
        for line in ["bold", "math x", "table 2 ", "e", ""] {
            press(&mut app, KeyCode::Esc);
            press_keys(&mut app, &format!(":{line}"));
            assert!(!app.completes_file_names(), "{line}");
            press(&mut app, KeyCode::Tab);
            assert_eq!(app.command_line, line);
            assert_eq!(app.completions(), None);
        }
        // Outside the command line, Tab is what it was.
        press(&mut app, KeyCode::Esc);
        assert!(!app.completes_file_names());
        press_keys(&mut app, ":e ");
        assert!(app.completes_file_names());
    }

    #[test]
    fn tab_finishes_the_name_where_the_cursor_is() {
        let (_folder, path) = folder_of_files("tab-cursor");
        let mut app = app_showing("uno");
        // The width of an image, after its name, stays after it.
        press_keys(&mut app, &format!(":image {path}fo 40"));
        for _ in 0..3 {
            press(&mut app, KeyCode::Left);
        }
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}foto.png 40"));
        assert_eq!(
            app.command_cursor,
            format!("image {path}foto.png").chars().count()
        );
        // Before the name there is nothing to finish.
        press(&mut app, KeyCode::Home);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image {path}foto.png 40"));

        // A name between quotes keeps its quote.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":image \"{path}fo"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("image \"{path}foto.png"));

        // With no name in other capitals, the capitals are mended.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, &format!(":w! {path}INF"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("w! {path}informe"));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.command_line, format!("w! {path}informe-2.fodt"));
    }

    #[test]
    fn the_up_key_brings_back_the_last_line_that_was_run() {
        let mut app = app_showing("uno");
        // Nothing has been run yet.
        press_keys(&mut app, ":");
        press(&mut app, KeyCode::Up);
        assert_eq!(app.command_line, "");
        press(&mut app, KeyCode::Esc);

        command(&mut app, "center");
        assert_eq!(app.document.paragraphs()[0].alignment(), Alignment::Center);
        command(&mut app, "left");
        press_keys(&mut app, ":xyz");
        press(&mut app, KeyCode::Up);
        assert_eq!((app.command_line.as_str(), app.command_cursor), ("left", 4));
        // A line that was left with Esc is not one that was run.
        press(&mut app, KeyCode::Esc);
        press_keys(&mut app, ":");
        press(&mut app, KeyCode::Up);
        assert_eq!(app.command_line, "left");
    }
}
