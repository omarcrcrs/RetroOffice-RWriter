//! The help: what `:help` shows.
//!
//! As in vim, the help is a text one reads in place of the document and
//! leaves with `:q`: `:help` opens it at the top and `:help tables` at
//! the part about tables. It is one text, written here, with a heading
//! in capitals at the start of each part.

/// The whole help. A line that starts with a capital letter is a heading.
pub const TEXT: &str = r"RETRO WRITER HELP

  :help WORD goes to a part of this help: modes, keys, files, format,
  lists, tables, images, math, spelling, terminals.

MODES
  NORMAL   move and give commands, as in vim       Esc
  INSERT   write; the Ctrl keys still work         i a o I A O
  VISUAL   select                                  v V, or drag the mouse

KEYS IN EVERY MODE, AS IN WORD
  Ctrl+S save       Ctrl+O open       Ctrl+P to PDF     Ctrl+Q quit
  Ctrl+Z undo       Ctrl+Y redo       Ctrl+A select all
  Ctrl+C copy       Ctrl+X cut        Ctrl+V paste
  Ctrl+B bold       Ctrl+I italic     Ctrl+U underline
  Ctrl+L left       Ctrl+E center     Ctrl+R right      Ctrl+J justify
  F7 spelling       Tab and Shift+Tab go from cell to cell in a table
  Arrows, Home, End, PageUp and PageDown move; with Shift they select.

KEYS IN NORMAL MODE, AS IN VIM
  h j k l   w b e   0 $   gg G   { }       move
  i a I A o O                              start writing
  v V                                      select letters, paragraphs
  x   dd   dw   d}   c   y   p P           delete, change, copy, paste
  u   U   .                                undo, redo, repeat
  Enter on a formula                       change it
  ]s [s   z=   zg                          spelling
  Space, then the letter under a button    the ribbon from the keyboard
  :                                        a command

MOUSE
  A click moves the cursor and a drag selects. Two clicks select a
  word and three a paragraph. A right click on a marked word opens
  its corrections. The wheel moves the page.

FILES
  :w   :w NAME   :w!           save, save as, save over what is lost
  :e NAME   :e!                open
  :pdf   :pdf NAME   :pdf!     export to PDF
  :q   :q!   :wq               quit, quit without saving, save and quit
  Tab completes the name of a file. A name with no ending is an .odt.

FORMAT
  :bold   :italic   :underline
  :left   :center   :right   :justify

LISTS
  :bullets   :numbers

TABLES
  :table 3x4                   a table of 3 columns and 4 rows
  :row   :row above   :row del
  :col   :col before   :col del

IMAGES
  :image FILE                  put a PNG or JPEG in, at its own size
  :image FILE 40               40 columns wide
  :image 30                    on its caption: make it 30 columns wide
  :image del                   on its caption: take it away

MATH
  :math x = \frac{a}{b}        put a formula in, written as in LaTeX
  Enter, or two clicks         on a formula: open its text to change it
  :math! x^3                   write this in place of the formula
  :math del                    take the formula away

SPELLING
  F7                           corrections for the marked word
  :spell   :spell es en   :spell off

TERMINALS
  :graphics                    how images are drawn, and in which terminal
  :graphics auto               as the terminal draws them best
  :graphics kitty              in full, as kitty and Ghostty take them
  :graphics konsole            in full, as Konsole takes them
  :graphics blocks             with half blocks, which work everywhere
";

/// How many lines the help has.
pub fn count() -> usize {
    TEXT.lines().count()
}

/// The line of the help where `word` is told about: the heading that
/// starts with it, or else the first line that names the command `:word`,
/// or else the first line with the word in it. Capitals do not matter,
/// and neither does a colon in front.
pub fn topic(word: &str) -> Option<usize> {
    let word = word.trim().trim_start_matches(':').to_lowercase();
    if word.is_empty() {
        return Some(0);
    }
    let lines: Vec<String> = TEXT.lines().map(str::to_lowercase).collect();
    let command = format!(":{word}");
    let heading = lines.iter().position(|line| line.starts_with(&word));
    let named = || {
        lines
            .iter()
            .position(|line| line.split_whitespace().any(|part| part == command))
    };
    let mentioned = || lines.iter().position(|line| line.contains(&word));
    heading.or_else(named).or_else(mentioned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_finds_its_part_of_the_help() {
        let line = |number: usize| TEXT.lines().nth(number).unwrap();
        // A heading, whatever the capitals.
        assert_eq!(line(topic("tables").unwrap()), "TABLES");
        assert_eq!(line(topic("Math").unwrap()), "MATH");
        assert_eq!(
            line(topic("keys").unwrap()),
            "KEYS IN EVERY MODE, AS IN WORD"
        );
        // A command, with its colon or without.
        assert!(line(topic("pdf").unwrap()).contains(":pdf   :pdf NAME"));
        assert!(line(topic(":w").unwrap()).starts_with("  :w   :w NAME"));
        assert!(line(topic("graphics").unwrap()).starts_with("  :graphics  "));
        // A word that is only in the text.
        assert!(line(topic("wheel").unwrap()).contains("The wheel moves the page"));
        // Nothing asked for is the top; a word that is not there, nothing.
        assert_eq!(topic(""), Some(0));
        assert_eq!(topic("   "), Some(0));
        assert_eq!(topic("xyzzy"), None);
    }

    #[test]
    fn the_help_fits_the_narrowest_page_view_and_names_every_command() {
        // The lines are put two columns in, and the page view of a
        // screen of 80 columns is 80 wide.
        for line in TEXT.lines() {
            assert!(line.chars().count() <= 76, "{line:?}");
        }
        assert_eq!(count(), TEXT.lines().count());
        // Every command of the command line is told about.
        for command in [
            "w",
            "e",
            "pdf",
            "q",
            "wq",
            "bold",
            "italic",
            "underline",
            "left",
            "center",
            "right",
            "justify",
            "bullets",
            "numbers",
            "table",
            "row",
            "col",
            "image",
            "math",
            "math!",
            "spell",
            "graphics",
            "help",
        ] {
            let name = format!(":{command}");
            assert!(
                TEXT.split_whitespace().any(|word| word == name),
                "{command}"
            );
        }
    }
}
