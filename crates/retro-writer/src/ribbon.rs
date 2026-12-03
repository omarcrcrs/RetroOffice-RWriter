//! The ribbon: the tabs in the title bar and the strip of buttons under it.
//!
//! This file says what is on the ribbon and where each thing falls for a
//! given width of terminal. It does not draw (see `view.rs`) and it does not
//! act: a button only names the command it runs (see `app.rs`).
//!
//! To add a button, add a row to `FILE`, `HOME` or `INSERT`. Nothing else
//! in the program knows about particular buttons.
//!
//! The ribbon is also the menu of the keyboard: Space lights up a letter
//! for each button, and typing the letter presses it (see `App::on_menu_key`).
//! Where a button has a Ctrl shortcut, its letter is the same one.

use crate::keymap::Command;

/// The name of the program, as written at the left end of the title bar.
pub const PROGRAM: &str = " RETRO WRITER ";

/// The tabs of the ribbon. Each one shows its own buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Opening, saving and leaving.
    File,
    /// What is used while writing: the clipboard, formats, paragraphs.
    #[default]
    Home,
    /// What is put into the text that is not text: tables.
    Insert,
}

impl Tab {
    /// Every tab, in the order they are written in the title bar.
    pub const ALL: [Tab; 3] = [Tab::File, Tab::Home, Tab::Insert];

    /// The tab's name as written in the title bar, a space on each side.
    pub fn title(self) -> &'static str {
        match self {
            Tab::File => " FILE ",
            Tab::Home => " HOME ",
            Tab::Insert => " INSERT ",
        }
    }

    /// The letter that opens the tab from the keyboard, after Space: the
    /// first of its name, or for Insert the `n`, as in Word. Its `i` is
    /// the letter of the Italic button.
    pub fn letter(self) -> char {
        match self {
            Tab::File => 'f',
            Tab::Home => 'h',
            Tab::Insert => 'n',
        }
    }

    /// The tab that a letter opens.
    pub fn with_letter(letter: char) -> Option<Tab> {
        Tab::ALL.into_iter().find(|tab| tab.letter() == letter)
    }

    /// The button of this tab that a letter presses.
    pub fn button_with(self, letter: char) -> Option<&'static Button> {
        self.groups()
            .iter()
            .copied()
            .flatten()
            .find(|button| button.letter == letter)
    }

    /// The first column of the tab's name, counted from the left edge of
    /// the title bar. The names follow the program's name, one space apart.
    pub fn col(self) -> u16 {
        let mut col = cells(PROGRAM) + 1;
        for tab in Tab::ALL {
            if tab == self {
                break;
            }
            col += cells(tab.title()) + 1;
        }
        col
    }

    /// The tab whose name is at a column of the title bar.
    pub fn at(col: u16) -> Option<Tab> {
        Tab::ALL
            .into_iter()
            .find(|tab| (tab.col()..tab.col() + cells(tab.title())).contains(&col))
    }

    /// The groups of buttons the tab shows.
    pub fn groups(self) -> &'static [&'static [Button]] {
        match self {
            Tab::File => FILE,
            Tab::Home => HOME,
            Tab::Insert => INSERT,
        }
    }
}

/// One button of the ribbon.
#[derive(Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    /// A shorter label, for terminals too narrow for the whole one.
    pub short: &'static str,
    /// The letter that presses the button from the keyboard, after Space.
    pub letter: char,
    /// The key that does the same, shown under the label so that the ribbon
    /// teaches the keyboard. `^B` means Ctrl+B. For what has no key, it is
    /// what to type instead.
    pub key: &'static str,
    /// What a click runs.
    pub command: Command,
}

/// A row of the tables below: a button with the same label at any width.
const fn button(label: &'static str, letter: char, key: &'static str, command: Command) -> Button {
    shortened(label, label, letter, key, command)
}

