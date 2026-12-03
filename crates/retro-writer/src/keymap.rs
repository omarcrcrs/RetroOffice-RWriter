//! The key table: which keys run which command, and in which mode.
//!
//! To change what a key does, change its row in `BINDINGS`. Nothing else in
//! the program knows about particular keys.
//!
//! The rule behind the table (see `docs/02-teclado.md`): Ctrl plus a letter
//! does what it does in Word, in every mode; plain letters are vim commands,
//! in Normal and Visual mode only.
//!
//! Shift is not in the table. Held with a key that moves the cursor it means
//! "and select on the way", whatever that key is (see `Key::selects`).

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::Mode;

/// Everything a key can make the program do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    // Moving the cursor.
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    PageUp,
    PageDown,
    WordForward,
    WordBack,
    WordEnd,
    DocumentStart,
    DocumentEnd,

    // Selecting.
    /// Start selecting with the keyboard (Visual mode), or stop.
    Visual,
    /// Start selecting whole paragraphs, or stop: vim's `V`.
    VisualLines,
    SelectAll,
    /// Jump to the other end of the selection, to stretch it from there.
    SwapEnds,

    // Changing mode.
    /// Back to Normal mode. In Normal mode it cancels a half-typed command.
    NormalMode,
    /// Type before the cursor.
    Insert,
    /// Type after the character under the cursor.
    Append,
    /// Start a new paragraph below the current one and type in it.
    OpenBelow,
    /// Start a new paragraph above the current one and type in it.
    OpenAbove,
    /// Open the `:` command line.
    OpenCommandLine,
    /// Light up the letters of the ribbon and wait for one of them.
    Menu,

    // Tables.
    /// Go to the next cell of the table, or to the one before. From the
    /// last cell, the next one is the first of a new row.
    NextCell,
    PreviousCell,
    /// Ask for the size of a table and put it in at the cursor.
    InsertTable,
    /// Ask for the file of a picture and put it in at the cursor.
    InsertImage,
    /// Opens the line at the bottom to write a formula.
    InsertFormula,
    /// Opens the formula the cursor is on, as it was written, to be
    /// changed.
    EditFormula,
    /// Add a row below the row of the cursor, or a column after its
    /// column.
    AddRow,
    AddColumn,
    /// Take away the row of the cursor, or its column.
    DeleteRow,
    DeleteColumn,

    // Spelling.
    /// Go to the next word marked as wrong, or to the one before.
    NextMisspelled,
    PreviousMisspelled,
    /// Offer corrections for the wrong word under the cursor.
    Suggest,
    /// Offer corrections for the wrong word under the cursor, or for the
    /// next one: the key that walks through every wrong word.
    CheckSpelling,
    /// Take the word under the cursor as right from now on.
    AddWord,

    // Editing.
    NewParagraph,
    /// Delete the character before the cursor, joining paragraphs at a start.
    DeleteBefore,
    /// Delete the character after the cursor, joining paragraphs at an end.
    DeleteAfter,
    /// Delete the character under the cursor, never joining paragraphs.
    DeleteChar,
    Undo,
    Redo,

    // Formats. Each switches one on or off for the selection, for the word
    // under the cursor, or for what will be typed next.
    Bold,
    Italic,
    Underline,

    // Alignment of paragraphs: the ones the selection touches, or the one
    // the cursor is in.
    AlignLeft,
    AlignCenter,
    AlignRight,
    Justify,

    // Lists. Each makes the same paragraphs items of a list, or takes them
    // out of it if they all are already.
    Bullets,
    Numbers,

    // The clipboard.
    Copy,
    Cut,
    /// Wait for a movement and act on the text it covers: vim's `d`, `c`
    /// and `y` in Normal mode. The same key again means the paragraph.
    Operator(Operator),
    /// Cut from the cursor to the end of its line: vim's `D`.
    CutToLineEnd,
    /// The same, and start typing there: vim's `C`.
    ChangeToLineEnd,
    /// Copy the paragraph of the cursor, whole: vim's `Y`.
    CopyParagraph,
    /// Cut the selection and start typing in its place.
    Change,
    /// Put the copied text in at the cursor, replacing the selection if
    /// there is one.
    Paste,
    /// Put the copied text in after the character under the cursor.
    PasteAfter,

    // File and program.
    Save,
    /// Ask for a name and save under it.
    SaveAs,
    /// Ask for the name of a file to open.
    Open,
    /// Write the document as a PDF file.
    ExportPdf,
    Quit,
}

