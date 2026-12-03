//! Retro Writer: a word processor for the terminal.
//!
//! Type text on a US Letter sheet, with vim-style modes and the mouse;
//! bold, italic and underline; select, copy, cut and paste; undo and redo;
//! save it as an `.odt` file that any word processor opens, open it again
//! later, and export it as a PDF.
//!
//! The program is split in seven files:
//! - `main.rs` (this one): sets up the terminal and runs the event loop.
//! - `keymap.rs`: the table that says which key runs which command.
//! - `ribbon.rs`: the tables that say which buttons the ribbon has.
//! - `app.rs`: the state of the program and what each command does to it.
//! - `view.rs`: how the state is drawn on screen.
//! - `clipboard.rs`: how text goes to and comes from the system clipboard.
//! - `graphics.rs`: how pictures are handed to a terminal that draws them.
//!
//! What a document is, how it is laid out and how changes are undone lives
//! in the `retro-core` crate; reading and writing documents lives in
//! `retro-odf`, and writing PDF files in `retro-pdf`.

mod app;
mod clipboard;
mod complete;
mod graphics;
mod help;
mod keymap;
mod ribbon;
mod view;

use std::io::{self, Write};

use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::style::Print;
use ratatui::crossterm::terminal::{supports_keyboard_enhancement, window_size};
use ratatui::layout::Rect;

use retro_spell::Speller;

use crate::app::App;
use crate::graphics::{Choice, Terminal, Way};

/// The variable of the environment that says how images are drawn:
/// `auto`, `kitty`, `konsole` or `blocks`, the words `:graphics` takes.
const GRAPHICS_VARIABLE: &str = "RWRITER_GRAPHICS";

const USAGE: &str = "\
Usage: rwriter [FILE]

Opens FILE, an .odt or .fodt document, or starts an empty document.
A FILE that does not exist yet is created when you save with :w.
A name without an extension means the .odt file.

Images are drawn in full in kitty, Ghostty and Konsole, and with blocks
in GNOME Terminal and other terminals.
RWRITER_GRAPHICS=blocks (or kitty, or konsole) in the environment sets
which, whatever the terminal is; so does :graphics while the program runs.";

fn main() -> io::Result<()> {
    // Read the command line before touching the terminal, so that messages
    // like the usage text are printed the ordinary way.
    let file = match std::env::args().nth(1) {
        None => None,
        Some(option) if matches!(option.as_str(), "-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some(option) if matches!(option.as_str(), "-V" | "--version") => {
            println!("rwriter {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(option) if option.starts_with('-') => {
            eprintln!("rwriter: unknown option {option}\n\n{USAGE}");
            std::process::exit(2);
        }
        Some(file) => Some(file),
    };

    let mut app = App::new();
    // Pasting looks at the system clipboard first (see `clipboard.rs`).
    app.read_clipboard = clipboard::read_system;
    // Spelling is checked from the start when the system has dictionaries
    // for Spanish and English. When one is missing, the status bar says
    // which to install.
    app.load_speller = Speller::load_system;
    app.start_spelling();
    // The same program runs in every terminal: it finds out which one
    // this is and draws pictures the best way that one has. They are
    // handed to the terminal to draw when it is one that does (kitty,
    // Ghostty and Konsole), unless the user has said how they want them
    // drawn.
    let said = |name: &str| std::env::var(name).ok();
    app.images.set_terminal(Terminal::found(said));
    app.images.found_way(graphics::way_of_terminal(said));
    let asked = std::env::var(GRAPHICS_VARIABLE).ok();
    if let Some(choice) = asked.as_deref().and_then(Choice::named) {
        app.images.choose(choice);
    }
    // Whatever happens with the file (opened, new, or an error) is told in
    // the status bar, in place of anything said about spelling.
    if let Some(file) = file {
        app.open(&file, false);
    }

    // Switch the terminal to full-screen "raw" mode.
    let mut terminal = ratatui::init();

    // Old terminals send the same thing for Ctrl+I and for Tab, so a program
    // cannot tell them apart. kitty and a few others can be asked to send
    // keys in a newer way (the "kitty keyboard protocol") that keeps them
    // distinct; that is what makes Ctrl+I work for italics. Ask whether this
    // terminal knows it, and switch it on only if it does.
    let enhanced_keys = supports_keyboard_enhancement().unwrap_or(false);
    // From here on, however this function ends, the guard restores the terminal.
    let _guard = TerminalGuard { enhanced_keys };
    if enhanced_keys {
        execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }

    // The terminal's own cursor is only shown while typing on the page
    // (Insert mode). Make it a thin bar, in the ink color so it is visible on
    // the paper whatever the terminal's theme is. `ESC ] 12 ; color BEL` sets
    // the cursor color.
    //
    // "Bracketed paste" asks the terminal to hand over pasted text in one
    // piece, marked as pasted, instead of as if every character were typed.
    let (red, green, blue) = view::INK_RGB;
    execute!(
        io::stdout(),
        EnableMouseCapture,
        EnableBracketedPaste,
        SetCursorStyle::BlinkingBar,
        Print(format!("\x1b]12;#{red:02x}{green:02x}{blue:02x}\x07")),
    )?;

    run(&mut terminal, app)
}

/// Gives the terminal back the way we found it.
///
/// Rust runs `drop` when a value goes out of scope, whether the function
/// returned normally, returned an error, or panicked. Putting the cleanup
/// here means it cannot be skipped.
struct TerminalGuard {
    /// Whether the newer way of sending keys was switched on.
    enhanced_keys: bool,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.enhanced_keys {
            let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        }
        // `ESC ] 112 BEL` resets the cursor color. Errors are ignored: there
        // is nothing useful left to do with them while shutting down.
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            SetCursorStyle::DefaultUserShape,
            Print("\x1b]112\x07"),
        );
        ratatui::restore();
    }
}