/// A button with a shorter label for narrow terminals.
const fn shortened(
    label: &'static str,
    short: &'static str,
    letter: char,
    key: &'static str,
    command: Command,
) -> Button {
    Button {
        label,
        short,
        letter,
        key,
        command,
    }
}

/// The File tab.
const FILE: &[&[Button]] = &[
    &[
        button("Open", 'o', "^O", Command::Open),
        button("Save", 's', "^S", Command::Save),
        button("Save as", 'a', ":w", Command::SaveAs),
    ],
    &[button("To PDF", 'p', ":pdf", Command::ExportPdf)],
    &[button("Quit", 'q', "^Q", Command::Quit)],
];

/// The Home tab.
const HOME: &[&[Button]] = &[
    &[
        button("Undo", 'z', "^Z", Command::Undo),
        button("Redo", 'y', "^Y", Command::Redo),
    ],
    &[
        button("Cut", 'x', "^X", Command::Cut),
        button("Copy", 'c', "^C", Command::Copy),
        button("Paste", 'v', "^V", Command::Paste),
    ],
    &[
        shortened("Bold", "B", 'b', "^B", Command::Bold),
        shortened("Italic", "I", 'i', "^I", Command::Italic),
        shortened("Underline", "U", 'u', "^U", Command::Underline),
    ],
    &[
        button("Left", 'l', "^L", Command::AlignLeft),
        shortened("Center", "Ctr", 'e', "^E", Command::AlignCenter),
        button("Right", 'r', "^R", Command::AlignRight),
        shortened("Justify", "Just", 'j', "^J", Command::Justify),
    ],
    // Lists have no Ctrl shortcut: while typing they start with `- ` or
    // `1. ` at the beginning of a paragraph, and those same marks are
    // their letters after Space.
    &[
        shortened("Bullets", "•", '-', "-", Command::Bullets),
        shortened("Numbers", "1.", '1', "1.", Command::Numbers),
    ],
];

/// The Insert tab.
///
/// The buttons after Table shape the table the cursor is in. Under each
/// is its command: the keys that rows have in Normal mode (`o`, `dd`) do
/// a little more, since they start typing or fill the clipboard.
const INSERT: &[&[Button]] = &[
    &[
        button("Table", 't', ":table", Command::InsertTable),
        button("Image", 'i', ":image", Command::InsertImage),
        button("Math", 'm', ":math", Command::InsertFormula),
    ],
    &[
        button("Row", 'r', ":row", Command::AddRow),
        shortened("Column", "Col", 'c', ":col", Command::AddColumn),
    ],
    &[
        button("Del row", 'd', ":row del", Command::DeleteRow),
        shortened(
            "Del column",
            "Del col",
            'x',
            ":col del",
            Command::DeleteColumn,
        ),
    ],
];

/// A button and the cells it takes on the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub button: &'static Button,
    /// The label as drawn: the whole one or the short one.
    pub label: &'static str,
    /// The first of the button's columns, counted from the left edge.
    pub col: u16,
    /// How many columns it takes: the label and a space on each side.
    pub width: u16,
}

/// The buttons of a tab laid out for a width of terminal.
#[derive(Debug, PartialEq, Eq)]
pub struct Strip {
    pub buttons: Vec<Placed>,
    /// The columns of the lines drawn between one group and the next.
    pub separators: Vec<u16>,
}

impl Strip {
    /// Lays out the buttons of `tab` in `width` columns: with their whole
    /// labels if they fit, with the short ones if not. Buttons that still
    /// do not fit are left out, so none is ever drawn cut in half.
    pub fn new(tab: Tab, width: u16) -> Self {
        let mut strip = Self::place(tab, false);
        if strip.width() > width {
            strip = Self::place(tab, true);
        }
        strip
            .buttons
            .retain(|placed| placed.col + placed.width <= width);
        let last = strip.buttons.last().map_or(0, |placed| placed.col);
        strip.separators.retain(|&col| col < last);
        strip
    }

