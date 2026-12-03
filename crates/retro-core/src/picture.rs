//! Pictures: what a document keeps of each one, and how much paper it takes.
//!
//! A picture is kept exactly as it came, as the bytes of its PNG or JPEG
//! file. The screen may only be able to show a rough version of it, but
//! the document holds all of it, and so can the files written from it.
//!
//! This module reads no more than the first bytes of a file, to know what
//! kind it is and how many pixels it has. Turning those bytes into colors
//! is the work of `retro-picture`.
//!
//! In the text, a picture belongs to a paragraph: it sits on rows of its
//! own above the text of that paragraph, which is its caption. See
//! `Picture` and, for how editing treats it, `retro_core::document`.
//!
//! A formula is kept the same way, and in the text it is a picture like
//! any other: it has rows of its own above the text of its paragraph,
//! and it is copied, cut and undone like one. What is kept of it is not
//! the bytes of a file but the text it was written with, in LaTeX; it is
//! drawn from that with characters (see the `retro-math` crate).

use crate::page::{CPI, LPI};

/// The name of a picture inside a document: a number worked out from its
/// bytes, so that the same file put in twice is kept once, and so that the
/// name means the same picture in any document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PictureId(pub u64);

/// The picture of a paragraph, and the paper it takes: `cols` cells across
/// and `rows` rows down, above the text of the paragraph.
///
/// It is part of the style of the paragraph, like its alignment, which
/// also says where the picture sits between the margins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture {
    pub id: PictureId,
    pub cols: u8,
    pub rows: u8,
}

/// The kinds of file a picture can be, and the one kind that is not a
/// file: a formula, kept as the text it was written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpeg,
    Formula,
}

impl PictureKind {
    /// The name people know the kind by.
    pub fn name(self) -> &'static str {
        match self {
            PictureKind::Png => "PNG",
            PictureKind::Jpeg => "JPEG",
            PictureKind::Formula => "formula",
        }
    }

    /// What the names of files of the kind end in.
    pub fn extension(self) -> &'static str {
        match self {
            PictureKind::Png => "png",
            PictureKind::Jpeg => "jpg",
            PictureKind::Formula => "tex",
        }
    }

    /// What the kind is called where files say what they hold.
    pub fn media_type(self) -> &'static str {
        match self {
            PictureKind::Png => "image/png",
            PictureKind::Jpeg => "image/jpeg",
            PictureKind::Formula => "application/x-tex",
        }
    }
}

/// A picture as a document keeps it: the bytes of its file, untouched, and
/// what the start of the file says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureData {
    bytes: Vec<u8>,
    kind: PictureKind,
    width: u32,
    height: u32,
}

/// How every PNG file starts.
const PNG_START: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

impl PictureData {
    /// Takes the bytes of a file as a picture, if they start the way a PNG
    /// or a JPEG file does and say how large the picture is. Whether the
    /// rest of the file is sound is found out only when it is drawn.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        let (kind, (width, height)) = if bytes.starts_with(&PNG_START) {
            (PictureKind::Png, png_size(&bytes)?)
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            let frame = jpeg_frame(&bytes)?;
            (PictureKind::Jpeg, (frame.width, frame.height))
        } else {
            return None;
        };
        (width > 0 && height > 0).then_some(Self {
            bytes,
            kind,
            width,
            height,
        })
    }

    /// A formula, kept as the text it was written with, in LaTeX. It has
    /// no pixels: its size is that of its drawing, which whoever draws it
    /// works out.
    pub fn of_formula(source: &str) -> Self {
        Self {
            bytes: source.as_bytes().to_vec(),
            kind: PictureKind::Formula,
            width: 0,
            height: 0,
        }
    }

    /// The text of a formula. `None` for a picture that is not one.
    pub fn formula(&self) -> Option<&str> {
        match self.kind {
            PictureKind::Formula => std::str::from_utf8(&self.bytes).ok(),
            PictureKind::Png | PictureKind::Jpeg => None,
        }
    }

    /// The name of the picture: the same bytes always give the same one.
    pub fn id(&self) -> PictureId {
        // FNV-1a, a small hash that needs no table and is the same on
        // every machine and in every version of Rust.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &byte in &self.bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        PictureId(hash)
    }

    /// The file, byte for byte.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn kind(&self) -> PictureKind {
        self.kind
    }

    /// How many pixels across the picture is.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// How many pixels down the picture is.
    pub fn height(&self) -> u32 {
        self.height
    }
}

