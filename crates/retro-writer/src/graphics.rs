//! Pictures in real pixels, for the terminals that can draw them.
//!
//! A terminal draws characters, and `view.rs` draws a picture with them:
//! two colors to a cell (see `retro_picture::Preview`). kitty can do
//! better. A program may hand it a picture, pixel by pixel, and say in
//! which cells to show it: the "kitty graphics protocol". This file is
//! our side of it. Ghostty takes pictures the same way; which terminal
//! the program runs in is found out here too (see `Terminal`). Konsole
//! has the first part and not the second: what is done for it is told
//! further down, under "Placing".
//!
//! It is done in two parts, both made of ordinary bytes written to the
//! terminal like any text:
//!
//! 1. **Sending the picture.** `ESC _ G keys ; data ESC \` is a message
//!    to the terminal that it does not show. The keys say what the data
//!    is: `f=24` three bytes to a pixel, `s` and `v` its width and height
//!    in pixels, `o=z` that it was made smaller the way zip files are,
//!    `i` a number we choose to name the picture by. The data is written
//!    in base64, in pieces of at most 4096 characters; `m=1` says another
//!    piece follows and `m=0` that this one is the last.
//!
//! 2. **Saying where it goes.** Along with the picture goes `U=1`, "I
//!    will mark the cells myself", and `c` and `r`, how many columns and
//!    rows of cells it covers. Then every cell of the picture is written
//!    as one special character, U+10EEEE, that no alphabet uses, with two
//!    marks over it, of the kind an accent is: the first says which row
//!    of the picture the cell shows and the second which column. The
//!    color of the character is the number of the picture. kitty draws
//!    that part of the picture in place of the character.
//!
//! The second part is what makes this fit the rest of the program. The
//! cells of a picture are still just characters with a color: they go
//! through the same drawing as everything else, scroll with the page,
//! and whatever is drawn over some of them (a menu, the corrections of a
//! word) simply covers that part of the picture.
//!
//! What is sent is not the file of the picture but the picture as it
//! looks in its room on the page, at exactly the pixels its cells have on
//! screen, so that kitty has nothing to stretch (see
//! `retro_picture::Raster`). A cell of 10 by 20 pixels and a picture 50
//! cells across and 16 rows down make 500 by 320 pixels.
//!
//! Pictures are sent when they first come into view, not when the
//! document is opened, and each only once. The terminal keeps them, so
//! this program keeps count of how much it has handed over and takes
//! back the ones not seen for longest when it is a lot.
//!
//! The protocol is described at
//! <https://sw.kovidgoyal.net/kitty/graphics-protocol/>; the part used
//! here is the one called "Unicode placeholders".
//!
//! # Placing
//!
//! Konsole takes pictures the same way (part 1) but does not know the
//! special character (part 2). It has what the protocol had first: after
//! the picture is sent, a second message, `a=p`, says "put it where the
//! cursor is", with `x`, `y`, `w` and `h` for the piece of the picture
//! wanted, in pixels, and `c` and `r` for the columns and rows of cells
//! to fill with it. What is put there stays until it is taken away, on
//! top of whatever the cells hold.
//!
//! So that the rest of the program need not know, the screen is drawn
//! as for kitty, special characters and all, and before it is written
//! to the terminal `take_placements` reads those characters back out of
//! it: it leaves blanks in their cells and gathers them into
//! rectangles, each a piece of one picture. A picture that is whole on
//! screen is one rectangle; one cut by the edge of the page view is a
//! smaller one; one with a menu drawn over it is the two, three or four
//! around the menu. `Images::place` then tells the terminal, but only
//! when the rectangles are not the ones it was told the last time.

use std::collections::HashMap;
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use retro_core::picture::{Picture, PictureData, PictureId};
use retro_picture::{Raster, Rgb};

use crate::clipboard::base64;

/// The character that stands for one cell of a picture.
const PLACEHOLDER: char = '\u{10EEEE}';

/// The marks that say a number, over the placeholder: the first one is
/// 0, the next 1, and so on. The protocol fixes which they are (its list
/// has 297; a picture here is never more than 255 cells either way).
#[rustfmt::skip]
const MARKS: [char; 256] = [
    '\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}', '\u{0312}', '\u{033D}', '\u{033E}', '\u{033F}',
    '\u{0346}', '\u{034A}', '\u{034B}', '\u{034C}', '\u{0350}', '\u{0351}', '\u{0352}', '\u{0357}',
    '\u{035B}', '\u{0363}', '\u{0364}', '\u{0365}', '\u{0366}', '\u{0367}', '\u{0368}', '\u{0369}',
    '\u{036A}', '\u{036B}', '\u{036C}', '\u{036D}', '\u{036E}', '\u{036F}', '\u{0483}', '\u{0484}',
    '\u{0485}', '\u{0486}', '\u{0487}', '\u{0592}', '\u{0593}', '\u{0594}', '\u{0595}', '\u{0597}',
    '\u{0598}', '\u{0599}', '\u{059C}', '\u{059D}', '\u{059E}', '\u{059F}', '\u{05A0}', '\u{05A1}',
    '\u{05A8}', '\u{05A9}', '\u{05AB}', '\u{05AC}', '\u{05AF}', '\u{05C4}', '\u{0610}', '\u{0611}',
    '\u{0612}', '\u{0613}', '\u{0614}', '\u{0615}', '\u{0616}', '\u{0617}', '\u{0657}', '\u{0658}',
    '\u{0659}', '\u{065A}', '\u{065B}', '\u{065D}', '\u{065E}', '\u{06D6}', '\u{06D7}', '\u{06D8}',
    '\u{06D9}', '\u{06DA}', '\u{06DB}', '\u{06DC}', '\u{06DF}', '\u{06E0}', '\u{06E1}', '\u{06E2}',
    '\u{06E4}', '\u{06E7}', '\u{06E8}', '\u{06EB}', '\u{06EC}', '\u{0730}', '\u{0732}', '\u{0733}',
    '\u{0735}', '\u{0736}', '\u{073A}', '\u{073D}', '\u{073F}', '\u{0740}', '\u{0741}', '\u{0743}',
    '\u{0745}', '\u{0747}', '\u{0749}', '\u{074A}', '\u{07EB}', '\u{07EC}', '\u{07ED}', '\u{07EE}',
    '\u{07EF}', '\u{07F0}', '\u{07F1}', '\u{07F3}', '\u{0816}', '\u{0817}', '\u{0818}', '\u{0819}',
    '\u{081B}', '\u{081C}', '\u{081D}', '\u{081E}', '\u{081F}', '\u{0820}', '\u{0821}', '\u{0822}',
    '\u{0823}', '\u{0825}', '\u{0826}', '\u{0827}', '\u{0829}', '\u{082A}', '\u{082B}', '\u{082C}',
    '\u{082D}', '\u{0951}', '\u{0953}', '\u{0954}', '\u{0F82}', '\u{0F83}', '\u{0F86}', '\u{0F87}',
    '\u{135D}', '\u{135E}', '\u{135F}', '\u{17DD}', '\u{193A}', '\u{1A17}', '\u{1A75}', '\u{1A76}',
    '\u{1A77}', '\u{1A78}', '\u{1A79}', '\u{1A7A}', '\u{1A7B}', '\u{1A7C}', '\u{1B6B}', '\u{1B6D}',
    '\u{1B6E}', '\u{1B6F}', '\u{1B70}', '\u{1B71}', '\u{1B72}', '\u{1B73}', '\u{1CD0}', '\u{1CD1}',
    '\u{1CD2}', '\u{1CDA}', '\u{1CDB}', '\u{1CE0}', '\u{1DC0}', '\u{1DC1}', '\u{1DC3}', '\u{1DC4}',
    '\u{1DC5}', '\u{1DC6}', '\u{1DC7}', '\u{1DC8}', '\u{1DC9}', '\u{1DCB}', '\u{1DCC}', '\u{1DD1}',
    '\u{1DD2}', '\u{1DD3}', '\u{1DD4}', '\u{1DD5}', '\u{1DD6}', '\u{1DD7}', '\u{1DD8}', '\u{1DD9}',
    '\u{1DDA}', '\u{1DDB}', '\u{1DDC}', '\u{1DDD}', '\u{1DDE}', '\u{1DDF}', '\u{1DE0}', '\u{1DE1}',
    '\u{1DE2}', '\u{1DE3}', '\u{1DE4}', '\u{1DE5}', '\u{1DE6}', '\u{1DFE}', '\u{20D0}', '\u{20D1}',
    '\u{20D4}', '\u{20D5}', '\u{20D6}', '\u{20D7}', '\u{20DB}', '\u{20DC}', '\u{20E1}', '\u{20E7}',
    '\u{20E9}', '\u{20F0}', '\u{2CEF}', '\u{2CF0}', '\u{2CF1}', '\u{2DE0}', '\u{2DE1}', '\u{2DE2}',
    '\u{2DE3}', '\u{2DE4}', '\u{2DE5}', '\u{2DE6}', '\u{2DE7}', '\u{2DE8}', '\u{2DE9}', '\u{2DEA}',
    '\u{2DEB}', '\u{2DEC}', '\u{2DED}', '\u{2DEE}', '\u{2DEF}', '\u{2DF0}', '\u{2DF1}', '\u{2DF2}',
    '\u{2DF3}', '\u{2DF4}', '\u{2DF5}', '\u{2DF6}', '\u{2DF7}', '\u{2DF8}', '\u{2DF9}', '\u{2DFA}',
    '\u{2DFB}', '\u{2DFC}', '\u{2DFD}', '\u{2DFE}', '\u{2DFF}', '\u{A66F}', '\u{A67C}', '\u{A67D}',
    '\u{A6F0}', '\u{A6F1}', '\u{A8E0}', '\u{A8E1}', '\u{A8E2}', '\u{A8E3}', '\u{A8E4}', '\u{A8E5}',
];