impl Command {
    /// Whether the command only moves the cursor. These are the commands
    /// that stretch the selection.
    pub fn is_motion(self) -> bool {
        matches!(
            self,
            Command::Left
                | Command::Right
                | Command::Up
                | Command::Down
                | Command::LineStart
                | Command::LineEnd
                | Command::PageUp
                | Command::PageDown
                | Command::WordForward
                | Command::WordBack
                | Command::WordEnd
                | Command::DocumentStart
                | Command::DocumentEnd
        )
    }
}

/// What to do with the text a movement covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// Take it out and keep it on the clipboard (`d`).
    Cut,
    /// The same, and start typing in its place (`c`).
    Change,
    /// Put a copy of it on the clipboard (`y`).
    Copy,
}

impl Operator {
    /// The key that starts the operator, to show while it waits.
    pub fn key(self) -> char {
        match self {
            Operator::Cut => 'd',
            Operator::Change => 'c',
            Operator::Copy => 'y',
        }
    }
}

/// One press of a key, as the key table sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
}

impl Key {
    /// Reads a key press from the terminal. Combinations the table does not
    /// use yet (anything with Alt) give `None`.
    pub fn from_event(event: KeyEvent) -> Option<Self> {
        if event.modifiers.contains(KeyModifiers::ALT) {
            return None;
        }
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let code = match event.code {
            // Ctrl+S and Ctrl+Shift+S are the same shortcut.
            KeyCode::Char(character) if ctrl => KeyCode::Char(character.to_ascii_lowercase()),
            code => code,
        };
        Some(Self { code, ctrl })
    }

    /// Whether a key press asks to select while moving: Shift held with a
    /// key that is not a character, as in Shift+Right or Ctrl+Shift+End.
    /// With a character, Shift is just how that character is typed.
    pub fn selects(event: KeyEvent) -> bool {
        event.modifiers.contains(KeyModifiers::SHIFT) && !matches!(event.code, KeyCode::Char(_))
    }

    /// The character this key types, if it is a plain character key.
    pub fn text(self) -> Option<char> {
        match self.code {
            KeyCode::Char(character) if !self.ctrl => Some(character),
            _ => None,
        }
    }
}

/// The modes in which a row of the table applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Normal, Insert and Visual: every mode with a cursor on the page.
    All,
    Normal,
    Insert,
    Visual,
    /// Normal and Visual: the two modes where letters are commands.
    Letters,
}

impl Scope {
    fn includes(self, mode: Mode) -> bool {
        match self {
            Scope::All => matches!(mode, Mode::Normal | Mode::Insert | Mode::Visual),
            Scope::Normal => mode == Mode::Normal,
            Scope::Insert => mode == Mode::Insert,
            Scope::Visual => mode == Mode::Visual,
            Scope::Letters => matches!(mode, Mode::Normal | Mode::Visual),
        }
    }
}

/// One row of the key table: in this scope, these keys run this command.
pub struct Binding {
    pub scope: Scope,
    /// Usually one key; several for sequences such as `gg`.
    pub keys: &'static [Key],
    pub command: Command,
}

// Short ways to write keys in the table below.

/// A plain character key: `key('h')`.
const fn key(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
    }
}

/// Ctrl plus a letter: `ctrl('s')`.
const fn ctrl(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: true,
    }
}

/// A key that is not a character: `special(KeyCode::Left)`.
const fn special(code: KeyCode) -> Key {
    Key { code, ctrl: false }
}