/// A number written in a file with its most significant byte first.
fn number(bytes: &[u8], at: usize, length: usize) -> Option<u32> {
    let digits = bytes.get(at..at.checked_add(length)?)?;
    Some(
        digits
            .iter()
            .fold(0, |value, &byte| (value << 8) | u32::from(byte)),
    )
}

/// The size in pixels that a PNG file says it has. It is in its first
/// chunk, which is always the header, right after the eight bytes that
/// start the file: a length, the name `IHDR`, the width and the height.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((number(bytes, 16, 4)?, number(bytes, 20, 4)?))
}

/// What a JPEG file says about its pixels before it gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegFrame {
    pub width: u32,
    pub height: u32,
    /// How many numbers make one pixel: 1 for grays, 3 for colors, 4 for
    /// the four inks of a press.
    pub components: u8,
    /// How many bits each of those numbers has: 8, almost always.
    pub bits: u8,
}

/// What a JPEG file says about its pixels: `None` if the bytes are not
/// the start of one.
///
/// A JPEG file is a row of segments. Each starts with the byte `FF` and a
/// byte that says what it is, and most go on with their own length. What
/// is wanted is in the "start of frame" segment, which comes before the
/// pixels.
pub fn jpeg_frame(bytes: &[u8]) -> Option<JpegFrame> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        // Any number of `FF` bytes may come before the one that counts.
        while *bytes.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            // Segments that are only their two bytes.
            0x01 | 0xD0..=0xD8 => {}
            // The pixels, or the end of the file, with no frame before.
            0xD9 | 0xDA => return None,
            // A start of frame: after its length come a byte for the
            // depth, the height, the width and how many components.
            // (`C4`, `C8` and `CC` are in that range of numbers but are
            // other things.)
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                return Some(JpegFrame {
                    width: number(bytes, at + 5, 2)?,
                    height: number(bytes, at + 3, 2)?,
                    components: *bytes.get(at + 7)?,
                    bits: *bytes.get(at + 2)?,
                });
            }
            _ => {
                // The length counts its own two bytes.
                let length = usize::try_from(number(bytes, at, 2)?).ok()?;
                if length < 2 {
                    return None;
                }
                at = at.checked_add(length)?;
            }
        }
    }
}

/// How many pixels there are to an inch of a picture that does not say:
/// what screens, browsers and LibreOffice assume.
const PIXELS_PER_INCH: f64 = 96.0;

/// How many cells across a picture `width` pixels wide is at its natural
/// size: at least one.
pub fn natural_cols(width: u32) -> u16 {
    let cols = (f64::from(width) / PIXELS_PER_INCH * f64::from(CPI)).round();
    // In range: limited to what a `u16` holds just before.
    cols.clamp(1.0, f64::from(u16::MAX)) as u16
}