/// The most characters of data in one message to the terminal.
const LARGEST_PIECE: usize = 4096;

/// The size of a cell in pixels taken when the terminal does not say
/// it. The terminal fits what it is sent to the cells anyway.
const USUAL_CELL: (u16, u16) = (10, 20);

/// The largest cell believed, in pixels.
const LARGEST_CELL: (u16, u16) = (64, 128);

/// The most pixels of one picture sent. A larger room gets a picture of
/// the same shape with fewer, which the terminal makes larger.
const MOST_PIXELS: u64 = 8_000_000;

/// How many bytes of pixels the terminal is left holding before the
/// pictures not seen for longest are taken back. kitty itself starts
/// dropping pictures on its own at 320 MB.
const MOST_HELD: usize = 96 * 1024 * 1024;

/// The largest number a picture can be named by: what fits in a color.
const LAST_NUMBER: u32 = 0xFF_FFFF;

/// What draws the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// Real pixels where the terminal is known to draw them, and blocks
    /// everywhere else.
    #[default]
    Auto,
    /// Real pixels, the way kitty takes them.
    Kitty,
    /// Real pixels, the way Konsole takes them.
    Konsole,
    /// Half blocks, two colors to a cell: every terminal draws them.
    Blocks,
}

/// How a picture gets to the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// The terminal draws it in the cells written with its marks: kitty
    /// and Ghostty.
    Cells,
    /// The terminal puts it over the cells this program names: Konsole.
    Placed,
    /// Drawn with half blocks.
    #[default]
    Blocks,
}

impl Choice {
    /// The choice a word names, as typed after `:graphics`.
    pub fn named(word: &str) -> Option<Self> {
        match word {
            "auto" => Some(Self::Auto),
            "kitty" => Some(Self::Kitty),
            "konsole" => Some(Self::Konsole),
            "blocks" => Some(Self::Blocks),
            _ => None,
        }
    }
}

/// The terminals this program knows by name: the ones it is tried in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Terminal {
    Kitty,
    Ghostty,
    Konsole,
    /// GNOME Terminal.
    Gnome,
    /// Any other: nothing is known about it.
    #[default]
    Other,
}

impl Terminal {
    /// The terminal the program runs in, going by what the terminal says
    /// about itself in the environment (`variable` looks a name up there).
    ///
    /// kitty and Ghostty put their name in `TERM`, and that is looked at
    /// first: a terminal started from the console of another inherits
    /// the variables of the other, but sets `TERM` itself. Konsole and
    /// GNOME Terminal call themselves `xterm-256color`, as many do, and
    /// are known by a variable of their own; so are kitty and Ghostty
    /// when they have been told to use another name. With the variables
    /// of both Konsole and GNOME Terminal, one was started from the
    /// other and there is no telling which this is: it is taken for
    /// neither, and gets what works everywhere.
    pub fn found(variable: impl Fn(&str) -> Option<String>) -> Self {
        let is_set = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
        let name = variable("TERM").unwrap_or_default();
        let (konsole, gnome) = (is_set("KONSOLE_VERSION"), is_set("GNOME_TERMINAL_SCREEN"));
        if name.contains("kitty") {
            Self::Kitty
        } else if name.contains("ghostty") {
            Self::Ghostty
        } else if konsole && gnome {
            Self::Other
        } else if konsole {
            Self::Konsole
        } else if gnome {
            Self::Gnome
        } else if is_set("KITTY_WINDOW_ID") {
            Self::Kitty
        } else if variable("TERM_PROGRAM").is_some_and(|program| program == "ghostty")
            || is_set("GHOSTTY_RESOURCES_DIR")
        {
            Self::Ghostty
        } else {
            Self::Other
        }
    }

    /// Its name, as its makers write it; `None` for one that is not
    /// known.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Kitty => Some("kitty"),
            Self::Ghostty => Some("Ghostty"),
            Self::Konsole => Some("Konsole"),
            Self::Gnome => Some("GNOME Terminal"),
            Self::Other => None,
        }
    }

    /// The way it takes pictures: kitty, whose protocol it is, and
    /// Ghostty, which has all of it, draw them in cells written with
    /// their marks. Konsole has the protocol without the marks, and puts
    /// pictures where it is told. GNOME Terminal has no way to be handed
    /// a picture at all.
    pub fn way(self) -> Way {
        match self {
            Self::Kitty | Self::Ghostty => Way::Cells,
            Self::Konsole => Way::Placed,
            Self::Gnome | Self::Other => Way::Blocks,
        }
    }
}

/// The first Konsole that takes pictures, as it writes its version in
/// `KONSOLE_VERSION`: 22.04.
const FIRST_KONSOLE: u32 = 220_400;

/// The way the terminal the program runs in is known to take pictures
/// (see `Terminal::way`), going by what the terminal says about itself
/// in the environment.
///
/// Inside tmux the messages would not get through, and with `NO_COLOR`
/// set no colors are written, which the cells of a picture need. A
/// Konsole from before it had the protocol gets blocks.
pub fn way_of_terminal(variable: impl Fn(&str) -> Option<String>) -> Way {
    let is_set = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
    let name = variable("TERM").unwrap_or_default();
    if is_set("NO_COLOR") || is_set("TMUX") || name.starts_with("tmux") {
        return Way::Blocks;
    }
    let terminal = Terminal::found(&variable);
    if terminal == Terminal::Konsole {
        let version = variable("KONSOLE_VERSION").and_then(|version| version.parse().ok());
        if !version.is_some_and(|version: u32| version >= FIRST_KONSOLE) {
            return Way::Blocks;
        }
    }
    terminal.way()
}

/// The text of one cell of a picture: the placeholder with the marks of
/// its row and of its column, both counted from 0.
pub fn cell(row: u8, col: u8) -> String {
    // In range: the list has a mark for every number a `u8` can be.
    let (row, col) = (MARKS[usize::from(row)], MARKS[usize::from(col)]);
    String::from_iter([PLACEHOLDER, row, col])
}

/// The color the cells of a picture are written in: its number, as red,
/// green and blue.
pub fn color_of(number: u32) -> Rgb {
    let [_, red, green, blue] = number.to_be_bytes();
    [red, green, blue]
}

/// The messages that hand a picture to the terminal. For cells, it is
/// to be shown in `cols` by `rows` of them, wherever they are written;
/// to be placed, it is only kept, until it is said where it goes.
fn sending(number: u32, raster: &Raster, cols: u8, rows: u8, way: Way) -> Vec<u8> {
    // Made smaller if it can be; as it is otherwise.
    let (data, packing) = match packed(raster.bytes()) {
        Some(data) => (data, ",o=z"),
        None => (raster.bytes().to_vec(), ""),
    };
    let text = base64(&data);
    let (width, height) = (raster.width(), raster.height());
    // `a=T` is "take this picture and show it", and `a=t` only "take
    // it"; `q=2`, "and do not answer", since an answer would arrive as
    // if it had been typed.
    let about = if way == Way::Placed {
        format!("a=t,q=2,f=24{packing},i={number},s={width},v={height},")
    } else {
        format!("a=T,U=1,q=2,f=24{packing},i={number},s={width},v={height},c={cols},r={rows},")
    };

    let mut bytes = Vec::with_capacity(text.len() + text.len() / LARGEST_PIECE * 12 + 128);
    let mut pieces = text.as_bytes().chunks(LARGEST_PIECE).peekable();
    let mut is_first = true;
    while let Some(piece) = pieces.next() {
        bytes.extend_from_slice(b"\x1b_G");
        if is_first {
            bytes.extend_from_slice(about.as_bytes());
            is_first = false;
        }
        let more = if pieces.peek().is_some() {
            "m=1;"
        } else {
            "m=0;"
        };
        bytes.extend_from_slice(more.as_bytes());
        bytes.extend_from_slice(piece);
        bytes.extend_from_slice(b"\x1b\\");
    }
    bytes
}

/// The message that takes a picture back: the terminal forgets it and
/// frees the memory it took.
///
/// Konsole takes away what was placed but keeps the picture itself, so
/// one that was sent to be placed is first sent again as a single black
/// pixel (`AAAA` is three zeros in base64): that is all it keeps.
fn taking_back(number: u32, way: Way) -> Vec<u8> {
    let small = if way == Way::Placed {
        format!("\x1b_Ga=t,q=2,f=24,i={number},s=1,v=1;AAAA\x1b\\")
    } else {
        String::new()
    };
    format!("{small}\x1b_Ga=d,d=I,i={number},q=2\x1b\\").into_bytes()
}