/// Ctrl plus a key that is not a character: `ctrl_special(KeyCode::Home)`.
const fn ctrl_special(code: KeyCode) -> Key {
    Key { code, ctrl: true }
}

const fn bind(scope: Scope, keys: &'static [Key], command: Command) -> Binding {
    Binding {
        scope,
        keys,
        command,
    }
}

/// The key table.
pub const BINDINGS: &[Binding] = &[
    // --- The Word layer: works while typing and in Normal mode alike. ---
    bind(Scope::All, &[ctrl('s')], Command::Save),
    bind(Scope::All, &[ctrl('o')], Command::Open),
    bind(Scope::All, &[ctrl('q')], Command::Quit),
    bind(Scope::All, &[ctrl('z')], Command::Undo),
    bind(Scope::All, &[ctrl('y')], Command::Redo),
    bind(Scope::All, &[ctrl('a')], Command::SelectAll),
    bind(Scope::All, &[ctrl('c')], Command::Copy),
    bind(Scope::All, &[ctrl('x')], Command::Cut),
    bind(Scope::All, &[ctrl('v')], Command::Paste),
    bind(Scope::All, &[ctrl('b')], Command::Bold),
    // Only terminals with the kitty keyboard protocol can tell Ctrl+I from
    // Tab. Everywhere else `:italic` does the same.
    bind(Scope::All, &[ctrl('i')], Command::Italic),
    bind(Scope::All, &[ctrl('u')], Command::Underline),
    // The letters Word uses: Left, cEnter, Right, Justify.
    bind(Scope::All, &[ctrl('l')], Command::AlignLeft),
    bind(Scope::All, &[ctrl('e')], Command::AlignCenter),
    bind(Scope::All, &[ctrl('r')], Command::AlignRight),
    bind(Scope::All, &[ctrl('j')], Command::Justify),
    bind(Scope::All, &[special(KeyCode::Left)], Command::Left),
    bind(Scope::All, &[special(KeyCode::Right)], Command::Right),
    bind(Scope::All, &[special(KeyCode::Up)], Command::Up),
    bind(Scope::All, &[special(KeyCode::Down)], Command::Down),
    bind(Scope::All, &[special(KeyCode::Home)], Command::LineStart),
    bind(Scope::All, &[special(KeyCode::End)], Command::LineEnd),
    bind(Scope::All, &[special(KeyCode::PageUp)], Command::PageUp),
    bind(Scope::All, &[special(KeyCode::PageDown)], Command::PageDown),
    bind(
        Scope::All,
        &[ctrl_special(KeyCode::Left)],
        Command::WordBack,
    ),
    bind(
        Scope::All,
        &[ctrl_special(KeyCode::Right)],
        Command::WordForward,
    ),
    bind(
        Scope::All,
        &[ctrl_special(KeyCode::Home)],
        Command::DocumentStart,
    ),
    bind(
        Scope::All,
        &[ctrl_special(KeyCode::End)],
        Command::DocumentEnd,
    ),
    bind(
        Scope::All,
        &[special(KeyCode::Delete)],
        Command::DeleteAfter,
    ),
    // In a table, Tab goes from cell to cell, as in every word processor.
    // (A terminal without the kitty keyboard protocol sends Tab for
    // Ctrl+I as well.)
    bind(Scope::All, &[special(KeyCode::Tab)], Command::NextCell),
    bind(
        Scope::All,
        &[special(KeyCode::BackTab)],
        Command::PreviousCell,
    ),
    bind(Scope::All, &[special(KeyCode::Esc)], Command::NormalMode),
    // The other way of typing Esc that vim users know. Old terminals send
    // Esc itself for it; the kitty keyboard protocol sends it as it is.
    bind(Scope::All, &[ctrl('[')], Command::NormalMode),
    // --- The vim layer, part 1: letters that move. Normal and Visual. ---
    bind(Scope::Letters, &[key('h')], Command::Left),
    bind(Scope::Letters, &[key('l')], Command::Right),
    bind(Scope::Letters, &[key('k')], Command::Up),
    bind(Scope::Letters, &[key('j')], Command::Down),
    bind(Scope::Letters, &[key('0')], Command::LineStart),
    bind(Scope::Letters, &[key('$')], Command::LineEnd),
    bind(Scope::Letters, &[key('w')], Command::WordForward),
    bind(Scope::Letters, &[key('b')], Command::WordBack),
    bind(Scope::Letters, &[key('e')], Command::WordEnd),
    bind(
        Scope::Letters,
        &[key('g'), key('g')],
        Command::DocumentStart,
    ),
    bind(Scope::Letters, &[key('G')], Command::DocumentEnd),
    bind(Scope::Letters, &[key('v')], Command::Visual),
    bind(Scope::Letters, &[key('V')], Command::VisualLines),
    bind(Scope::Letters, &[key(':')], Command::OpenCommandLine),
    // The ribbon from the keyboard. Which letter presses which button is
    // in the tables of `ribbon.rs`, next to the buttons themselves.
    bind(Scope::Letters, &[key(' ')], Command::Menu),
    // Spelling: the key of word processors, in every mode...
    bind(
        Scope::All,
        &[special(KeyCode::F(7))],
        Command::CheckSpelling,
    ),
    // ...and vim's keys.
    bind(
        Scope::Letters,
        &[key(']'), key('s')],
        Command::NextMisspelled,
    ),
    bind(
        Scope::Letters,
        &[key('['), key('s')],
        Command::PreviousMisspelled,
    ),
    bind(Scope::Letters, &[key('z'), key('=')], Command::Suggest),
    bind(Scope::Letters, &[key('z'), key('g')], Command::AddWord),
    // --- The vim layer, part 2: Normal mode only. ---
    bind(Scope::Normal, &[special(KeyCode::Backspace)], Command::Left),
    bind(Scope::Normal, &[key('i')], Command::Insert),
    // Enter on a formula opens it. (Anywhere else it does nothing: in
    // Normal mode nothing is typed.)
    bind(
        Scope::Normal,
        &[special(KeyCode::Enter)],
        Command::EditFormula,
    ),
    bind(Scope::Normal, &[key('a')], Command::Append),
    bind(Scope::Normal, &[key('o')], Command::OpenBelow),
    bind(Scope::Normal, &[key('O')], Command::OpenAbove),
    bind(Scope::Normal, &[key('x')], Command::DeleteChar),
    // Operators: each waits for a movement. `dw` cuts a word, `c$`
    // changes to the end of the line, `yy` copies the paragraph. What a
    // movement means to an operator is in `App::reach`.
    bind(Scope::Normal, &[key('d')], Command::Operator(Operator::Cut)),
    bind(
        Scope::Normal,
        &[key('c')],
        Command::Operator(Operator::Change),
    ),
    bind(
        Scope::Normal,
        &[key('y')],
        Command::Operator(Operator::Copy),
    ),
    bind(Scope::Normal, &[key('D')], Command::CutToLineEnd),
    bind(Scope::Normal, &[key('C')], Command::ChangeToLineEnd),
    bind(Scope::Normal, &[key('Y')], Command::CopyParagraph),
    bind(Scope::Normal, &[key('p')], Command::PasteAfter),
    bind(Scope::Normal, &[key('P')], Command::Paste),
    bind(Scope::Normal, &[key('u')], Command::Undo),
    bind(Scope::Normal, &[key('U')], Command::Redo),
    // --- Visual mode: what to do with the selection. ---
    bind(Scope::Visual, &[key('y')], Command::Copy),
    bind(Scope::Visual, &[key('d')], Command::Cut),
    bind(Scope::Visual, &[key('x')], Command::Cut),
    bind(Scope::Visual, &[key('c')], Command::Change),
    bind(Scope::Visual, &[key('p')], Command::Paste),
    bind(Scope::Visual, &[key('P')], Command::Paste),
    bind(Scope::Visual, &[key('o')], Command::SwapEnds),
    bind(
        Scope::Visual,
        &[special(KeyCode::Backspace)],
        Command::DeleteBefore,
    ),
    // --- Insert mode: everything else you type is text. ---
    bind(
        Scope::Insert,
        &[special(KeyCode::Enter)],
        Command::NewParagraph,
    ),
    bind(
        Scope::Insert,
        &[special(KeyCode::Backspace)],
        Command::DeleteBefore,
    ),
];