    /// Every button of the tab, one after another from column 1, however
    /// wide that turns out.
    fn place(tab: Tab, short: bool) -> Self {
        let mut strip = Self {
            buttons: Vec::new(),
            separators: Vec::new(),
        };
        // One empty column before the first button.
        let mut col = 1;
        for (index, group) in tab.groups().iter().enumerate() {
            if index > 0 {
                strip.separators.push(col);
                col += 1;
            }
            for button in *group {
                let label = if short { button.short } else { button.label };
                let width = cells(label) + 2;
                strip.buttons.push(Placed {
                    button,
                    label,
                    col,
                    width,
                });
                col += width;
            }
        }
        strip
    }

    /// The columns used, from the left edge to the end of the last button.
    fn width(&self) -> u16 {
        self.buttons
            .last()
            .map_or(0, |placed| placed.col + placed.width)
    }

    /// The button drawn at a column, if there is one.
    pub fn button_at(&self, col: u16) -> Option<&Placed> {
        self.buttons
            .iter()
            .find(|placed| (placed.col..placed.col + placed.width).contains(&col))
    }
}

/// How many cells a label takes. Every character on the ribbon is one cell
/// wide, and the labels are a handful of characters long.
fn cells(text: &str) -> u16 {
    text.chars().count() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strip as it would be drawn: labels with a space on each side,
    /// `│` between groups.
    fn drawn(strip: &Strip) -> String {
        let mut row = String::new();
        let pad = |row: &mut String, col: u16| {
            while row.chars().count() < usize::from(col) {
                row.push(' ');
            }
        };
        let mut separators = strip.separators.iter().peekable();
        for placed in &strip.buttons {
            if let Some(&col) = separators.next_if(|&&col| col < placed.col) {
                pad(&mut row, col);
                row.push('│');
            }
            pad(&mut row, placed.col);
            row.push_str(&format!(" {} ", placed.label));
        }
        row
    }

    #[test]
    fn the_tabs_follow_the_name_of_the_program() {
        // " RETRO WRITER " takes columns 0 to 13; one space; then the tabs.
        assert_eq!(Tab::File.col(), 15);
        assert_eq!(Tab::Home.col(), 22);
        assert_eq!(Tab::at(14), None);
        assert_eq!(Tab::at(15), Some(Tab::File));
        assert_eq!(Tab::at(20), Some(Tab::File));
        assert_eq!(Tab::at(21), None);
        assert_eq!(Tab::at(22), Some(Tab::Home));
        assert_eq!(Tab::at(27), Some(Tab::Home));
        assert_eq!(Tab::at(28), None);
        assert_eq!(Tab::at(0), None);
    }

    #[test]
    fn a_wide_terminal_shows_the_whole_labels() {
        assert_eq!(
            drawn(&Strip::new(Tab::Home, 120)),
            "  Undo  Redo │ Cut  Copy  Paste │ Bold  Italic  Underline │ Left  \
             Center  Right  Justify │ Bullets  Numbers "
        );
        assert_eq!(
            drawn(&Strip::new(Tab::File, 120)),
            "  Open  Save  Save as │ To PDF │ Quit "
        );
        // 108 columns is exactly what the Home tab needs.
        assert_eq!(Strip::new(Tab::Home, 108), Strip::new(Tab::Home, 120));
    }

    #[test]
    fn a_narrower_terminal_shows_the_short_labels() {
        let strip = Strip::new(Tab::Home, 107);
        assert_eq!(
            drawn(&strip),
            "  Undo  Redo │ Cut  Copy  Paste │ B  I  U │ Left  Ctr  Right  Just │ •  1. "
        );
        // The same buttons, each still running its own command.
        let commands = |strip: &Strip| -> Vec<Command> {
            strip
                .buttons
                .iter()
                .map(|placed| placed.button.command)
                .collect()
        };
        assert_eq!(commands(&strip), commands(&Strip::new(Tab::Home, 120)));
        // All of it fits in the 80 columns of a classic terminal.
        assert_eq!(strip, Strip::new(Tab::Home, 80));
    }

    #[test]
    fn buttons_that_do_not_fit_are_left_out_whole() {
        let strip = Strip::new(Tab::Home, 42);
        assert_eq!(drawn(&strip), "  Undo  Redo │ Cut  Copy  Paste │ B  I  U ");
        assert_eq!(
            drawn(&Strip::new(Tab::Home, 41)),
            "  Undo  Redo │ Cut  Copy  Paste │ B  I "
        );
        // No line is left hanging after the last button.
        assert_eq!(
            drawn(&Strip::new(Tab::Home, 33)),
            "  Undo  Redo │ Cut  Copy  Paste "
        );
        assert_eq!(Strip::new(Tab::Home, 33).separators, [13]);
        assert_eq!(drawn(&Strip::new(Tab::Home, 13)), "  Undo  Redo ");
        assert_eq!(drawn(&Strip::new(Tab::Home, 12)), "  Undo ");
        assert!(Strip::new(Tab::Home, 6).buttons.is_empty());
        assert!(Strip::new(Tab::Home, 0).buttons.is_empty());
    }

    #[test]
    fn a_column_finds_the_button_drawn_there() {
        let strip = Strip::new(Tab::Home, 120);
        let label = |col: u16| strip.button_at(col).map(|placed| placed.label);
        // Column 0 is empty; " Undo " takes 1 to 6 and " Redo " 7 to 12.
        assert_eq!(label(0), None);
        assert_eq!(label(1), Some("Undo"));
        assert_eq!(label(6), Some("Undo"));
        assert_eq!(label(7), Some("Redo"));
        // The line between two groups is not a button.
        assert_eq!(label(13), None);
        assert_eq!(label(14), Some("Cut"));
        assert_eq!(label(107), Some("Numbers"));
        assert_eq!(label(108), None);
    }

    #[test]
    fn every_button_and_tab_has_a_letter_of_its_own() {
        for tab in Tab::ALL {
            assert_eq!(Tab::with_letter(tab.letter()), Some(tab));
            // The letter is in the name, where it is underlined.
            assert!(tab.title().to_ascii_lowercase().contains(tab.letter()));
            let mut seen = Vec::new();
            for button in tab.groups().iter().copied().flatten() {
                let letter = button.letter;
                // Lowercase, so that Caps Lock and Shift make no difference.
                assert_eq!(letter, letter.to_ascii_lowercase(), "{}", button.label);
                assert!(!seen.contains(&letter), "{} repeats {letter}", button.label);
                // No button is hidden behind the letter of a tab.
                assert_eq!(Tab::with_letter(letter), None, "{}", button.label);
                assert_eq!(tab.button_with(letter), Some(button));
                // Where there is a Ctrl shortcut, the letter is the same.
                if let Some(shortcut) = button.key.strip_prefix('^') {
                    assert_eq!(shortcut.to_ascii_lowercase(), letter.to_string());
                }
                seen.push(letter);
            }
        }
        assert_eq!(
            Tab::Home.button_with('b').map(|button| button.label),
            Some("Bold")
        );
        assert_eq!(Tab::File.button_with('b'), None);
        assert_eq!(Tab::with_letter('b'), None);
    }

    #[test]
    fn every_button_has_a_key_to_show_and_no_two_run_the_same_command() {
        let mut seen = Vec::new();
        for tab in Tab::ALL {
            for button in tab.groups().iter().flat_map(|group| group.iter()) {
                assert!(!button.label.is_empty() && !button.short.is_empty());
                assert!(!button.key.is_empty(), "{}", button.label);
                // The key fits under the short label with its two spaces.
                assert!(
                    button.key.chars().count() <= button.short.chars().count() + 2,
                    "{}",
                    button.label
                );
                assert!(!seen.contains(&button.command), "{}", button.label);
                seen.push(button.command);
            }
        }
    }
}