/// A piece of a picture for the terminal to put on screen: which
/// picture, the cell of the screen its top left corner goes in, how many
/// cells it takes, and which cell of the picture is the first of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub number: u32,
    pub x: u16,
    pub y: u16,
    pub cols: u16,
    pub rows: u16,
    pub from_col: u8,
    pub from_row: u8,
}

/// Reads the cells of pictures back out of a screen that is about to be
/// written to the terminal: they are left blank, and what they said is
/// returned as the rectangles the terminal is to put the pictures in,
/// from the top of the screen down.
pub fn take_placements(buffer: &mut Buffer) -> Vec<Placement> {
    let area = *buffer.area();
    let mut found: Vec<Placement> = Vec::new();
    for y in area.top()..area.bottom() {
        // The stretch of one picture being read along this row.
        let mut run: Option<Placement> = None;
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            let part = part_in(cell.symbol(), cell.fg);
            if part.is_some() {
                cell.set_symbol(" ");
            }
            match (run.as_mut(), part) {
                (Some(run), Some((number, row, col)))
                    if run.number == number
                        && run.from_row == row
                        && u16::from(run.from_col) + run.cols == u16::from(col) =>
                {
                    run.cols += 1;
                }
                _ => {
                    if let Some(done) = run.take() {
                        join(&mut found, done);
                    }
                    run = part.map(|(number, from_row, from_col)| Placement {
                        number,
                        x,
                        y,
                        cols: 1,
                        rows: 1,
                        from_col,
                        from_row,
                    });
                }
            }
        }
        if let Some(done) = run.take() {
            join(&mut found, done);
        }
    }
    found
}

/// Adds a stretch of one row to the rectangle right above it, if there
/// is one of the same picture and the same width that it continues;
/// otherwise it starts a rectangle.
fn join(found: &mut Vec<Placement>, run: Placement) {
    let above = found.iter_mut().find(|above| {
        above.number == run.number
            && above.x == run.x
            && above.cols == run.cols
            && above.from_col == run.from_col
            && above.y + above.rows == run.y
            && u16::from(above.from_row) + above.rows == u16::from(run.from_row)
    });
    match above {
        Some(above) => above.rows += 1,
        None => found.push(run),
    }
}

/// What a cell of the screen says if it is one of a picture: the number
/// of the picture, and the row and the column of it the cell shows.
fn part_in(symbol: &str, ink: Color) -> Option<(u32, u8, u8)> {
    let mut letters = symbol.chars();
    if letters.next() != Some(PLACEHOLDER) {
        return None;
    }
    let mut mark = || {
        let mark = letters.next()?;
        let number = MARKS.iter().position(|&known| known == mark)?;
        u8::try_from(number).ok()
    };
    let (row, col) = (mark()?, mark()?);
    let Color::Rgb(red, green, blue) = ink else {
        return None;
    };
    Some((u32::from_be_bytes([0, red, green, blue]), row, col))
}

/// Bytes made smaller the way zip files are (the "zlib" kind). `None` if
/// that fails, which writing to memory does not.
fn packed(bytes: &[u8]) -> Option<Vec<u8>> {
    // The fastest setting: these bytes travel a hand's width, from this
    // program to the terminal, so time matters more than size.
    let mut packer = ZlibEncoder::new(Vec::new(), Compression::fast());
    packer.write_all(bytes).ok()?;
    packer.finish().ok()
}

/// A picture as the terminal holds it: which one, the cells it takes,
/// and whether it is the tinted one shown while it is selected.
type Shown = (PictureId, u8, u8, bool);

/// A picture that was handed to the terminal.
#[derive(Debug, Clone, Copy)]
struct Sent {
    /// The number the terminal knows it by.
    number: u32,
    /// How many bytes of pixels it is.
    bytes: usize,
    /// Its width and its height, in pixels.
    pixels: (u32, u32),
    /// The last time it was on screen (see `Images::now`).
    seen: u64,
}

/// The pictures the terminal has been handed, and what is waiting to be
/// written to it.
///
/// Before every drawing of the screen the program says which pictures
/// are in view (`begin`, `show` for each, `end`), writes to the terminal
/// what that left waiting (`take_output`), and then draws: by then the
/// terminal has every picture whose cells it is about to be given.
#[derive(Debug)]
pub struct Images {
    choice: Choice,
    /// The terminal the program runs in, for what the user is told.
    terminal: Terminal,
    /// The way the terminal is known to take pictures.
    found: Way,
    /// The way the pictures the terminal holds were handed to it.
    sent_as: Way,
    /// What the terminal was last told to put on screen (see
    /// `Placement`), for the way that needs telling.
    placed: Vec<Placement>,
    /// The size of a cell of the terminal, in pixels.
    cell: (u16, u16),
    /// Every picture handed over and not taken back. `None` for one
    /// that could not be read, so that it is not tried again and again.
    sent: HashMap<Shown, Option<Sent>>,
    /// The number the next picture gets.
    next_number: u32,
    /// Counts the drawings of the screen.
    now: u64,
    /// Bytes for the terminal that have not been written yet.
    waiting: Vec<u8>,
    /// See `MOST_HELD`.
    most_held: usize,
}

impl Default for Images {
    fn default() -> Self {
        Self::new()
    }
}

impl Images {
    /// Nothing sent, and blocks until a terminal that draws pictures is
    /// found or the user asks for them.
    pub fn new() -> Self {
        Self {
            choice: Choice::Auto,
            terminal: Terminal::Other,
            found: Way::Blocks,
            sent_as: Way::Blocks,
            placed: Vec::new(),
            cell: USUAL_CELL,
            sent: HashMap::new(),
            next_number: 1,
            now: 0,
            waiting: Vec::new(),
            most_held: MOST_HELD,
        }
    }

    /// Says which terminal the program runs in.
    pub fn set_terminal(&mut self, terminal: Terminal) {
        self.terminal = terminal;
    }

    /// The terminal the program runs in.
    pub fn terminal(&self) -> Terminal {
        self.terminal
    }

    /// Says whether the terminal is known to draw pictures in cells
    /// written with their marks, as kitty does.
    #[cfg(test)]
    pub fn found(&mut self, is_drawn_by_terminal: bool) {
        self.found_way(if is_drawn_by_terminal {
            Way::Cells
        } else {
            Way::Blocks
        });
    }

    /// Says the way the terminal is known to take pictures.
    pub fn found_way(&mut self, way: Way) {
        self.found = way;
        self.settle();
    }

    /// Changes what draws the pictures.
    pub fn choose(&mut self, choice: Choice) {
        self.choice = choice;
        self.settle();
    }

    /// What was chosen to draw the pictures.
    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// How pictures get to the screen.
    pub fn way(&self) -> Way {
        match self.choice {
            Choice::Auto => self.found,
            Choice::Kitty => Way::Cells,
            Choice::Konsole => Way::Placed,
            Choice::Blocks => Way::Blocks,
        }
    }

    /// Whether pictures are handed to the terminal to draw.
    pub fn is_on(&self) -> bool {
        self.way() != Way::Blocks
    }

    /// Once pictures are no longer handed over, or are handed over
    /// another way, the terminal need not keep the ones it has.
    fn settle(&mut self) {
        let way = self.way();
        if way != self.sent_as {
            self.forget_all();
            self.sent_as = way;
        }
    }

    /// Says how many pixels a cell of the terminal is, across and down;
    /// zeros if the terminal does not tell. Pictures sent for cells of
    /// another size are taken back, to be sent again at this one.
    pub fn set_cell(&mut self, pixels: (u16, u16)) {
        let cell = match pixels {
            (0, _) | (_, 0) => USUAL_CELL,
            (across, down) => (across.min(LARGEST_CELL.0), down.min(LARGEST_CELL.1)),
        };
        if cell != self.cell {
            self.cell = cell;
            self.forget_all();
        }
    }

    /// Starts telling which pictures are in view.
    pub fn begin(&mut self) {
        self.now += 1;
    }

    /// A picture is in view: hands it to the terminal unless it has it.
    /// `tint` is the color a selected picture is tinted with; `paper`
    /// and `mat` are the colors under and around it (see `Raster::new`).
    pub fn show(
        &mut self,
        picture: Picture,
        data: Option<&PictureData>,
        tint: Option<Rgb>,
        paper: Rgb,
        mat: Rgb,
    ) {
        if !self.is_on() {
            return;
        }
        let shown = (picture.id, picture.cols, picture.rows, tint.is_some());
        if let Some(known) = self.sent.get_mut(&shown) {
            if let Some(sent) = known {
                sent.seen = self.now;
            }
            return;
        }

        let (width, height) = self.pixels_for(picture);
        let raster = data
            .and_then(|data| Raster::new(data, width, height, paper, mat).ok())
            .map(|raster| match tint {
                Some(color) => raster.tinted(color),
                None => raster,
            });
        let sent = raster.map(|raster| {
            let number = self.next_number;
            self.next_number = if number >= LAST_NUMBER { 1 } else { number + 1 };
            self.waiting.extend(sending(
                number,
                &raster,
                picture.cols,
                picture.rows,
                self.sent_as,
            ));
            Sent {
                number,
                bytes: raster.bytes().len(),
                pixels: (raster.width(), raster.height()),
                seen: self.now,
            }
        });
        self.sent.insert(shown, sent);
    }