/// The paper a picture of `width` by `height` pixels takes when it is made
/// `cols` cells across: `(cols, rows)`, with the rows that keep its
/// proportions on paper, where a cell is taller than it is wide.
///
/// It never takes more than `most.0` cells across nor more than `most.1`
/// rows down: a picture too tall for that is made narrower. It always
/// takes at least one cell.
pub fn cells_for(width: u32, height: u32, cols: u16, most: (u16, u16)) -> (u8, u8) {
    let most_cols = most.0.clamp(1, u16::from(u8::MAX));
    let most_rows = most.1.clamp(1, u16::from(u8::MAX));
    // How many rows are as long as one column is wide, times the shape
    // of the picture: its rows for each of its columns.
    let rows_per_col =
        f64::from(LPI) / f64::from(CPI) * f64::from(height.max(1)) / f64::from(width.max(1));
    let mut cols = f64::from(cols.clamp(1, most_cols));
    let mut rows = (cols * rows_per_col).round().max(1.0);
    if rows > f64::from(most_rows) {
        rows = f64::from(most_rows);
        cols = (rows / rows_per_col)
            .round()
            .clamp(1.0, f64::from(most_cols));
    }
    // In range: both were just limited to what a `u8` holds.
    (cols as u8, rows as u8)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The start of a PNG file of a given size: enough to be taken for
    /// one. `filler` makes pictures of the same size different files.
    pub(crate) fn png(width: u32, height: u32, filler: u8) -> Vec<u8> {
        let mut bytes = PNG_START.to_vec();
        bytes.extend([0, 0, 0, 13]);
        bytes.extend(b"IHDR");
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0, filler]);
        bytes
    }

    /// The start of a JPEG file of a given size, with a segment of
    /// something else before the frame, as cameras write them.
    fn jpeg(width: u16, height: u16, frame: u8) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8];
        // An "application" segment, 16 bytes long with its length.
        bytes.extend([0xFF, 0xE0, 0, 16]);
        bytes.extend(b"JFIF\0");
        bytes.extend([1, 1, 0, 0, 1, 0, 1, 0, 0]);
        // A table, with a spare `FF` before its marker.
        bytes.extend([0xFF, 0xFF, 0xDB, 0, 4, 0, 0]);
        bytes.extend([0xFF, frame, 0, 11, 8]);
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend([3, 1, 0x22, 0]);
        bytes
    }

    #[test]
    fn a_formula_is_kept_as_the_text_it_was_written_with() {
        let formula = PictureData::of_formula("\\frac{a}{b}");
        assert_eq!(formula.kind(), PictureKind::Formula);
        assert_eq!(formula.formula(), Some("\\frac{a}{b}"));
        assert_eq!(formula.bytes(), b"\\frac{a}{b}");
        assert_eq!((formula.width(), formula.height()), (0, 0));
        // The same text is the same formula, and another text another.
        assert_eq!(formula.id(), PictureData::of_formula("\\frac{a}{b}").id());
        assert_ne!(formula.id(), PictureData::of_formula("\\frac{a}{c}").id());
        // A picture read from a file is never taken for a formula.
        let picture = PictureData::from_bytes(png(3, 2, 0)).unwrap();
        assert_eq!(picture.formula(), None);
        assert_eq!(PictureKind::Formula.name(), "formula");
        assert_eq!(PictureKind::Formula.extension(), "tex");
        assert_eq!(PictureKind::Formula.media_type(), "application/x-tex");
    }

    #[test]
    fn a_png_file_says_its_size() {
        let picture = PictureData::from_bytes(png(640, 480, 0)).unwrap();
        assert_eq!(picture.kind(), PictureKind::Png);
        assert_eq!((picture.width(), picture.height()), (640, 480));
        assert_eq!(picture.bytes(), png(640, 480, 0));
        assert_eq!(PictureKind::Png.name(), "PNG");
    }

    #[test]
    fn a_jpeg_file_says_its_size_in_its_frame_segment() {
        // The plain kind and the "progressive" kind, which cameras and
        // the web use.
        for frame in [0xC0, 0xC2] {
            let picture = PictureData::from_bytes(jpeg(4000, 3000, frame)).unwrap();
            assert_eq!(picture.kind(), PictureKind::Jpeg);
            assert_eq!((picture.width(), picture.height()), (4000, 3000));
        }
        assert_eq!(PictureKind::Jpeg.name(), "JPEG");
        // Three components of eight bits: colors.
        let frame = jpeg_frame(&jpeg(4000, 3000, 0xC0)).unwrap();
        assert_eq!((frame.components, frame.bits), (3, 8));
        assert_eq!(jpeg_frame(&png(4, 4, 0)), None);
        // How files of each kind are named and described.
        let kinds = [PictureKind::Png, PictureKind::Jpeg];
        assert_eq!(kinds.map(PictureKind::extension), ["png", "jpg"]);
        assert_eq!(
            kinds.map(PictureKind::media_type),
            ["image/png", "image/jpeg"]
        );
    }

    #[test]
    fn what_is_not_a_picture_is_not_taken_for_one() {
        assert_eq!(PictureData::from_bytes(Vec::new()), None);
        assert_eq!(PictureData::from_bytes(b"GIF89a....".to_vec()), None);
        assert_eq!(PictureData::from_bytes(b"hola, mundo".to_vec()), None);
        // Cut short, before the size.
        assert_eq!(
            PictureData::from_bytes(png(640, 480, 0)[..20].to_vec()),
            None
        );
        assert_eq!(
            PictureData::from_bytes(jpeg(64, 64, 0xC0)[..30].to_vec()),
            None
        );
        // With no size at all.
        assert_eq!(PictureData::from_bytes(png(0, 480, 0)), None);
        assert_eq!(PictureData::from_bytes(png(640, 0, 0)), None);
        // A JPEG whose pixels start with no frame before them, and one
        // with a table that is not its frame where the frame should be.
        assert_eq!(
            PictureData::from_bytes(vec![0xFF, 0xD8, 0xFF, 0xDA, 0, 2]),
            None
        );
        assert_eq!(PictureData::from_bytes(jpeg(64, 64, 0xC4)), None);
        // A segment that says it is shorter than its own length.
        assert_eq!(
            PictureData::from_bytes(vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 1]),
            None
        );
    }

    #[test]
    fn the_same_bytes_have_the_same_name_and_others_another() {
        let one = PictureData::from_bytes(png(10, 10, 1)).unwrap();
        let same = PictureData::from_bytes(png(10, 10, 1)).unwrap();
        let other = PictureData::from_bytes(png(10, 10, 2)).unwrap();
        assert_eq!(one.id(), same.id());
        assert_ne!(one.id(), other.id());
    }

    #[test]
    fn the_natural_size_takes_96_pixels_for_an_inch() {
        // An inch is ten cells across.
        assert_eq!(natural_cols(96), 10);
        assert_eq!(natural_cols(960), 100);
        assert_eq!(natural_cols(624), 65);
        // Never less than a cell.
        assert_eq!(natural_cols(1), 1);
        assert_eq!(natural_cols(0), 1);
    }

    #[test]
    fn rows_follow_the_shape_of_the_picture_on_paper() {
        let page = (65, 53);
        // A cell is 1/10 of an inch wide and 1/6 tall: a square picture
        // six tenths as many rows as columns.
        assert_eq!(cells_for(100, 100, 10, page), (10, 6));
        assert_eq!(cells_for(100, 100, 30, page), (30, 18));
        // Wide and tall ones.
        assert_eq!(cells_for(1920, 1080, 65, page), (65, 22));
        assert_eq!(cells_for(300, 600, 20, page), (20, 24));
        // Never wider than the page.
        assert_eq!(cells_for(1920, 1080, 200, page), (65, 22));
        // Too tall for a page: as many rows as there are, and narrower.
        assert_eq!(cells_for(100, 400, 40, page), (22, 53));
        // Never less than a cell either way.
        assert_eq!(cells_for(1000, 10, 3, page), (3, 1));
        assert_eq!(cells_for(10, 100_000, 3, page), (1, 53));
        assert_eq!(cells_for(100, 100, 0, page), (1, 1));
        // A page with no room is taken as one cell.
        assert_eq!(cells_for(100, 100, 10, (0, 0)), (1, 1));
    }
}