/// The event loop: draw the state, wait for one event, update the state, repeat.
fn run(terminal: &mut DefaultTerminal, mut app: App) -> io::Result<()> {
    // The size the screen had the last time it was drawn.
    let mut drawn_at = None;
    while app.running {
        // Work out where each part of the interface is for the current
        // terminal size, so that scrolling and mouse clicks use the same
        // geometry as the drawing. The canvas is where the sheets are.
        let size = terminal.size()?;
        let screen = view::screen(Rect::new(0, 0, size.width, size.height));
        let canvas = screen.canvas;
        app.clamp_scroll(canvas);

        // When the size of the screen changes it is wiped and drawn from
        // nothing: so are the pictures a terminal was told to put on it.
        if drawn_at != Some(size) {
            app.images.forget_placements();
            drawn_at = Some(size);
        }
        // A terminal that draws pictures itself has to have them before
        // it is given the cells they go in.
        app.images.set_cell(cell_pixels());
        app.prepare_pictures(canvas);
        write_out(&app.images.take_output())?;

        // For a terminal that has to be told where each picture goes
        // (Konsole), the cells of the pictures are read back out of the
        // screen before it is written, and told once it is.
        let is_placing = app.images.way() == Way::Placed;
        let mut placements = Vec::new();
        terminal.draw(|frame| {
            view::draw(frame, &app);
            if is_placing {
                placements = graphics::take_placements(frame.buffer_mut());
            }
        })?;
        app.images.place(placements);
        write_out(&app.images.take_output())?;

        // `read` blocks until something happens, so an idle program uses no CPU.
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key, canvas),
            Event::Mouse(mouse) => app.on_mouse(mouse, &screen),
            Event::Paste(text) => app.on_paste(&text, canvas),
            // Anything else (a resize, for example) just causes a redraw.
            _ => {}
        }

        // Text that was just copied or cut goes to the system clipboard
        // too, both ways there are: with the desktop's own tool if there
        // is one, and by asking the terminal, which also works over SSH.
        if let Some(text) = app.take_copied() {
            clipboard::write_system(&text);
            execute!(io::stdout(), Print(clipboard::copy_sequence(&text)))?;
        }
    }

    // The terminal need not keep our pictures once we are gone.
    app.images.forget_all();
    write_out(&app.images.take_output())
}

/// How many pixels one cell of the terminal is, across and down. Zeros
/// if the terminal does not say.
///
/// The system keeps the size of the terminal twice, in cells and in
/// pixels; dividing one by the other gives the cell. Asked every time
/// the screen is drawn, since changing the font size changes it.
fn cell_pixels() -> (u16, u16) {
    match window_size() {
        Ok(size) if size.columns > 0 && size.rows > 0 => {
            (size.width / size.columns, size.height / size.rows)
        }
        _ => (0, 0),
    }
}

/// Writes bytes to the terminal right away, as they are.
fn write_out(bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    let mut terminal = io::stdout().lock();
    terminal.write_all(bytes)?;
    terminal.flush()
}