    /// The size in pixels of the picture sent for the cells one takes.
    fn pixels_for(&self, picture: Picture) -> (u32, u32) {
        let mut width = u32::from(picture.cols.max(1)) * u32::from(self.cell.0);
        let mut height = u32::from(picture.rows.max(1)) * u32::from(self.cell.1);
        while u64::from(width) * u64::from(height) > MOST_PIXELS {
            (width, height) = ((width / 2).max(1), (height / 2).max(1));
        }
        (width, height)
    }

    /// Ends telling which pictures are in view. If the terminal holds a
    /// lot by now, the ones not in view are taken back, those not seen
    /// for longest first, until it is no longer a lot.
    pub fn end(&mut self) {
        let held = |sent: &HashMap<Shown, Option<Sent>>| -> usize {
            sent.values().flatten().map(|sent| sent.bytes).sum()
        };
        if held(&self.sent) <= self.most_held {
            return;
        }
        let mut out_of_view: Vec<(u64, u32, Shown)> = self
            .sent
            .iter()
            .filter_map(|(shown, sent)| {
                let sent = sent.as_ref()?;
                (sent.seen < self.now).then_some((sent.seen, sent.number, *shown))
            })
            .collect();
        out_of_view.sort_unstable_by_key(|&(seen, number, _)| (seen, number));
        for (_, number, shown) in out_of_view {
            if held(&self.sent) <= self.most_held {
                break;
            }
            self.sent.remove(&shown);
            self.waiting.extend(taking_back(number, self.sent_as));
        }
    }

    /// Tells the terminal where the pictures on screen go, for the way
    /// that needs telling: `placements` is what `take_placements` read
    /// out of the screen that was just drawn. Nothing is said when it is
    /// what the terminal was told the last time.
    ///
    /// The pieces of a picture are counted, 1, 2, 3, and the terminal
    /// knows each by its count: the first piece of this time takes the
    /// place of the first of last time, with nothing in between for the
    /// eye to catch. Pieces of last time left without a successor are
    /// taken away after.
    pub fn place(&mut self, placements: Vec<Placement>) {
        if self.sent_as != Way::Placed || placements == self.placed {
            return;
        }
        // The pictures the terminal holds, by number: their pixels and
        // the cells they are for.
        let held: HashMap<u32, ((u32, u32), u8, u8)> = self
            .sent
            .iter()
            .filter_map(|(&(_, cols, rows, _), sent)| {
                let sent = sent.as_ref()?;
                Some((sent.number, (sent.pixels, cols, rows)))
            })
            .collect();

        // `ESC 7` and `ESC 8`: keep where the cursor is, and put it
        // back, since a picture goes where the cursor is moved to.
        let mut text = String::from("\x1b7");
        let mut pieces: HashMap<u32, u32> = HashMap::new();
        for placement in &placements {
            let piece = pieces.entry(placement.number).or_insert(0);
            *piece += 1;
            let Some(&((width, height), cols, rows)) = held.get(&placement.number) else {
                continue;
            };
            // The piece of the picture, in its pixels.
            let across = |cells: u16| u32::from(cells) * width / u32::from(cols.max(1));
            let down = |cells: u16| u32::from(cells) * height / u32::from(rows.max(1));
            let (x, y) = (
                across(placement.from_col.into()),
                down(placement.from_row.into()),
            );
            let (w, h) = (across(placement.cols).max(1), down(placement.rows).max(1));
            // `C=1`: and leave the cursor where it is.
            text.push_str(&format!(
                "\x1b[{};{}H\x1b_Ga=p,i={},p={piece},x={x},y={y},w={w},h={h},c={},r={},C=1,q=2\x1b\\",
                placement.y + 1,
                placement.x + 1,
                placement.number,
                placement.cols,
                placement.rows,
            ));
        }
        let mut before: HashMap<u32, u32> = HashMap::new();
        for placement in &self.placed {
            *before.entry(placement.number).or_insert(0) += 1;
        }
        let mut before: Vec<(u32, u32)> = before.into_iter().collect();
        before.sort_unstable();
        for (number, last) in before {
            let now = pieces.get(&number).copied().unwrap_or(0);
            for piece in now + 1..=last {
                text.push_str(&format!("\x1b_Ga=d,d=i,i={number},p={piece},q=2\x1b\\"));
            }
        }
        text.push_str("\x1b8");
        self.waiting.extend(text.into_bytes());
        self.placed = placements;
    }

    /// The screen is about to be wiped, as it is when its size changes:
    /// what the terminal was told to put on it is taken away, to be told
    /// again from nothing.
    pub fn forget_placements(&mut self) {
        if self.sent_as == Way::Placed {
            self.waiting.extend(b"\x1b_Ga=d,d=a,q=2\x1b\\");
            self.placed.clear();
        }
    }

    /// The number of a picture the terminal holds, to write its cells
    /// with. `None` if it does not hold it: the picture is then drawn
    /// with blocks.
    pub fn number_of(&self, picture: Picture, is_tinted: bool) -> Option<u32> {
        let shown = (picture.id, picture.cols, picture.rows, is_tinted);
        Some(self.sent.get(&shown)?.as_ref()?.number)
    }

    /// Takes back every picture the terminal holds. Each is sent again
    /// when it next comes into view.
    pub fn forget_all(&mut self) {
        let mut numbers: Vec<u32> = self
            .sent
            .values()
            .flatten()
            .map(|sent| sent.number)
            .collect();
        numbers.sort_unstable();
        for number in numbers {
            self.waiting.extend(taking_back(number, self.sent_as));
        }
        self.sent.clear();
        // What was placed went with its picture.
        self.placed.clear();
    }

    /// The bytes waiting to be written to the terminal, which are then
    /// no longer waiting.
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::ZlibDecoder;
    use ratatui::text::Line;
    use std::collections::HashSet;
    use std::io::{Cursor, Read};

    const PAPER: Rgb = [250, 247, 240];
    const MAT: Rgb = [243, 240, 232];
    const TINT: Rgb = [100, 150, 200];