/// What the keys typed so far mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// They are exactly the keys of a command.
    Found(Command),
    /// They are the beginning of a longer sequence: wait for more keys.
    Prefix,
    /// They mean nothing in this mode.
    NotFound,
}

/// Looks up a sequence of keys in the table.
pub fn lookup(mode: Mode, keys: &[Key]) -> Lookup {
    let mut is_prefix = false;
    for binding in BINDINGS
        .iter()
        .filter(|binding| binding.scope.includes(mode))
    {
        if binding.keys == keys {
            return Lookup::Found(binding.command);
        }
        if binding.keys.starts_with(keys) {
            is_prefix = true;
        }
    }
    if is_prefix {
        Lookup::Prefix
    } else {
        Lookup::NotFound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [Mode; 3] = [Mode::Normal, Mode::Insert, Mode::Visual];

    /// Whether two rows of the table can apply at the same time.
    fn overlap(a: Scope, b: Scope) -> bool {
        MODES
            .iter()
            .any(|&mode| a.includes(mode) && b.includes(mode))
    }

    #[test]
    fn keys_are_looked_up_by_mode() {
        assert_eq!(
            lookup(Mode::Normal, &[key('h')]),
            Lookup::Found(Command::Left)
        );
        assert_eq!(lookup(Mode::Insert, &[key('h')]), Lookup::NotFound);
        assert_eq!(
            lookup(Mode::Insert, &[ctrl('s')]),
            Lookup::Found(Command::Save)
        );
        assert_eq!(
            lookup(Mode::Normal, &[ctrl('s')]),
            Lookup::Found(Command::Save)
        );
        // The command line reads its own keys; the table has nothing for it.
        assert_eq!(lookup(Mode::Command, &[ctrl('s')]), Lookup::NotFound);
    }

    #[test]
    fn visual_mode_shares_the_movements_and_has_its_own_actions() {
        assert_eq!(
            lookup(Mode::Visual, &[key('w')]),
            Lookup::Found(Command::WordForward)
        );
        assert_eq!(
            lookup(Mode::Visual, &[key('g'), key('g')]),
            Lookup::Found(Command::DocumentStart)
        );
        // The same letter can mean different things in the two modes.
        assert_eq!(
            lookup(Mode::Normal, &[key('x')]),
            Lookup::Found(Command::DeleteChar)
        );
        assert_eq!(
            lookup(Mode::Visual, &[key('x')]),
            Lookup::Found(Command::Cut)
        );
        // In Normal mode `d`, `c` and `y` are operators: they wait for
        // a movement. In Visual mode they act on the selection at once.
        for (letter, operator) in [
            ('d', Operator::Cut),
            ('c', Operator::Change),
            ('y', Operator::Copy),
        ] {
            assert_eq!(
                lookup(Mode::Normal, &[key(letter)]),
                Lookup::Found(Command::Operator(operator))
            );
            assert_eq!(operator.key(), letter);
        }
        assert_eq!(
            lookup(Mode::Visual, &[key('d')]),
            Lookup::Found(Command::Cut)
        );
        assert_eq!(
            lookup(Mode::Normal, &[key('D')]),
            Lookup::Found(Command::CutToLineEnd)
        );
        assert_eq!(lookup(Mode::Insert, &[key('d')]), Lookup::NotFound);
        for mode in [Mode::Normal, Mode::Visual] {
            assert_eq!(
                lookup(mode, &[key('V')]),
                Lookup::Found(Command::VisualLines)
            );
        }
        // The Word layer is the same everywhere.
        for mode in MODES {
            assert_eq!(lookup(mode, &[ctrl('c')]), Lookup::Found(Command::Copy));
            assert_eq!(lookup(mode, &[ctrl('v')]), Lookup::Found(Command::Paste));
        }
    }

    #[test]
    fn shift_selects_only_with_keys_that_are_not_characters() {
        let event = |code, modifiers| KeyEvent::new(code, modifiers);
        assert!(Key::selects(event(KeyCode::Right, KeyModifiers::SHIFT)));
        assert!(Key::selects(event(
            KeyCode::End,
            KeyModifiers::SHIFT | KeyModifiers::CONTROL
        )));
        assert!(!Key::selects(event(KeyCode::Right, KeyModifiers::NONE)));
        assert!(!Key::selects(event(
            KeyCode::Char('G'),
            KeyModifiers::SHIFT
        )));
        // The table sees the same key with or without Shift.
        assert_eq!(
            Key::from_event(event(KeyCode::Right, KeyModifiers::SHIFT)),
            Some(special(KeyCode::Right))
        );
    }

    #[test]
    fn sequences_wait_for_their_last_key() {
        assert_eq!(lookup(Mode::Normal, &[key('g')]), Lookup::Prefix);
        assert_eq!(
            lookup(Mode::Normal, &[key('g'), key('g')]),
            Lookup::Found(Command::DocumentStart)
        );
        assert_eq!(
            lookup(Mode::Normal, &[key('g'), key('x')]),
            Lookup::NotFound
        );
    }

    #[test]
    fn key_presses_are_read_from_terminal_events() {
        let event = |code, modifiers| KeyEvent::new(code, modifiers);
        assert_eq!(
            Key::from_event(event(KeyCode::Char('h'), KeyModifiers::NONE)),
            Some(key('h'))
        );
        // Shift is already part of the character: `G` is not `g`.
        assert_eq!(
            Key::from_event(event(KeyCode::Char('G'), KeyModifiers::SHIFT)),
            Some(key('G'))
        );
        // Ctrl ignores the case of the letter.
        assert_eq!(
            Key::from_event(event(KeyCode::Char('S'), KeyModifiers::CONTROL)),
            Some(ctrl('s'))
        );
        assert_eq!(
            Key::from_event(event(KeyCode::Char('x'), KeyModifiers::ALT)),
            None
        );
        assert_eq!(key('ñ').text(), Some('ñ'));
        assert_eq!(ctrl('s').text(), None);
        assert_eq!(special(KeyCode::Enter).text(), None);
    }

    #[test]
    fn no_key_sequence_is_bound_twice_in_the_same_mode() {
        for (index, a) in BINDINGS.iter().enumerate() {
            for b in &BINDINGS[index + 1..] {
                assert!(
                    !(overlap(a.scope, b.scope) && a.keys == b.keys),
                    "{:?} is bound to both {:?} and {:?}",
                    a.keys,
                    a.command,
                    b.command
                );
            }
        }
    }

    #[test]
    fn no_binding_hides_a_longer_one() {
        // If `g` were a command, `gg` could never be typed.
        for a in BINDINGS {
            for b in BINDINGS {
                let hides = overlap(a.scope, b.scope)
                    && b.keys.len() > a.keys.len()
                    && b.keys.starts_with(a.keys);
                assert!(!hides, "{:?} makes {:?} unreachable", a.keys, b.keys);
            }
        }
    }

    #[test]
    fn insert_mode_keeps_every_character_for_typing() {
        for binding in BINDINGS
            .iter()
            .filter(|binding| binding.scope.includes(Mode::Insert))
        {
            assert!(
                binding.keys.iter().all(|key| key.text().is_none()),
                "{:?} would stop a character from being typed",
                binding.keys
            );
        }
    }
}