    /// A picture file of many colors, so that it does not pack to nothing.
    fn data(width: u32, height: u32) -> PictureData {
        let pixels = image::RgbImage::from_fn(width, height, |x, y| {
            // A scramble of the position: no two neighbors alike.
            let mixed = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761);
            let [red, green, blue, _] = mixed.to_be_bytes();
            image::Rgb([red, green, blue])
        });
        let mut bytes = Cursor::new(Vec::new());
        pixels
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        PictureData::from_bytes(bytes.into_inner()).unwrap()
    }

    fn picture(data: &PictureData, cols: u8, rows: u8) -> Picture {
        Picture {
            id: data.id(),
            cols,
            rows,
        }
    }

    /// Images for a terminal that draws them, with cells of 4 by 8 pixels.
    fn images() -> Images {
        let mut images = Images::new();
        images.found(true);
        images.set_cell((4, 8));
        images
    }

    /// One message to the terminal, taken apart.
    #[derive(Debug)]
    struct Message {
        keys: Vec<(String, String)>,
        data: String,
    }

    impl Message {
        fn key(&self, name: &str) -> Option<&str> {
            let (_, value) = self.keys.iter().find(|(key, _)| key == name)?;
            Some(value)
        }
    }

    /// Takes apart everything written to the terminal: it must be
    /// nothing but whole messages.
    fn messages(bytes: &[u8]) -> Vec<Message> {
        let text = std::str::from_utf8(bytes).unwrap();
        let mut found = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let after = rest.strip_prefix("\x1b_G").expect("a message starts here");
            let (message, later) = after.split_once("\x1b\\").expect("a message ends");
            let (keys, data) = message.split_once(';').unwrap_or((message, ""));
            let keys = keys
                .split(',')
                .map(|pair| {
                    let (key, value) = pair.split_once('=').expect("key=value");
                    (key.to_string(), value.to_string())
                })
                .collect();
            found.push(Message {
                keys,
                data: data.to_string(),
            });
            rest = later;
        }
        found
    }

    /// Reads base64 back, to check what `base64` wrote.
    fn from_base64(text: &str) -> Vec<u8> {
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bytes = Vec::new();
        let (mut bits, mut count) = (0u32, 0);
        for letter in text.bytes().filter(|&letter| letter != b'=') {
            let value = letters.iter().position(|&known| known == letter).unwrap();
            bits = (bits << 6) | value as u32;
            count += 6;
            if count >= 8 {
                count -= 8;
                bytes.push((bits >> count) as u8);
            }
        }
        bytes
    }

    /// The numbers of the pictures taken back by some messages.
    fn taken_back(messages: &[Message]) -> Vec<u32> {
        messages
            .iter()
            .filter(|message| message.key("a") == Some("d"))
            .map(|message| message.key("i").unwrap().parse().unwrap())
            .collect()
    }

    /// The numbers of the pictures sent by some messages.
    fn sent(messages: &[Message]) -> Vec<u32> {
        messages
            .iter()
            .filter(|message| message.key("a") == Some("T"))
            .map(|message| message.key("i").unwrap().parse().unwrap())
            .collect()
    }

    #[test]
    fn a_cell_of_a_picture_is_the_placeholder_with_its_row_and_its_column() {
        // The example in the description of the protocol: U+0305 is 0
        // and U+030D is 1, and the row goes first.
        assert_eq!(cell(0, 0), "\u{10EEEE}\u{0305}\u{0305}");
        assert_eq!(cell(0, 1), "\u{10EEEE}\u{0305}\u{030D}");
        assert_eq!(cell(1, 0), "\u{10EEEE}\u{030D}\u{0305}");
        assert_eq!(cell(2, 255), "\u{10EEEE}\u{030E}\u{A8E5}");

        // Every number has a mark of its own.
        let different: HashSet<char> = MARKS.iter().copied().collect();
        assert_eq!(different.len(), MARKS.len());
        // The marks take no room: such a cell is one cell wide, which
        // is what lets it be drawn like any other character.
        for number in 0..=255 {
            assert_eq!(Line::from(cell(number, 255 - number)).width(), 1);
        }
    }

    #[test]
    fn the_color_of_the_cells_is_the_number_of_the_picture() {
        assert_eq!(color_of(1), [0, 0, 1]);
        assert_eq!(color_of(0x01_02_03), [1, 2, 3]);
        assert_eq!(color_of(LAST_NUMBER), [255, 255, 255]);
    }

    #[test]
    fn a_picture_is_sent_packed_in_base64_and_in_pieces() {
        let data = data(64, 64);
        let raster = Raster::new(&data, 64, 64, PAPER, MAT).unwrap();
        let bytes = sending(77, &raster, 16, 8, Way::Cells);
        let messages = messages(&bytes);
        // 12 288 bytes that do not pack well: more than three pieces.
        assert!(messages.len() > 3, "{}", messages.len());

        // The first says what it is and where it goes...
        let first = &messages[0];
        let keys: Vec<(&str, &str)> = first
            .keys
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            keys,
            [
                ("a", "T"),
                ("U", "1"),
                ("q", "2"),
                ("f", "24"),
                ("o", "z"),
                ("i", "77"),
                ("s", "64"),
                ("v", "64"),
                ("c", "16"),
                ("r", "8"),
                ("m", "1"),
            ]
        );
        // ...and the others only whether there is more to come.
        let (last, middle) = messages[1..].split_last().unwrap();
        for message in middle {
            assert_eq!(message.keys, [("m".to_string(), "1".to_string())]);
        }
        assert_eq!(last.keys, [("m".to_string(), "0".to_string())]);
        // Every piece but the last is as large as a piece may be, which
        // is a whole number of groups of four characters.
        for message in &messages[..messages.len() - 1] {
            assert_eq!(message.data.len(), LARGEST_PIECE);
        }
        assert!((1..=LARGEST_PIECE).contains(&last.data.len()));

        // Put together and unpacked, the pieces are the pixels.
        let whole: String = messages
            .iter()
            .map(|message| message.data.as_str())
            .collect();
        let mut pixels = Vec::new();
        ZlibDecoder::new(from_base64(&whole).as_slice())
            .read_to_end(&mut pixels)
            .unwrap();
        assert_eq!(pixels, raster.bytes());
    }

    #[test]
    fn a_small_picture_is_sent_in_one_message() {
        let raster = Raster::new(&data(2, 2), 2, 2, PAPER, MAT).unwrap();
        let messages = messages(&sending(5, &raster, 1, 1, Way::Cells));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].key("m"), Some("0"));
        assert_eq!(messages[0].key("i"), Some("5"));
        assert_eq!(
            String::from_utf8(taking_back(5, Way::Cells)).unwrap(),
            "\x1b_Ga=d,d=I,i=5,q=2\x1b\\"
        );
    }

    #[test]
    fn a_picture_is_sent_when_it_comes_into_view_and_only_once() {
        let data = data(30, 20);
        let picture = picture(&data, 10, 3);
        let mut images = images();
        assert_eq!(images.number_of(picture, false), None);

        images.begin();
        images.show(picture, Some(&data), None, PAPER, MAT);
        images.end();
        assert_eq!(images.number_of(picture, false), Some(1));
        let written = messages(&images.take_output());
        assert_eq!(sent(&written), [1]);
        // At the pixels of its cells: 10 cells of 4 and 3 rows of 8.
        assert_eq!(written[0].key("s"), Some("40"));
        assert_eq!(written[0].key("v"), Some("24"));
        assert_eq!(written[0].key("c"), Some("10"));
        assert_eq!(written[0].key("r"), Some("3"));

        // In view again: the terminal has it.
        images.begin();
        images.show(picture, Some(&data), None, PAPER, MAT);
        images.end();
        assert!(images.take_output().is_empty());
        assert_eq!(images.number_of(picture, false), Some(1));

        // At another size it is another picture to the terminal, and so
        // is the tinted one of a selection.
        let wider = Picture {
            cols: 20,
            ..picture
        };
        images.begin();
        images.show(wider, Some(&data), None, PAPER, MAT);
        images.show(picture, Some(&data), Some(TINT), PAPER, MAT);
        images.end();
        assert_eq!(sent(&messages(&images.take_output())), [2, 3]);
        assert_eq!(images.number_of(wider, false), Some(2));
        assert_eq!(images.number_of(picture, true), Some(3));
        assert_eq!(images.number_of(wider, true), None);
    }

    #[test]
    fn the_tinted_picture_is_halfway_to_the_color_of_the_selection() {
        let data = data(8, 8);
        let picture = picture(&data, 2, 1);
        let mut images = images();
        images.begin();
        images.show(picture, Some(&data), None, PAPER, MAT);
        images.show(picture, Some(&data), Some(TINT), PAPER, MAT);
        let written = messages(&images.take_output());
        let pixels = |message: &Message| {
            let mut pixels = Vec::new();
            ZlibDecoder::new(from_base64(&message.data).as_slice())
                .read_to_end(&mut pixels)
                .unwrap();
            pixels
        };
        let (plain, tinted) = (pixels(&written[0]), pixels(&written[1]));
        assert_eq!(plain.len(), 8 * 8 * 3);
        for (index, (plain, tinted)) in plain.iter().zip(&tinted).enumerate() {
            let wanted = (u16::from(*plain) + u16::from(TINT[index % 3])) / 2;
            assert_eq!(u16::from(*tinted), wanted);
        }
    }

    #[test]
    fn nothing_is_sent_to_a_terminal_that_does_not_draw_pictures() {
        let data = data(8, 8);
        let picture = picture(&data, 2, 1);
        // Nothing is known about the terminal: blocks.
        let mut images = Images::new();
        assert!(!images.is_on());
        images.begin();
        images.show(picture, Some(&data), None, PAPER, MAT);
        images.end();
        assert!(images.take_output().is_empty());
        assert_eq!(images.number_of(picture, false), None);

        // Asked for, pictures are sent whatever the terminal is...
        images.choose(Choice::Kitty);
        assert!(images.is_on());
        images.begin();
        images.show(picture, Some(&data), None, PAPER, MAT);
        assert_eq!(sent(&messages(&images.take_output())), [1]);
        // ...and going back to blocks takes them back.
        images.choose(Choice::Blocks);
        assert!(!images.is_on());
        assert_eq!(taken_back(&messages(&images.take_output())), [1]);
        assert_eq!(images.number_of(picture, false), None);

        // In a terminal that draws them, they are sent unless the user
        // asked for blocks.
        images.found(true);
        assert!(!images.is_on());
        images.choose(Choice::Auto);
        assert!(images.is_on());
        assert_eq!(images.choice(), Choice::Auto);
        images.found(false);
        assert!(!images.is_on());
    }

    #[test]
    fn a_picture_that_cannot_be_read_is_not_sent_and_not_tried_again() {
        let whole = data(40, 40);
        let cut = PictureData::from_bytes(whole.bytes()[..whole.bytes().len() / 2].to_vec());
        let cut = cut.unwrap();
        let picture = picture(&cut, 4, 2);
        let mut images = images();
        for _ in 0..2 {
            images.begin();
            images.show(picture, Some(&cut), None, PAPER, MAT);
            images.end();
            assert!(images.take_output().is_empty());
            assert_eq!(images.number_of(picture, false), None);
        }
        // Neither is one whose file the document does not have.
        let lost = Picture {
            id: PictureId(7),
            cols: 3,
            rows: 3,
        };
        images.begin();
        images.show(lost, None, None, PAPER, MAT);
        assert!(images.take_output().is_empty());
        assert_eq!(images.number_of(lost, false), None);
        // Forgetting everything is how they would be tried again.
        images.forget_all();
        assert!(images.take_output().is_empty());
    }

    #[test]
    fn pictures_are_sent_again_when_the_cells_change_size() {
        let data = data(30, 20);
        let (one, other) = (picture(&data, 10, 3), picture(&data, 5, 2));
        let mut images = images();
        images.begin();
        images.show(one, Some(&data), None, PAPER, MAT);
        images.show(other, Some(&data), None, PAPER, MAT);
        images.take_output();

        // The same size again changes nothing.
        images.set_cell((4, 8));
        assert!(images.take_output().is_empty());
        // A larger font: both are taken back...
        images.set_cell((6, 12));
        assert_eq!(taken_back(&messages(&images.take_output())), [1, 2]);
        assert_eq!(images.number_of(one, false), None);
        // ...and sent at the new size the next time they are in view.
        images.begin();
        images.show(one, Some(&data), None, PAPER, MAT);
        let written = messages(&images.take_output());
        assert_eq!(sent(&written), [3]);
        assert_eq!(written[0].key("s"), Some("60"));
        assert_eq!(written[0].key("v"), Some("36"));

        // A terminal that does not say takes the usual size, and one
        // that says something absurd is not believed.
        images.set_cell((0, 0));
        assert_eq!(images.cell, USUAL_CELL);
        images.set_cell((0, 30));
        assert_eq!(images.cell, USUAL_CELL);
        images.set_cell((1000, 1000));
        assert_eq!(images.cell, LARGEST_CELL);
    }

    #[test]
    fn a_very_large_room_gets_fewer_pixels_of_the_same_shape() {
        let mut images = images();
        images.set_cell(LARGEST_CELL);
        let large = Picture {
            id: PictureId(1),
            cols: 255,
            rows: 255,
        };
        let (width, height) = images.pixels_for(large);
        assert!(u64::from(width) * u64::from(height) <= MOST_PIXELS);
        // Still one across to two down, as the cells are.
        assert_eq!(height, 2 * width);
        // An ordinary one is sent pixel for pixel.
        let ordinary = Picture {
            cols: 50,
            rows: 16,
            ..large
        };
        images.set_cell((10, 20));
        assert_eq!(images.pixels_for(ordinary), (500, 320));
    }

    #[test]
    fn the_pictures_not_seen_for_longest_are_taken_back_when_there_are_many() {
        // Five different files, each shown in 2 cells of 4 by 8 pixels:
        // 192 bytes of pixels. The terminal is left room for three.
        let files: Vec<PictureData> = (1..=5).map(|more| data(16, 15 + more)).collect();
        let pictures: Vec<Picture> = files.iter().map(|file| picture(file, 2, 1)).collect();
        let mut images = images();
        images.most_held = 3 * 192;

        // One comes into view at a time, as when scrolling down.
        for (index, (shown, file)) in pictures.iter().zip(&files).enumerate() {
            images.begin();
            images.show(*shown, Some(file), None, PAPER, MAT);
            images.end();
            let written = messages(&images.take_output());
            assert_eq!(sent(&written), [index as u32 + 1]);
            // The fourth pushes out the first, and the fifth the second.
            let gone: Vec<u32> = if index >= 3 {
                vec![index as u32 - 2]
            } else {
                vec![]
            };
            assert_eq!(taken_back(&written), gone);
        }
        assert_eq!(images.number_of(pictures[0], false), None);
        assert_eq!(images.number_of(pictures[1], false), None);
        assert_eq!(images.number_of(pictures[2], false), Some(3));

        // Scrolling back up, the first is sent again, under a new number.
        images.begin();
        images.show(pictures[0], Some(&files[0]), None, PAPER, MAT);
        images.end();
        let written = messages(&images.take_output());
        assert_eq!(sent(&written), [6]);
        assert_eq!(taken_back(&written), [3]);

        // What is in view is never taken back, however much it is.
        images.most_held = 0;
        images.begin();
        images.show(pictures[0], Some(&files[0]), None, PAPER, MAT);
        images.show(pictures[4], Some(&files[4]), None, PAPER, MAT);
        images.end();
        assert_eq!(taken_back(&messages(&images.take_output())), [4]);
        assert_eq!(images.number_of(pictures[0], false), Some(6));
        assert_eq!(images.number_of(pictures[4], false), Some(5));
    }

    #[test]
    fn the_numbers_start_over_when_they_run_out() {
        let data = data(8, 8);
        let mut images = images();
        images.next_number = LAST_NUMBER;
        images.begin();
        images.show(picture(&data, 1, 1), Some(&data), None, PAPER, MAT);
        images.show(picture(&data, 2, 1), Some(&data), None, PAPER, MAT);
        assert_eq!(sent(&messages(&images.take_output())), [LAST_NUMBER, 1]);
    }

    /// What a made-up environment says for a name.
    fn said(set: &[(&str, &str)], name: &str) -> Option<String> {
        let (_, value) = set.iter().find(|(known, _)| *known == name)?;
        Some(value.to_string())
    }

    #[test]
    fn a_terminal_is_known_by_what_it_says_about_itself() {
        let found = |set: &[(&str, &str)]| Terminal::found(|name| said(set, name));
        // What each one sets for the programs it runs, as seen in them.
        assert_eq!(
            found(&[("TERM", "xterm-kitty"), ("KITTY_WINDOW_ID", "1")]),
            Terminal::Kitty
        );
        assert_eq!(
            found(&[("TERM", "xterm-ghostty"), ("TERM_PROGRAM", "ghostty")]),
            Terminal::Ghostty
        );
        assert_eq!(
            found(&[("TERM", "xterm-256color"), ("KONSOLE_VERSION", "230805")]),
            Terminal::Konsole
        );
        assert_eq!(
            found(&[
                ("TERM", "xterm-256color"),
                ("GNOME_TERMINAL_SCREEN", "/org/gnome/Terminal/screen/b49a"),
                ("VTE_VERSION", "7600"),
            ]),
            Terminal::Gnome
        );
        assert_eq!(found(&[("TERM", "xterm-256color")]), Terminal::Other);
        assert_eq!(found(&[("TERM", "alacritty")]), Terminal::Other);
        assert_eq!(found(&[]), Terminal::Other);
        // Other terminals made with the library of GNOME Terminal are
        // not it.
        assert_eq!(
            found(&[("TERM", "xterm-256color"), ("VTE_VERSION", "7600")]),
            Terminal::Other
        );

        // Ghostty over SSH, with its name for the terminal changed to one
        // the other machine knows.
        assert_eq!(
            found(&[("TERM", "xterm-256color"), ("TERM_PROGRAM", "ghostty")]),
            Terminal::Ghostty
        );
        assert_eq!(
            found(&[
                ("TERM", "xterm-256color"),
                ("GHOSTTY_RESOURCES_DIR", "/usr/share/ghostty")
            ]),
            Terminal::Ghostty
        );
        assert_eq!(
            found(&[("TERM", "xterm-256color"), ("TERM_PROGRAM", "vscode")]),
            Terminal::Other
        );

        // A terminal started from the console of another inherits the
        // variables of the other, and sets its own name: Konsole started
        // from kitty, kitty from Konsole, Ghostty from kitty.
        assert_eq!(
            found(&[
                ("TERM", "xterm-256color"),
                ("KITTY_WINDOW_ID", "1"),
                ("KONSOLE_VERSION", "230805"),
            ]),
            Terminal::Konsole
        );
        assert_eq!(
            found(&[
                ("TERM", "xterm-kitty"),
                ("KITTY_WINDOW_ID", "1"),
                ("KONSOLE_VERSION", "230805"),
            ]),
            Terminal::Kitty
        );
        assert_eq!(
            found(&[("TERM", "xterm-ghostty"), ("KITTY_WINDOW_ID", "1")]),
            Terminal::Ghostty
        );
        // An empty variable is as good as none.
        assert_eq!(
            found(&[("TERM", "xterm-256color"), ("KONSOLE_VERSION", "")]),
            Terminal::Other
        );
        // Konsole and GNOME Terminal, one started from the other, both
        // call themselves `xterm-256color`: which this is cannot be told.
        assert_eq!(
            found(&[
                ("TERM", "xterm-256color"),
                ("KONSOLE_VERSION", "230805"),
                ("GNOME_TERMINAL_SCREEN", "/org/gnome/Terminal/screen/b49a"),
            ]),
            Terminal::Other
        );
    }

    #[test]
    fn every_known_terminal_has_a_name_and_its_way_to_take_pictures() {
        let all = [
            (Terminal::Kitty, Some("kitty"), Way::Cells),
            (Terminal::Ghostty, Some("Ghostty"), Way::Cells),
            (Terminal::Konsole, Some("Konsole"), Way::Placed),
            (Terminal::Gnome, Some("GNOME Terminal"), Way::Blocks),
            (Terminal::Other, None, Way::Blocks),
        ];
        for (terminal, name, way) in all {
            assert_eq!(terminal.name(), name);
            assert_eq!(terminal.way(), way, "{terminal:?}");
        }
        assert_eq!(Way::default(), Way::Blocks);
        assert_eq!(Terminal::default(), Terminal::Other);
        assert_eq!(Images::new().terminal(), Terminal::Other);
    }

    #[test]
    fn kitty_and_ghostty_are_taken_for_terminals_that_draw_pictures() {
        let with = |set: &[(&str, &str)]| way_of_terminal(|name| said(set, name)) == Way::Cells;
        assert!(with(&[("TERM", "xterm-kitty"), ("KITTY_WINDOW_ID", "3")]));
        // Over SSH only the name of the terminal comes along.
        assert!(with(&[("TERM", "xterm-kitty")]));
        // With another name for it, kitty still says where one is.
        assert!(with(&[
            ("TERM", "xterm-256color"),
            ("KITTY_WINDOW_ID", "1")
        ]));
        assert!(!with(&[("TERM", "xterm-256color")]));
        assert!(!with(&[("TERM", "alacritty")]));
        assert!(!with(&[]));
        // Inside tmux the messages do not reach kitty.
        assert!(!with(&[
            ("TERM", "tmux-256color"),
            ("KITTY_WINDOW_ID", "1")
        ]));
        assert!(!with(&[
            ("TERM", "xterm-kitty"),
            ("TMUX", "/tmp/tmux-1000/default,1,0")
        ]));
        // Without colors there is no way to name the picture.
        assert!(!with(&[("TERM", "xterm-kitty"), ("NO_COLOR", "1")]));
        assert!(with(&[("TERM", "xterm-kitty"), ("NO_COLOR", "")]));

        // Ghostty draws them as kitty does, with the same in the way.
        assert!(with(&[("TERM", "xterm-ghostty")]));
        assert!(with(&[
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "ghostty")
        ]));
        assert!(!with(&[
            ("TERM", "xterm-ghostty"),
            ("TMUX", "/tmp/tmux-1000/default,1,0")
        ]));
        assert!(!with(&[("TERM", "xterm-ghostty"), ("NO_COLOR", "1")]));
        // Konsole and GNOME Terminal do not, and neither does Konsole
        // started from the console of kitty.
        assert!(!with(&[
            ("TERM", "xterm-256color"),
            ("KONSOLE_VERSION", "230805")
        ]));
        assert!(!with(&[
            ("TERM", "xterm-256color"),
            ("GNOME_TERMINAL_SCREEN", "/org/gnome/Terminal/screen/b49a")
        ]));
        assert!(!with(&[
            ("TERM", "xterm-256color"),
            ("KITTY_WINDOW_ID", "1"),
            ("KONSOLE_VERSION", "230805"),
        ]));
    }

    #[test]
    fn konsole_is_told_where_pictures_go_since_the_version_that_takes_them() {
        let way = |set: &[(&str, &str)]| way_of_terminal(|name| said(set, name));
        let konsole = |version: &'static str| {
            way(&[("TERM", "xterm-256color"), ("KONSOLE_VERSION", version)])
        };
        // 23.08.5 and 25.12.0, as Konsole writes them.
        assert_eq!(konsole("230805"), Way::Placed);
        assert_eq!(konsole("251200"), Way::Placed);
        // 22.04 was the first to take pictures.
        assert_eq!(konsole("220400"), Way::Placed);
        assert_eq!(konsole("211203"), Way::Blocks);
        assert_eq!(konsole("unknown"), Way::Blocks);
        // Started from the console of kitty, it is still Konsole.
        assert_eq!(
            way(&[
                ("TERM", "xterm-256color"),
                ("KITTY_WINDOW_ID", "1"),
                ("KONSOLE_VERSION", "230805"),
            ]),
            Way::Placed
        );
        // The same is in the way as for kitty.
        assert_eq!(
            way(&[("TERM", "tmux-256color"), ("KONSOLE_VERSION", "230805")]),
            Way::Blocks
        );
        assert_eq!(
            way(&[
                ("TERM", "xterm-256color"),
                ("KONSOLE_VERSION", "230805"),
                ("NO_COLOR", "1"),
            ]),
            Way::Blocks
        );
        // If this could be GNOME Terminal started from Konsole, which
        // would show nothing where a picture goes, it gets blocks.
        assert_eq!(
            way(&[
                ("TERM", "xterm-256color"),
                ("KONSOLE_VERSION", "230805"),
                ("GNOME_TERMINAL_SCREEN", "/org/gnome/Terminal/screen/b49a"),
            ]),
            Way::Blocks
        );
        // GNOME Terminal and the ones not known get blocks.
        assert_eq!(
            way(&[
                ("TERM", "xterm-256color"),
                ("GNOME_TERMINAL_SCREEN", "/org/gnome/Terminal/screen/b49a")
            ]),
            Way::Blocks
        );
        assert_eq!(way(&[("TERM", "xterm-256color")]), Way::Blocks);
    }

    // ----- Placing -----

    /// A screen of 20 by 8 cells with the cells of one picture written
    /// on it as the view writes them: the picture `number`, `cols` by
    /// `rows` cells, with its top left corner at `(x, y)`. Cells that
    /// fall off the screen are not written.
    fn screen_with(pictures: &[(u32, u16, i32, u8, u8)]) -> Buffer {
        let mut buffer = Buffer::empty(ratatui::layout::Rect::new(0, 0, 20, 8));
        for &(number, x, y, cols, rows) in pictures {
            let [red, green, blue] = color_of(number);
            for row in 0..rows {
                for col in 0..cols {
                    let (at_x, at_y) = (x + u16::from(col), y + i32::from(row));
                    if at_x >= 20 || !(0..8).contains(&at_y) {
                        continue;
                    }
                    buffer[(at_x, at_y as u16)]
                        .set_symbol(&cell(row, col))
                        .set_fg(Color::Rgb(red, green, blue));
                }
            }
        }
        buffer
    }

    fn piece(number: u32, at: (u16, u16), size: (u16, u16), from: (u8, u8)) -> Placement {
        Placement {
            number,
            x: at.0,
            y: at.1,
            cols: size.0,
            rows: size.1,
            from_col: from.0,
            from_row: from.1,
        }
    }

    #[test]
    fn the_cells_of_a_picture_are_read_back_as_one_rectangle_and_left_blank() {
        let mut screen = screen_with(&[(7, 3, 2, 6, 4)]);
        screen[(0, 0)].set_symbol("a");
        let found = take_placements(&mut screen);
        assert_eq!(found, [piece(7, (3, 2), (6, 4), (0, 0))]);
        // Nothing of the picture is left for the terminal to show as
        // letters, and the rest of the screen is as it was.
        for y in 0..8 {
            for x in 0..20 {
                let expected = if (x, y) == (0, 0) { "a" } else { " " };
                assert_eq!(screen[(x, y)].symbol(), expected, "{x},{y}");
            }
        }
        // The cells keep their color, so that drawing the same screen
        // again changes nothing in them.
        assert_eq!(screen[(3, 2)].fg, Color::Rgb(0, 0, 7));
        // A screen with no picture on it has nothing to place.
        assert_eq!(take_placements(&mut screen), []);
    }

    #[test]
    fn a_picture_cut_by_the_edges_of_the_screen_is_the_piece_in_view() {
        // Two rows of it are above the screen.
        let mut screen = screen_with(&[(1, 3, -2, 6, 4)]);
        assert_eq!(
            take_placements(&mut screen),
            [piece(1, (3, 0), (6, 2), (0, 2))]
        );
        // It goes off the bottom and off the right.
        let mut screen = screen_with(&[(1, 17, 6, 6, 4)]);
        assert_eq!(
            take_placements(&mut screen),
            [piece(1, (17, 6), (3, 2), (0, 0))]
        );
    }

    #[test]
    fn a_picture_with_something_drawn_over_it_is_the_pieces_around_it() {
        // A menu of 2 by 2 cells in the middle of a picture of 6 by 4.
        let mut screen = screen_with(&[(1, 3, 2, 6, 4)]);
        for (x, y) in [(5, 3), (6, 3), (5, 4), (6, 4)] {
            screen[(x, y)].set_symbol("m");
        }
        assert_eq!(
            take_placements(&mut screen),
            [
                piece(1, (3, 2), (6, 1), (0, 0)),
                piece(1, (3, 3), (2, 2), (0, 1)),
                piece(1, (7, 3), (2, 2), (4, 1)),
                piece(1, (3, 5), (6, 1), (0, 3)),
            ]
        );
        assert_eq!(screen[(5, 3)].symbol(), "m");

        // One that covers a corner leaves two pieces.
        let mut screen = screen_with(&[(1, 3, 2, 6, 4)]);
        for (x, y) in [(3, 2), (4, 2)] {
            screen[(x, y)].set_symbol("m");
        }
        assert_eq!(
            take_placements(&mut screen),
            [
                piece(1, (5, 2), (4, 1), (2, 0)),
                piece(1, (3, 3), (6, 3), (0, 1)),
            ]
        );
    }

    #[test]
    fn two_pictures_side_by_side_are_two_rectangles() {
        // The second is the same picture again: its cells start over.
        let mut screen = screen_with(&[(1, 0, 1, 4, 2), (1, 4, 1, 4, 2), (2, 10, 0, 3, 3)]);
        assert_eq!(
            take_placements(&mut screen),
            [
                piece(2, (10, 0), (3, 3), (0, 0)),
                piece(1, (0, 1), (4, 2), (0, 0)),
                piece(1, (4, 1), (4, 2), (0, 0)),
            ]
        );
        // A cell that is not written as the view writes them is not one
        // of a picture: no color to say which, or no marks.
        let mut screen = Buffer::empty(ratatui::layout::Rect::new(0, 0, 4, 1));
        screen[(0, 0)].set_symbol(&cell(0, 0));
        screen[(1, 0)]
            .set_symbol("\u{10EEEE}")
            .set_fg(Color::Rgb(0, 0, 1));
        assert_eq!(take_placements(&mut screen), []);
    }

    /// Images for a terminal that is told where pictures go, with cells
    /// of 4 by 8 pixels.
    fn placed_images() -> Images {
        let mut images = Images::new();
        images.found_way(Way::Placed);
        images.set_cell((4, 8));
        images
    }

    /// Hands over one picture of 6 by 4 cells; it gets the number 1.
    fn one_picture_shown(images: &mut Images) {
        let data = data(40, 40);
        images.begin();
        images.show(picture(&data, 6, 4), Some(&data), None, [0; 3], [0; 3]);
        images.end();
    }

    #[test]
    fn a_picture_to_be_placed_is_sent_to_be_kept_and_not_shown() {
        let mut images = placed_images();
        assert_eq!(images.way(), Way::Placed);
        assert!(images.is_on());
        one_picture_shown(&mut images);
        let messages = messages(&images.take_output());
        assert_eq!(messages.len(), 1);
        // `a=t`, with no cells to show it in and no marks to look for.
        assert_eq!(messages[0].key("a"), Some("t"));
        assert_eq!(messages[0].key("U"), None);
        assert_eq!(messages[0].key("c"), None);
        assert_eq!(messages[0].key("r"), None);
        assert_eq!(messages[0].key("q"), Some("2"));
        assert_eq!(messages[0].key("i"), Some("1"));
        // 6 by 4 cells of 4 by 8 pixels.
        assert_eq!(
            (messages[0].key("s"), messages[0].key("v")),
            (Some("24"), Some("32"))
        );
        // The view is given its number as for kitty.
        let data = data(40, 40);
        assert_eq!(images.number_of(picture(&data, 6, 4), false), Some(1));
    }

    #[test]
    fn the_terminal_is_told_where_each_piece_goes_and_only_when_it_changes() {
        let mut images = placed_images();
        one_picture_shown(&mut images);
        images.take_output();
        let told = |images: &mut Images| String::from_utf8(images.take_output()).unwrap();

        // Whole, with its corner in the fourth column of the third row:
        // the cursor is kept, moved there (counting from 1), the picture
        // put, and the cursor put back.
        images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
        assert_eq!(
            told(&mut images),
            "\x1b7\x1b[3;4H\x1b_Ga=p,i=1,p=1,x=0,y=0,w=24,h=32,c=6,r=4,C=1,q=2\x1b\\\x1b8"
        );
        // The same again: nothing to say.
        images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
        assert_eq!(told(&mut images), "");

        // The page moved up two rows: the piece in view starts at the
        // third row of the picture, 16 pixels down, and takes the place
        // of the one before.
        images.place(vec![piece(1, (3, 0), (6, 2), (0, 2))]);
        assert_eq!(
            told(&mut images),
            "\x1b7\x1b[1;4H\x1b_Ga=p,i=1,p=1,x=0,y=16,w=24,h=16,c=6,r=2,C=1,q=2\x1b\\\x1b8"
        );

        // A menu over it: four pieces, counted.
        images.place(vec![
            piece(1, (3, 2), (6, 1), (0, 0)),
            piece(1, (3, 3), (2, 2), (0, 1)),
            piece(1, (7, 3), (2, 2), (4, 1)),
            piece(1, (3, 5), (6, 1), (0, 3)),
        ]);
        assert_eq!(
            told(&mut images),
            "\x1b7\
             \x1b[3;4H\x1b_Ga=p,i=1,p=1,x=0,y=0,w=24,h=8,c=6,r=1,C=1,q=2\x1b\\\
             \x1b[4;4H\x1b_Ga=p,i=1,p=2,x=0,y=8,w=8,h=16,c=2,r=2,C=1,q=2\x1b\\\
             \x1b[4;8H\x1b_Ga=p,i=1,p=3,x=16,y=8,w=8,h=16,c=2,r=2,C=1,q=2\x1b\\\
             \x1b[6;4H\x1b_Ga=p,i=1,p=4,x=0,y=24,w=24,h=8,c=6,r=1,C=1,q=2\x1b\\\
             \x1b8"
        );
        // The menu closes: one piece again, and the other three are
        // taken away.
        images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
        assert_eq!(
            told(&mut images),
            "\x1b7\
             \x1b[3;4H\x1b_Ga=p,i=1,p=1,x=0,y=0,w=24,h=32,c=6,r=4,C=1,q=2\x1b\\\
             \x1b_Ga=d,d=i,i=1,p=2,q=2\x1b\\\
             \x1b_Ga=d,d=i,i=1,p=3,q=2\x1b\\\
             \x1b_Ga=d,d=i,i=1,p=4,q=2\x1b\\\
             \x1b8"
        );
        // It leaves the screen: the last piece goes.
        images.place(Vec::new());
        assert_eq!(
            told(&mut images),
            "\x1b7\x1b_Ga=d,d=i,i=1,p=1,q=2\x1b\\\x1b8"
        );
        images.place(Vec::new());
        assert_eq!(told(&mut images), "");
    }

    #[test]
    fn what_was_placed_is_told_again_after_the_screen_is_wiped() {
        let mut images = placed_images();
        one_picture_shown(&mut images);
        images.take_output();
        let told = |images: &mut Images| String::from_utf8(images.take_output()).unwrap();
        let whole = "\x1b7\x1b[3;4H\x1b_Ga=p,i=1,p=1,x=0,y=0,w=24,h=32,c=6,r=4,C=1,q=2\x1b\\\x1b8";
        images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
        assert_eq!(told(&mut images), whole);

        // Everything placed is taken away, and the same piece is told
        // from nothing.
        images.forget_placements();
        assert_eq!(told(&mut images), "\x1b_Ga=d,d=a,q=2\x1b\\");
        images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
        assert_eq!(told(&mut images), whole);

        // A picture taken back is first made a single pixel, since
        // Konsole keeps it; what was placed goes with it.
        images.forget_all();
        assert_eq!(
            told(&mut images),
            "\x1b_Ga=t,q=2,f=24,i=1,s=1,v=1;AAAA\x1b\\\x1b_Ga=d,d=I,i=1,q=2\x1b\\"
        );
        images.place(Vec::new());
        assert_eq!(told(&mut images), "");
    }

    #[test]
    fn a_terminal_that_draws_in_cells_or_none_is_told_nothing_about_places() {
        for way in [Way::Cells, Way::Blocks] {
            let mut images = Images::new();
            images.found_way(way);
            images.set_cell((4, 8));
            one_picture_shown(&mut images);
            images.take_output();
            images.place(vec![piece(1, (3, 2), (6, 4), (0, 0))]);
            images.forget_placements();
            assert_eq!(images.take_output(), b"", "{way:?}");
        }
    }

    #[test]
    fn changing_the_way_takes_the_pictures_back_to_send_them_the_other_way() {
        let mut images = images();
        one_picture_shown(&mut images);
        assert_eq!(sent(&messages(&images.take_output())), [1]);

        // As Konsole takes them: the one sent for kitty goes, and it is
        // sent again to be placed.
        images.choose(Choice::Konsole);
        assert_eq!(images.way(), Way::Placed);
        assert_eq!(taken_back(&messages(&images.take_output())), [1]);
        one_picture_shown(&mut images);
        let again = messages(&images.take_output());
        assert_eq!(
            (again[0].key("a"), again[0].key("i")),
            (Some("t"), Some("2"))
        );
        images.place(vec![piece(2, (0, 0), (6, 4), (0, 0))]);
        assert!(!images.take_output().is_empty());

        // And back: made small, taken back, and nothing left placed.
        images.choose(Choice::Kitty);
        assert_eq!(images.way(), Way::Cells);
        assert_eq!(
            String::from_utf8(images.take_output()).unwrap(),
            "\x1b_Ga=t,q=2,f=24,i=2,s=1,v=1;AAAA\x1b\\\x1b_Ga=d,d=I,i=2,q=2\x1b\\"
        );
        one_picture_shown(&mut images);
        assert_eq!(sent(&messages(&images.take_output())), [3]);
        // The same way asked for again changes nothing.
        images.choose(Choice::Kitty);
        assert_eq!(images.take_output(), b"");
    }

    #[test]
    fn the_choice_has_a_word_for_the_command_line() {
        assert_eq!(Choice::named("auto"), Some(Choice::Auto));
        assert_eq!(Choice::named("kitty"), Some(Choice::Kitty));
        assert_eq!(Choice::named("konsole"), Some(Choice::Konsole));
        assert_eq!(Choice::named("blocks"), Some(Choice::Blocks));
        assert_eq!(Choice::named("sixel"), None);
        assert_eq!(Choice::default(), Choice::Auto);
    }
}
