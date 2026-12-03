//! Writing a document as a PDF file: the sheet, its text and its pictures.
//!
//! A PDF describes each page as a list of drawing orders: "use this font",
//! "go to this point", "show this text". Retro Writer already knows the
//! cell where every character goes (`retro_core::layout`), so exporting is
//! turning cells into points and writing the orders down.
//!
//! The typewriter makes it simple. Every PDF viewer has the four Courier
//! fonts built in, and in them every character is 0.6 of the font size
//! wide. At 12 points that is 7.2 points, a tenth of an inch: exactly one
//! cell. Lines are 12 points apart: one row. So nothing has to be measured,
//! and no font has to be carried inside the file.
//!
//! The price of built-in fonts is their alphabet: Western European letters
//! and the common typographic signs (`WinAnsiEncoding`, see `encode`). A
//! character outside it is shown as `?`, and the export says how many
//! there were.
//!
//! A picture goes into the file once, with all of its pixels, and each
//! page that shows it says where and how large: the cells it takes on the
//! sheet, turned into points. A JPEG file goes in as it is, because PDF
//! reads JPEG. A PNG file is opened and its pixels are packed again the
//! way PDF packs them, with nothing lost; if it has parts that can be seen
//! through, those go in a second picture, of grays, that says how solid
//! each pixel is.

mod formula;

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use retro_core::document::{Document, Format};
use retro_core::files::write_safely;
use retro_core::layout::Layout;
use retro_core::page::{CPI, LPI};
use retro_core::picture::{PictureData, PictureId, PictureKind, jpeg_frame};
use retro_picture::Pixels;

/// Points per inch: the unit PDF measures in.
const POINTS_PER_INCH: f32 = 72.0;
/// The size of the font, in points.
const FONT_SIZE: f32 = 12.0;
/// How far below the top of its row the baseline of a line is, in points:
/// four fifths of the row. Measured in the PDFs LibreOffice 24.2 makes of
/// our files, so that both PDFs of a document have their text in the same
/// place.
const BASELINE: f32 = 9.6;
/// The underline, also as LibreOffice draws it for this font: its middle
/// this far below the baseline, and this thick, in points.
const UNDERLINE_DROP: f32 = 1.9;
const UNDERLINE_WIDTH: f32 = 0.8;
/// How thick the rules of a table are, in points: the same hairline that
/// goes into the `.odt` file.
const TABLE_RULE_WIDTH: f32 = 0.5;

/// The four fonts, in the order of their names in the file: `F1` to `F4`.
const FONTS: [&str; 4] = [
    "Courier",
    "Courier-Bold",
    "Courier-Oblique",
    "Courier-BoldOblique",
];

/// A document turned into a PDF file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// The file.
    pub bytes: Vec<u8>,
    /// How many pages it has.
    pub pages: usize,
    /// How many characters the PDF fonts do not have. They are in the file
    /// as `?`.
    pub replaced: usize,
    /// How many pictures could not be put in the file, because the
    /// document does not have them or they are damaged. Their room is
    /// left empty.
    pub pictures_left_out: usize,
}

/// A picture as an object of the file: what it says about itself, and
/// its pixels the way the file keeps them.
struct Image {
    /// Width, height and kind of pixels, as the entries of a dictionary.
    about: String,
    /// The pixels: a whole JPEG file, or bytes packed with zlib.
    data: Vec<u8>,
    /// The same for the picture of grays that says how solid each pixel
    /// is, when there is one.
    mask: Option<(String, Vec<u8>)>,
}

/// Packs bytes the way `FlateDecode` unpacks them.
fn packed(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    // Writing into memory does not fail.
    let _ = encoder.write_all(bytes);
    encoder.finish().unwrap_or_default()
}

/// The text of a picture of the document that is a formula.
fn formula_source(document: &Document, id: PictureId) -> Option<&str> {
    document.picture_data(id)?.formula()
}

/// Makes a picture ready for the file. `None` if its pixels cannot be
/// read.
fn image_of(data: &PictureData) -> Option<Image> {
    // A JPEG of eight bits goes in untouched: nothing is lost, and the
    // file grows only by what the picture weighs.
    let frame = jpeg_frame(data.bytes()).filter(|frame| frame.bits == 8);
    let ink = frame.and_then(|frame| match frame.components {
        1 => Some("/DeviceGray"),
        3 => Some("/DeviceRGB"),
        // The four inks of a press. Programs that make these write the
        // amounts upside down, and `Decode` turns them back.
        4 => Some("/DeviceCMYK /Decode [1 0 1 0 1 0 1 0]"),
        _ => None,
    });
    if data.kind() == PictureKind::Jpeg
        && let (Some(frame), Some(ink)) = (frame, ink)
    {
        return Some(Image {
            about: format!(
                "/Width {} /Height {} /ColorSpace {ink} /BitsPerComponent 8 /Filter /DCTDecode",
                frame.width, frame.height
            ),
            data: data.bytes().to_vec(),
            mask: None,
        });
    }
    let pixels = Pixels::new(data).ok()?;
    let size = format!("/Width {} /Height {}", pixels.width, pixels.height);
    let ink = if pixels.is_gray {
        "/DeviceGray"
    } else {
        "/DeviceRGB"
    };
    Some(Image {
        about: format!("{size} /ColorSpace {ink} /BitsPerComponent 8 /Filter /FlateDecode"),
        data: packed(&pixels.colors),
        mask: pixels.alpha.map(|alpha| {
            let about =
                format!("{size} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode");
            (about, packed(&alpha))
        }),
    })
}

/// An object that is a picture: its dictionary, and its bytes between
/// `stream` and `endstream`.
fn image_object(about: &str, data: &[u8]) -> Vec<u8> {
    let mut object = format!(
        "<< /Type /XObject /Subtype /Image {about} /Length {} >>\nstream\n",
        data.len()
    )
    .into_bytes();
    object.extend_from_slice(data);
    object.extend_from_slice(b"\nendstream");
    object
}

/// Builds the PDF of a document. `title` is the name PDF viewers show for
/// it, usually the file's.
pub fn to_pdf(document: &Document, title: &str) -> Export {
    let layout = Layout::new(document);
    let pages = layout.page_count();

    // The pictures on the pages, each one once however many times it is
    // shown, in the order they appear. Each gets a number, from 1 up.
    let mut images: Vec<Image> = Vec::new();
    let mut numbers: HashMap<PictureId, usize> = HashMap::new();
    let mut left_out: Vec<PictureId> = Vec::new();
    for placed in layout.pictures() {
        let id = placed.picture.id;
        if numbers.contains_key(&id) || left_out.contains(&id) {
            continue;
        }
        // A formula is not an image: each page draws it with characters
        // and lines (see `formula.rs`). One that cannot be read leaves
        // its room empty, like an image that cannot.
        if let Some(source) = formula_source(document, id) {
            if retro_math::draw(source).is_err() {
                left_out.push(id);
            }
            continue;
        }
        match document.picture_data(id).and_then(|data| image_of(data)) {
            Some(image) => {
                images.push(image);
                numbers.insert(id, images.len());
            }
            None => left_out.push(id),
        }
    }

    let mut replaced = 0;
    let mut uses_symbol = false;
    let streams: Vec<String> = (0..pages)
        .map(|page| {
            let inked = (&mut replaced, &mut uses_symbol);
            page_stream(document, &layout, page, &numbers, inked)
        })
        .collect();

    let width = points(document.page.width_in * POINTS_PER_INCH);
    let height = points(document.page.height_in * POINTS_PER_INCH);

    // The file is a list of numbered objects that point to one another.
    // The first seven are always the same ones; then each page takes two,
    // itself and the stream of its drawing orders.
    const FIRST_PAGE: usize = 8;
    let kids: Vec<String> = (0..pages)
        .map(|page| format!("{} 0 R", FIRST_PAGE + 2 * page))
        .collect();
    let mut fonts: Vec<String> = (0..FONTS.len())
        .map(|font| format!("/F{} {} 0 R", font + 1, 3 + font))
        .collect();
    // The pictures come after the pages: each takes an object, and two
    // if it has a mask, which goes right after it.
    let mut next = FIRST_PAGE + 2 * pages;
    let mut pictures = Vec::new();
    let mut picture_objects: Vec<Vec<u8>> = Vec::new();
    for (index, image) in images.iter().enumerate() {
        pictures.push(format!("/Im{} {next} 0 R", index + 1));
        match &image.mask {
            Some((about, data)) => {
                let with_mask = format!("{} /SMask {} 0 R", image.about, next + 1);
                picture_objects.push(image_object(&with_mask, &image.data));
                picture_objects.push(image_object(about, data));
                next += 2;
            }
            None => {
                picture_objects.push(image_object(&image.about, &image.data));
                next += 1;
            }
        }
    }
    let pictures = if pictures.is_empty() {
        String::new()
    } else {
        format!(" /XObject << {} >>", pictures.join(" "))
    };
    // The font of the Greek letters and the signs of the formulas comes
    // last, and only in a document that uses it. It has an encoding of
    // its own, so none is said.
    if uses_symbol {
        fonts.push(format!("/{} {next} 0 R", formula::SYMBOL_FONT));
        picture_objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>".to_vec());
    }
    let mut objects: Vec<Vec<u8>> = vec![
        // 1: where a viewer starts reading.
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        // 2: the pages, with what all of them share: paper size, fonts
        // and pictures.
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} /MediaBox [0 0 {width} {height}] \
             /Resources << /Font << {} >>{pictures} >> >>",
            kids.join(" "),
            fonts.join(" ")
        )
        .into_bytes(),
    ];
    // 3 to 6: the fonts. Naming one of the standard fonts is enough.
    for name in FONTS {
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes(),
        );
    }
    // 7: about the file.
    objects.push(
        format!(
            "<< /Title {} /Producer (Retro Writer {}) >>",
            text_string(title),
            env!("CARGO_PKG_VERSION")
        )
        .into_bytes(),
    );
    for (page, stream) in streams.iter().enumerate() {
        let contents = FIRST_PAGE + 2 * page + 1;
        objects
            .push(format!("<< /Type /Page /Parent 2 0 R /Contents {contents} 0 R >>").into_bytes());
        objects.push(
            format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()).into_bytes(),
        );
    }
    objects.extend(picture_objects);

    Export {
        bytes: assemble(&objects),
        pages,
        replaced,
        pictures_left_out: left_out.len(),
    }
}

/// Writes the PDF of a document to `path`, through a temporary file so
/// that a failure half-way never leaves a damaged file behind. Returns the
/// export, for what there is to say about it.
pub fn save_pdf(document: &Document, title: &str, path: &Path) -> io::Result<Export> {
    let export = to_pdf(document, title);
    write_safely(path, &export.bytes)?;
    Ok(export)
}

/// The drawing orders of one page: its pictures, then all its text, its
/// underlines and the rules of its tables. `numbers` says under which
/// name the file knows each picture.
fn page_stream(
    document: &Document,
    layout: &Layout,
    page: usize,
    numbers: &HashMap<PictureId, usize>,
    (replaced, uses_symbol): (&mut usize, &mut bool),
) -> String {
    let area = document.page.text_area();
    let cell_width = POINTS_PER_INCH / CPI;
    let cell_height = POINTS_PER_INCH / LPI;
    let page_height = document.page.height_in * POINTS_PER_INCH;
    // PDF measures from the bottom-left corner of the paper, upwards.
    let x_of = |col: u16| f32::from(area.col + col) * cell_width;
    let baseline_of =
        |row: usize| page_height - (f32::from(area.row) + row as f32) * cell_height - BASELINE;

    let per_page = usize::from(layout.lines_per_page()).max(1);
    let lines = layout
        .lines()
        .iter()
        .filter(|line| line.row() / per_page == page);

    let mut text = String::new();
    let mut underlines = String::new();
    let mut font_in_use = None;
    for line in lines {
        let paragraph = &document.paragraphs()[line.paragraph];
        let y = baseline_of(line.row() % per_page);

        // Stretches of characters that sit in consecutive cells and share
        // a font are shown with one order. A justified line breaks into
        // several where its spaces were stretched.
        let mut runs: Vec<Run> = Vec::new();
        let mut push = |col: u16, font: usize, byte: u8| match runs.last_mut() {
            Some(run) if run.font == font && run.col + run.len() == col => run.bytes.push(byte),
            _ => runs.push(Run {
                col,
                font,
                bytes: vec![byte],
            }),
        };
        // Underlined stretches, as the first cell and the one after the last.
        let mut ruled: Vec<(u16, u16)> = Vec::new();

        // The bullet or the number of a list item, in the plain font.
        for (col, character) in (line.label_col()..area.cols).zip(line.label().chars()) {
            push(col, font_of(Format::default()), encode(character, replaced));
        }
        for offset in line.start..line.end {
            let col = line.col_of(offset);
            // Spaces that hang past the right margin, or past the side
            // of a table cell, are not on the paper.
            if col >= line.end_col() {
                break;
            }
            let format = paragraph.formats()[offset];
            push(
                col,
                font_of(format),
                encode(paragraph.chars()[offset], replaced),
            );
            if format.underline {
                // A stretched space is underlined all along.
                let after = col
                    .saturating_add(line.cells_of(offset))
                    .min(line.end_col());
                match ruled.last_mut() {
                    Some(last) if last.1 == col => last.1 = after,
                    _ => ruled.push((col, after)),
                }
            }
        }

        for run in runs {
            if font_in_use != Some(run.font) {
                text.push_str(&format!("/F{} {} Tf\n", run.font + 1, points(FONT_SIZE)));
                font_in_use = Some(run.font);
            }
            // `Tm` says where, `Tj` shows the text there.
            text.push_str(&format!(
                "1 0 0 1 {} {} Tm {} Tj\n",
                points(x_of(run.col)),
                points(y),
                literal(&run.bytes)
            ));
        }
        for (from, after) in ruled {
            let rule = points(y - UNDERLINE_DROP);
            // `m` moves the pen, `l` draws a line to a point, `S` inks it.
            underlines.push_str(&format!(
                "{} {rule} m {} {rule} l S\n",
                points(x_of(from)),
                points(x_of(after))
            ));
        }
    }

    // The rules of the tables. On screen each takes a whole cell; on paper
    // it is a thin line through the middle of those cells.
    let mut rules = String::new();
    let middle_of = |col: u16| x_of(col) + cell_width / 2.0;
    let across_at =
        |row: usize| page_height - (f32::from(area.row) + row as f32 + 0.5) * cell_height;
    for table_row in layout.table_rows() {
        if table_row.top / per_page != page {
            continue;
        }
        let cols = table_row.rule_cols();
        let (Some(&left), Some(&right)) = (cols.first(), cols.last()) else {
            continue;
        };
        let top = table_row.top % per_page;
        // A row taller than a page runs off this one: its rules stop at
        // the end of the text area.
        let under = (top + 1 + table_row.height).min(per_page);
        let mut line = |from: (f32, f32), to: (f32, f32)| {
            rules.push_str(&format!(
                "{} {} m {} {} l S\n",
                points(from.0),
                points(from.1),
                points(to.0),
                points(to.1)
            ));
        };
        // The rule above the row; the one under it when the row is the
        // last of its table or of its page; and those that go down, as
        // far as the rule under the row, which may be that of the next.
        let mut across = vec![across_at(top)];
        if table_row.closed {
            across.push(across_at(under));
        }
        for y in across {
            line((middle_of(left), y), (middle_of(right), y));
        }
        for &col in &cols {
            let x = middle_of(col);
            line((x, across_at(top)), (x, across_at(under)));
        }
    }

    // The pictures, each stretched over the cells it takes. A picture is
    // one unit square to PDF: `cm` says how wide and tall to make it and
    // where its bottom-left corner goes, and `Do` draws it. `q` and `Q`
    // keep that from reaching anything else.
    let mut pictures = String::new();
    let mut strokes = String::new();
    for placed in layout.pictures() {
        if placed.top / per_page != page {
            continue;
        }
        let top = (f32::from(area.row) + (placed.top % per_page) as f32) * cell_height;
        // A formula: its characters and its lines, cell by cell.
        let drawing = formula_source(document, placed.picture.id)
            .and_then(|source| retro_math::draw(source).ok());
        if let Some(drawing) = drawing {
            let corner = (x_of(placed.col), page_height - top);
            let cell = (cell_width, cell_height);
            let inked = formula::ink(&drawing, corner.0, corner.1, cell, replaced);
            text.push_str(&inked.text);
            strokes.push_str(&inked.strokes);
            *uses_symbol |= inked.uses_symbol;
            continue;
        }
        let Some(number) = numbers.get(&placed.picture.id) else {
            continue;
        };
        let rows = f32::from(placed.picture.rows);
        pictures.push_str(&format!(
            "q {} 0 0 {} {} {} cm /Im{number} Do Q\n",
            points(f32::from(placed.picture.cols) * cell_width),
            points(rows * cell_height),
            points(x_of(placed.col)),
            points(page_height - top - rows * cell_height),
        ));
    }

    let mut stream = pictures;
    if !text.is_empty() {
        // Text orders go between `BT` (begin text) and `ET` (end text).
        stream.push_str(&format!("BT\n{text}ET\n"));
    }
    if !underlines.is_empty() {
        stream.push_str(&format!("{} w\n{underlines}", points(UNDERLINE_WIDTH)));
    }
    if !rules.is_empty() {
        stream.push_str(&format!("{} w\n{rules}", points(TABLE_RULE_WIDTH)));
    }
    if !strokes.is_empty() {
        // `1 J` gives lines round ends, so that those of neighboring
        // cells join; `q` and `Q` keep that from reaching anything else.
        stream.push_str(&format!(
            "q {} w 1 J\n{strokes}Q\n",
            points(formula::STROKE_WIDTH)
        ));
    }
    stream
}

/// Characters shown with one order: same font, one cell after another.
struct Run {
    /// The cell of the first character, counted from the left margin.
    col: u16,
    /// Which of `FONTS`.
    font: usize,
    /// The characters, as the font numbers them.
    bytes: Vec<u8>,
}

impl Run {
    fn len(&self) -> u16 {
        u16::try_from(self.bytes.len()).unwrap_or(u16::MAX)
    }
}

/// The font for a format, as a place in `FONTS`. Underline is not a font:
/// it is a line drawn under the text.
fn font_of(format: Format) -> usize {
    usize::from(format.bold) + 2 * usize::from(format.italic)
}

/// The number the PDF fonts give a character (`WinAnsiEncoding`, which is
/// the Windows code page 1252). Characters they do not have become `?` and
/// are counted in `replaced`.
fn encode(character: char, replaced: &mut usize) -> u8 {
    let code = u32::from(character);
    let byte = match character {
        // ASCII and the Latin-1 letters have their Unicode numbers.
        ' '..='~' | '\u{a0}'..='\u{ff}' => Some(code as u8),
        '€' => Some(0x80),
        '‚' => Some(0x82),
        'ƒ' => Some(0x83),
        '„' => Some(0x84),
        '…' => Some(0x85),
        '†' => Some(0x86),
        '‡' => Some(0x87),
        'ˆ' => Some(0x88),
        '‰' => Some(0x89),
        'Š' => Some(0x8a),
        '‹' => Some(0x8b),
        'Œ' => Some(0x8c),
        'Ž' => Some(0x8e),
        '‘' => Some(0x91),
        '’' => Some(0x92),
        '“' => Some(0x93),
        '”' => Some(0x94),
        '•' => Some(0x95),
        '–' => Some(0x96),
        '—' => Some(0x97),
        '˜' => Some(0x98),
        '™' => Some(0x99),
        'š' => Some(0x9a),
        '›' => Some(0x9b),
        'œ' => Some(0x9c),
        'ž' => Some(0x9e),
        'Ÿ' => Some(0x9f),
        _ => None,
    };
    byte.unwrap_or_else(|| {
        *replaced += 1;
        b'?'
    })
}

/// Text to show, the way PDF writes it: between parentheses. Parentheses
/// and backslashes inside are marked with a backslash, and anything that is
/// not plain ASCII is written as a backslash and its number in octal.
fn literal(bytes: &[u8]) -> String {
    let mut text = String::from("(");
    for &byte in bytes {
        match byte {
            b'(' | b')' | b'\\' => {
                text.push('\\');
                text.push(char::from(byte));
            }
            b' '..=b'~' => text.push(char::from(byte)),
            _ => text.push_str(&format!("\\{byte:03o}")),
        }
    }
    text.push(')');
    text
}

/// Text about the file, such as its title: in UTF-16 written as
/// hexadecimal digits, which holds any character.
fn text_string(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        hex.push_str(&format!("{unit:04X}"));
    }
    hex.push('>');
    hex
}

/// A measure in points with at most two decimals: `72`, `710.4`, `7.2`.
fn points(value: f32) -> String {
    let number = format!("{value:.2}");
    let number = number.trim_end_matches('0').trim_end_matches('.');
    number.to_string()
}

/// Puts the numbered objects together into a file: a header, the objects,
/// and a table that says at which byte each object starts, so that a viewer
/// can jump to any of them without reading the rest.
fn assemble(objects: &[Vec<u8>]) -> Vec<u8> {
    // The second line holds four bytes above 127, which tells programs
    // that move files around to treat this one as binary.
    let mut file = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(file.len());
        file.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        file.extend_from_slice(object);
        file.extend_from_slice(b"\nendobj\n");
    }

    let table_at = file.len();
    let count = objects.len() + 1;
    // Each row of the table is exactly 20 bytes. Object 0 is never used.
    file.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        file.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    file.extend_from_slice(
        format!(
            "trailer\n<< /Size {count} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{table_at}\n%%EOF\n"
        )
        .as_bytes(),
    );
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use retro_core::document::{Alignment, Attribute, List, TextPosition};
    use retro_core::page::PageSetup;

    fn document(text: &str) -> Document {
        Document::from_text(PageSetup::letter(), text)
    }

    /// Gives a format to the characters `from..to` of a paragraph.
    fn format(document: &mut Document, paragraph: usize, from: usize, to: usize, what: Attribute) {
        let start = TextPosition::new(paragraph, from);
        let end = TextPosition::new(paragraph, to);
        for change in document.formatting(start, end, what, true) {
            document.apply(change);
        }
    }

    fn align(document: &mut Document, paragraph: usize, alignment: Alignment) {
        for change in document.aligning(paragraph, paragraph, alignment) {
            document.apply(change);
        }
    }

    fn list(document: &mut Document, first: usize, last: usize, kind: List) {
        for change in document.listing(first, last, Some(kind)) {
            document.apply(change);
        }
    }

    /// The file as text. Ours is ASCII but for four bytes of its second line.
    fn text_of(export: &Export) -> String {
        String::from_utf8_lossy(&export.bytes).into_owned()
    }

    /// The drawing orders of every page, one string per page.
    fn streams(export: &Export) -> Vec<String> {
        let text = text_of(export);
        text.split("stream\n")
            .skip(1)
            .step_by(2)
            .map(|part| part.to_string())
            .collect()
    }

    /// The lines of a page's orders that show text or draw.
    fn orders(document: &Document) -> Vec<String> {
        let export = to_pdf(document, "prueba");
        streams(&export)[0]
            .lines()
            .map(str::to_string)
            .filter(|line| !matches!(line.as_str(), "BT" | "ET" | "end"))
            .collect()
    }

    #[test]
    fn text_starts_one_inch_in_and_lines_are_a_sixth_of_an_inch_apart() {
        // Letter paper is 612 x 792 points and its margins are 72. The
        // first baseline is 9.6 points below the top margin.
        assert_eq!(
            orders(&document("Hola mundo\n\nTercera")),
            [
                "/F1 12 Tf",
                "1 0 0 1 72 710.4 Tm (Hola mundo) Tj",
                "1 0 0 1 72 686.4 Tm (Tercera) Tj",
            ]
        );
    }

    #[test]
    fn the_file_is_a_well_formed_pdf() {
        let export = to_pdf(&document("Hola"), "carta");
        let text = text_of(&export);
        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert_eq!((export.pages, export.replaced), (1, 0));
        assert!(text.contains("/MediaBox [0 0 612 792]"));
        assert!(text.contains("/Kids [8 0 R] /Count 1 "));
        assert!(text.contains("/F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R"));
        assert!(text.contains("/BaseFont /Courier-BoldOblique /Encoding /WinAnsiEncoding"));
        // "carta" in UTF-16.
        assert!(text.contains("/Title <FEFF00630061007200740061>"));

        // The table at the end says where each object starts. Viewers
        // trust it, so every entry is checked against the file itself.
        let bytes = &export.bytes;
        let table_at: usize = text
            .rsplit("startxref\n")
            .next()
            .and_then(|rest| rest.lines().next())
            .and_then(|number| number.parse().ok())
            .unwrap();
        let table = String::from_utf8_lossy(&bytes[table_at..]).into_owned();
        let mut rows = table.lines();
        assert_eq!(rows.next(), Some("xref"));
        assert_eq!(rows.next(), Some("0 10"));
        assert_eq!(rows.next(), Some("0000000000 65535 f "));
        for number in 1..10 {
            let row = rows.next().unwrap();
            assert!(row.ends_with(" 00000 n "), "{row}");
            let offset: usize = row[..10].parse().unwrap();
            let start = format!("{number} 0 obj\n");
            assert!(
                bytes[offset..].starts_with(start.as_bytes()),
                "object {number}"
            );
        }
        assert_eq!(rows.next(), Some("trailer"));
        // And each stream is as long as it says.
        let stream = &streams(&export)[0];
        let body = stream.strip_suffix("end").unwrap();
        assert!(text.contains(&format!("<< /Length {} >>", body.len())));
    }

    #[test]
    fn each_format_has_its_font_and_underline_is_a_line() {
        let mut doc = document("uno dos tres cuatro");
        format(&mut doc, 0, 4, 7, Attribute::Bold);
        format(&mut doc, 0, 8, 12, Attribute::Italic);
        format(&mut doc, 0, 13, 19, Attribute::Bold);
        format(&mut doc, 0, 13, 19, Attribute::Italic);
        format(&mut doc, 0, 4, 12, Attribute::Underline);
        assert_eq!(
            orders(&doc),
            [
                "/F1 12 Tf",
                "1 0 0 1 72 710.4 Tm (uno ) Tj",
                "/F2 12 Tf",
                "1 0 0 1 100.8 710.4 Tm (dos) Tj",
                // The space between two formats takes the plain font again.
                "/F1 12 Tf",
                "1 0 0 1 122.4 710.4 Tm ( ) Tj",
                "/F3 12 Tf",
                "1 0 0 1 129.6 710.4 Tm (tres) Tj",
                "/F1 12 Tf",
                "1 0 0 1 158.4 710.4 Tm ( ) Tj",
                "/F4 12 Tf",
                "1 0 0 1 165.6 710.4 Tm (cuatro) Tj",
                // One line under "dos tres", space included: 8 cells.
                "0.8 w",
                "100.8 708.5 m 158.4 708.5 l S",
            ]
        );
    }

    /// A document that starts with a table of two columns whose cells
    /// hold `cells` in reading order, followed by the paragraph "fin".
    fn table(cells: &[&str]) -> Document {
        let mut doc = document("fin");
        let start = TextPosition::new(0, 0);
        for change in doc
            .table_insertion(start, &[29, 29], cells.len() / 2)
            .changes
        {
            doc.apply(change);
        }
        for (index, text) in cells.iter().enumerate() {
            for (offset, character) in text.chars().enumerate() {
                doc.insert_char(TextPosition::new(index, offset), character);
            }
        }
        doc
    }

    #[test]
    fn a_table_is_its_text_in_its_cells_and_thin_rules_through_the_middle_of_theirs() {
        // On the grid: a rule on row 0, the text on row 1, a rule on row
        // 2, and "fin" on row 3. Across: rules on columns 0, 32 and 64,
        // and the text of the cells from columns 2 and 34.
        assert_eq!(
            orders(&table(&["a", "b"])),
            [
                "/F1 12 Tf",
                "1 0 0 1 86.4 698.4 Tm (a) Tj",
                "1 0 0 1 316.8 698.4 Tm (b) Tj",
                "1 0 0 1 72 674.4 Tm (fin) Tj",
                "0.5 w",
                // Across, half a row down from the top of rows 0 and 2.
                "75.6 714 m 536.4 714 l S",
                "75.6 690 m 536.4 690 l S",
                // Down, through the middle of the three columns of rules.
                "75.6 714 m 75.6 690 l S",
                "306 714 m 306 690 l S",
                "536.4 714 m 536.4 690 l S",
            ]
        );

        // Two rows share the rule between them: it is drawn once.
        let lines: Vec<String> = orders(&table(&["a", "b", "c", "d"]))
            .into_iter()
            .filter(|order| order.ends_with("l S"))
            .collect();
        assert_eq!(
            lines,
            [
                "75.6 714 m 536.4 714 l S",
                "75.6 714 m 75.6 690 l S",
                "306 714 m 306 690 l S",
                "536.4 714 m 536.4 690 l S",
                "75.6 690 m 536.4 690 l S",
                "75.6 666 m 536.4 666 l S",
                "75.6 690 m 75.6 666 l S",
                "306 690 m 306 666 l S",
                "536.4 690 m 536.4 666 l S",
            ]
        );

        // Underlined text in a cell: its line, and then the rules.
        let mut doc = table(&["a", "b"]);
        format(&mut doc, 1, 0, 1, Attribute::Underline);
        let orders = orders(&doc);
        let widths: Vec<&String> = orders
            .iter()
            .filter(|order| order.ends_with(" w"))
            .collect();
        assert_eq!(widths, ["0.8 w", "0.5 w"]);
        assert!(orders.contains(&"316.8 696.5 m 324 696.5 l S".to_string()));
    }

    #[test]
    fn the_rules_of_a_table_are_drawn_on_the_page_of_each_row() {
        // 52 lines and a table of two rows: there is no room on the first
        // page for a row and the rule under it, so the table is on the
        // second, from its top.
        let mut doc = document(&vec!["x"; 53].join("\n"));
        let start = TextPosition::new(52, 0);
        for change in doc.table_insertion(start, &[29, 29], 2).changes {
            doc.apply(change);
        }
        let export = to_pdf(&doc, "prueba");
        assert_eq!(export.pages, 2);
        let pages = streams(&export);
        assert!(!pages[0].contains(" l S"));
        assert_eq!(pages[1].matches(" l S").count(), 9);
        assert!(pages[1].contains("75.6 714 m 536.4 714 l S"));
    }

    #[test]
    fn alignment_puts_each_line_in_its_cell() {
        let mut doc = document("centro\nderecha");
        align(&mut doc, 0, Alignment::Center);
        align(&mut doc, 1, Alignment::Right);
        // 65 cells of text area: 59 are free around "centro", 30 of them
        // on the left; "derecha" ends at the right margin, cell 65.
        assert_eq!(
            orders(&doc),
            [
                "/F1 12 Tf",
                "1 0 0 1 288 710.4 Tm (centro) Tj",
                "1 0 0 1 489.6 698.4 Tm (derecha) Tj",
            ]
        );
    }

    #[test]
    fn a_justified_line_is_shown_piece_by_piece() {
        // 70 characters: the first line holds "aaaa " thirteen times, 64
        // cells without its last space, and one cell is left to give away.
        let mut doc = document(&"aaaa ".repeat(14));
        align(&mut doc, 0, Alignment::Justified);
        format(&mut doc, 0, 0, 70, Attribute::Underline);
        let orders = orders(&doc);
        // Two pieces on the first line, split where a space was stretched;
        // the last line of the paragraph is not stretched.
        let shown: Vec<&String> = orders
            .iter()
            .filter(|order| order.ends_with("Tj"))
            .collect();
        assert_eq!(shown.len(), 3);
        let pieces: usize = shown[..2]
            .iter()
            .map(|order| order.matches("aaaa").count())
            .sum();
        assert_eq!(pieces, 13);
        assert!(shown[0].starts_with("1 0 0 1 72 710.4 Tm (aaaa "));
        assert!(shown[1].ends_with("aaaa) Tj"));
        assert_eq!(shown[2], "1 0 0 1 72 698.4 Tm (aaaa ) Tj");
        // The underline runs unbroken from margin to margin, through the
        // stretched space: 65 cells, from 72 to 540 points.
        assert!(orders.contains(&"72 708.5 m 540 708.5 l S".to_string()));
    }

    #[test]
    fn list_items_carry_their_bullet_or_number() {
        let mut doc = document("uno\ndos\ntres");
        list(&mut doc, 0, 0, List::Bullets);
        list(&mut doc, 1, 2, List::Numbers);
        format(&mut doc, 0, 0, 3, Attribute::Bold);
        // Text starts 5 cells in; the label ends one cell before it. The
        // bullet is character 225 (octal) of the font. A label is never
        // bold, even when its item is.
        assert_eq!(
            orders(&doc),
            [
                "/F1 12 Tf",
                "1 0 0 1 93.6 710.4 Tm (\\225) Tj",
                "/F2 12 Tf",
                "1 0 0 1 108 710.4 Tm (uno) Tj",
                "/F1 12 Tf",
                "1 0 0 1 86.4 698.4 Tm (1.) Tj",
                "1 0 0 1 108 698.4 Tm (dos) Tj",
                "1 0 0 1 86.4 686.4 Tm (2.) Tj",
                "1 0 0 1 108 686.4 Tm (tres) Tj",
            ]
        );
    }

    #[test]
    fn letters_with_accents_and_signs_are_written_by_number() {
        let orders = orders(&document("año (1) \\ ¿qué? «sí» — 5 € • fin"));
        assert_eq!(
            orders[1],
            "1 0 0 1 72 710.4 Tm (a\\361o \\(1\\) \\\\ \\277qu\\351? \\253s\\355\\273 \\227 5 \\200 \\225 fin) Tj"
        );
    }

    #[test]
    fn characters_the_fonts_lack_become_question_marks_and_are_counted() {
        let export = to_pdf(&document("alfa α y beta β → fin"), "x");
        assert_eq!(export.replaced, 3);
        assert!(streams(&export)[0].contains("(alfa ? y beta ? ? fin) Tj"));
        assert_eq!(to_pdf(&document("todo en orden"), "x").replaced, 0);
    }

    #[test]
    fn every_sheet_is_a_page() {
        // 54 lines fit on a sheet; 60 paragraphs make two.
        let text: Vec<String> = (1..=60).map(|number| format!("linea {number}")).collect();
        let export = to_pdf(&document(&text.join("\n")), "largo");
        assert_eq!(export.pages, 2);
        let file = text_of(&export);
        assert!(file.contains("/Kids [8 0 R 10 0 R] /Count 2 "));
        assert!(file.contains("<< /Type /Page /Parent 2 0 R /Contents 11 0 R >>"));
        let streams = streams(&export);
        assert_eq!(streams.len(), 2);
        // The last line of the first page sits just above the bottom
        // margin, and the next one starts the second page at the top.
        assert!(streams[0].contains("1 0 0 1 72 74.4 Tm (linea 54) Tj"));
        assert!(!streams[0].contains("linea 55"));
        assert!(streams[1].contains("1 0 0 1 72 710.4 Tm (linea 55) Tj"));
    }

    #[test]
    fn an_empty_document_is_one_blank_page() {
        let export = to_pdf(&document(""), "");
        assert_eq!((export.pages, export.replaced), (1, 0));
        assert_eq!(streams(&export), ["end"]);
        assert!(text_of(&export).contains("<< /Length 0 >>"));
    }

    #[test]
    fn spaces_that_hang_past_the_margin_are_not_drawn() {
        // 65 letters fill the line; the space after them hangs in the margin.
        let text = format!("{} b", "a".repeat(65));
        let orders = orders(&document(&text));
        assert_eq!(
            orders[1],
            format!("1 0 0 1 72 710.4 Tm ({}) Tj", "a".repeat(65))
        );
        assert_eq!(orders[2], "1 0 0 1 72 698.4 Tm (b) Tj");
    }

    #[test]
    fn saving_writes_the_same_bytes_to_disk() {
        let folder = std::env::temp_dir().join(format!("retro-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("carta.pdf");
        let doc = document("Hola");
        let export = save_pdf(&doc, "carta", &path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), export.bytes);
        assert_eq!(export, to_pdf(&doc, "carta"));
        assert!(save_pdf(&doc, "carta", &folder.join("no").join("x.pdf")).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // ----- Pictures -----

    use retro_core::document::{Change, ParagraphStyle};
    use retro_core::picture::Picture;
    use std::sync::Arc;

    /// Gives paragraph `index` the picture with the given bytes, `size.0`
    /// cells across and `size.1` rows down.
    fn picture(document: &mut Document, index: usize, bytes: Vec<u8>, size: (u8, u8)) {
        let data = PictureData::from_bytes(bytes).expect("the bytes of a picture");
        let id = document.add_picture(Arc::new(data));
        let style = document.paragraphs()[index].style();
        document.apply(Change::Restyle {
            paragraph: index,
            from: style,
            to: ParagraphStyle {
                picture: Some(Picture {
                    id,
                    cols: size.0,
                    rows: size.1,
                }),
                ..style
            },
        });
    }

    /// Gives paragraph `index` a formula, with the size of its drawing.
    fn formula(document: &mut Document, index: usize, source: &str) {
        let (cols, rows) = match retro_math::draw(source) {
            Ok(drawing) => (drawing.cols() as u8, drawing.rows().len() as u8),
            // One that cannot be drawn still takes a room.
            Err(_) => (4, 2),
        };
        let id = document.add_picture(Arc::new(PictureData::of_formula(source)));
        let style = document.paragraphs()[index].style();
        document.apply(Change::Restyle {
            paragraph: index,
            from: style,
            to: ParagraphStyle {
                picture: Some(Picture { id, cols, rows }),
                ..style
            },
        });
    }

    /// The bytes of a PNG file whose pixels `color` gives.
    fn png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let pixels = image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(color(x, y)));
        let mut bytes = io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    /// The start of a JPEG file of 300 by 200 pixels, with as many
    /// components as said: enough to go into a PDF, which does not open it.
    fn jpeg(components: u8) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 200, 1, 44, components];
        bytes.extend(b"...and the rest of the file");
        bytes
    }

    /// The bytes of `packed` unpacked again.
    fn unpacked(bytes: &[u8]) -> Vec<u8> {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(bytes)
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    /// The bytes of the stream of the object whose dictionary has `mark`.
    fn stream_with<'file>(export: &'file Export, mark: &str) -> &'file [u8] {
        let find = |from: usize, what: &[u8]| {
            export.bytes[from..]
                .windows(what.len())
                .position(|window| window == what)
                .map(|at| from + at)
        };
        let dictionary = find(0, mark.as_bytes()).expect("an object with the mark");
        let start = find(dictionary, b"stream\n").unwrap() + "stream\n".len();
        let text = String::from_utf8_lossy(&export.bytes[dictionary..start]);
        let length: usize = text
            .split("/Length ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|number| number.parse().ok())
            .expect("a length");
        &export.bytes[start..start + length]
    }

    #[test]
    fn a_picture_is_drawn_over_the_cells_it_takes() {
        let mut doc = document("pie\nfin");
        picture(&mut doc, 0, jpeg(3), (10, 6));
        let export = to_pdf(&doc, "prueba");
        // Ten cells of 7.2 points by six rows of 12, with its bottom-left
        // corner one inch in and six rows under the top margin: 792 - 72
        // - 72 points up from the bottom of the sheet.
        let lines = orders(&doc);
        assert_eq!(lines[0], "q 72 0 0 72 72 648 cm /Im1 Do Q");
        // Its caption is on the row under it, and the text goes on.
        assert_eq!(lines[2], "1 0 0 1 72 638.4 Tm (pie) Tj");
        assert_eq!(lines[3], "1 0 0 1 72 626.4 Tm (fin) Tj");
        // The pages know the picture by that name: the object after the
        // one page and its orders.
        let text = text_of(&export);
        assert!(text.contains("/Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >> /XObject << /Im1 10 0 R >> >>"), "{text}");
        assert!(text.contains("10 0 obj\n<< /Type /XObject /Subtype /Image /Width 300 /Height 200 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length"));
        assert_eq!(export.pictures_left_out, 0);

        // Where the alignment of its paragraph puts it: 55 cells are free.
        align(&mut doc, 0, Alignment::Right);
        assert_eq!(orders(&doc)[0], "q 72 0 0 72 468 648 cm /Im1 Do Q");
        // A document without pictures says nothing about them.
        let plain = text_of(&to_pdf(&document("hola"), "prueba"));
        assert!(!plain.contains("XObject") && !plain.contains("Do Q"));
    }

    #[test]
    fn a_jpeg_file_goes_in_as_it_is() {
        let mut doc = document("pie");
        picture(&mut doc, 0, jpeg(3), (10, 6));
        let export = to_pdf(&doc, "prueba");
        assert_eq!(stream_with(&export, "/DCTDecode"), jpeg(3));
        // Grays and the four inks of a press say so.
        for (components, ink) in [
            (1, "/ColorSpace /DeviceGray /BitsPerComponent 8"),
            (
                4,
                "/ColorSpace /DeviceCMYK /Decode [1 0 1 0 1 0 1 0] /BitsPerComponent 8",
            ),
        ] {
            let mut doc = document("pie");
            picture(&mut doc, 0, jpeg(components), (10, 6));
            let text = text_of(&to_pdf(&doc, "prueba"));
            assert!(text.contains(ink), "{components}: {text}");
        }
    }

    #[test]
    fn a_png_file_is_opened_and_its_pixels_packed_again() {
        // Red on the left and blue on the right, two rows of them.
        let halves = |x, _| {
            if x == 0 {
                [200, 30, 30, 255]
            } else {
                [20, 40, 220, 255]
            }
        };
        let mut doc = document("pie");
        picture(&mut doc, 0, png(2, 2, halves), (10, 6));
        let export = to_pdf(&doc, "prueba");
        let text = text_of(&export);
        assert!(text.contains("/Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length"));
        assert!(!text.contains("/SMask"));
        let pixels = unpacked(stream_with(&export, "/Width 2 /Height 2"));
        assert_eq!(pixels, [200, 30, 30, 20, 40, 220, 200, 30, 30, 20, 40, 220]);
    }

    #[test]
    fn what_can_be_seen_through_goes_in_a_mask() {
        let clear = |x, _| if x == 0 { [0, 0, 0, 0] } else { [9, 9, 9, 255] };
        let mut doc = document("pie");
        picture(&mut doc, 0, png(2, 1, clear), (10, 6));
        let export = to_pdf(&doc, "prueba");
        let text = text_of(&export);
        // The picture points to its mask, which is the object after it.
        assert!(
            text.contains(
                "/DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /SMask 11 0 R /Length"
            ),
            "{text}"
        );
        assert!(text.contains(
            "11 0 obj\n<< /Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceGray"
        ));
        assert_eq!(unpacked(stream_with(&export, "/DeviceGray")), [0, 255]);
        assert_eq!(unpacked(stream_with(&export, "/SMask")), [0, 0, 0, 9, 9, 9]);
    }

    #[test]
    fn a_picture_shown_twice_is_in_the_file_once() {
        let mut doc = document("uno\ndos\ntres");
        picture(&mut doc, 0, jpeg(3), (10, 6));
        picture(&mut doc, 1, png(1, 1, |_, _| [5, 5, 5, 255]), (4, 2));
        picture(&mut doc, 2, jpeg(3), (20, 12));
        let export = to_pdf(&doc, "prueba");
        let text = text_of(&export);
        assert!(
            text.contains("/XObject << /Im1 10 0 R /Im2 11 0 R >>"),
            "{text}"
        );
        assert_eq!(text.matches("/Subtype /Image").count(), 2);
        let lines = orders(&doc);
        let drawn: Vec<&String> = lines.iter().filter(|line| line.ends_with("Do Q")).collect();
        assert_eq!(
            drawn,
            [
                "q 72 0 0 72 72 648 cm /Im1 Do Q",
                "q 28.8 0 0 24 72 612 cm /Im2 Do Q",
                "q 144 0 0 144 72 456 cm /Im1 Do Q",
            ]
        );
    }

    #[test]
    fn a_picture_on_a_later_page_is_drawn_there() {
        // Fifty lines, and a picture that does not fit under them.
        let mut doc = document(&"x\n".repeat(50));
        picture(&mut doc, 50, jpeg(3), (10, 6));
        let export = to_pdf(&doc, "prueba");
        assert_eq!(export.pages, 2);
        let pages = streams(&export);
        assert!(!pages[0].contains("Do Q"));
        assert!(
            pages[1].starts_with("q 72 0 0 72 72 648 cm /Im1 Do Q\n"),
            "{}",
            pages[1]
        );
        // Two pages take objects 8 to 11; the picture is the twelfth.
        assert!(text_of(&export).contains("/XObject << /Im1 12 0 R >>"));
    }

    #[test]
    fn a_picture_that_cannot_be_read_leaves_its_room_empty_and_is_counted() {
        // One the document only names, and one that is damaged.
        let mut doc = document("uno\ndos\nfin");
        let style = doc.paragraphs()[0].style();
        let missing = Picture {
            id: retro_core::picture::PictureId(7),
            cols: 10,
            rows: 6,
        };
        doc.apply(Change::Restyle {
            paragraph: 0,
            from: style,
            to: ParagraphStyle {
                picture: Some(missing),
                ..style
            },
        });
        let whole = png(40, 40, |_, _| [1, 2, 3, 255]);
        picture(&mut doc, 1, whole[..60].to_vec(), (10, 6));
        let export = to_pdf(&doc, "prueba");
        assert_eq!(export.pictures_left_out, 2);
        let text = text_of(&export);
        assert!(!text.contains("XObject") && !text.contains("Do Q"));
        // The text is where it would be with the pictures there.
        assert!(text.contains("1 0 0 1 72 638.4 Tm (uno) Tj"));
        assert!(text.contains("1 0 0 1 72 554.4 Tm (dos) Tj"));
    }
    // ----- Formulas -----

    /// The orders of a document that is a formula with the caption `(1)`
    /// and a line after it.
    fn formula_orders(source: &str) -> (Vec<String>, Export) {
        let mut doc = document("(1)\nfin");
        formula(&mut doc, 0, source);
        (orders(&doc), to_pdf(&doc, "prueba"))
    }

    #[test]
    fn a_formula_is_its_characters_in_their_cells_and_a_line_for_its_bar() {
        // Drawn in five cells by three rows:
        //     a
        // x = ─
        //     b
        let (lines, export) = formula_orders("x = \\frac{a}{b}");
        assert_eq!(
            lines,
            [
                // The text of the document: the caption, under the three
                // rows of the formula, and the line after it.
                "/F1 12 Tf",
                "1 0 0 1 72 674.4 Tm (\\(1\\)) Tj",
                "1 0 0 1 72 662.4 Tm (fin) Tj",
                // The letters of the formula, each in its cell: the `a`
                // four cells in, on the first row.
                "/F1 12 Tf 1 0 0 1 100.8 710.4 Tm (a) Tj",
                "/F1 12 Tf 1 0 0 1 72 698.4 Tm (x) Tj",
                "/F1 12 Tf 1 0 0 1 86.4 698.4 Tm (=) Tj",
                "/F1 12 Tf 1 0 0 1 100.8 686.4 Tm (b) Tj",
                // The bar: a thin line through the middle of its cell,
                // from edge to edge.
                "q 0.5 w 1 J",
                "100.8 702 m 108 702 l S",
                "Q",
            ]
        );
        assert_eq!((export.replaced, export.pictures_left_out), (0, 0));
        // Nothing here needs the font of the signs.
        assert!(!text_of(&export).contains("Symbol"));
    }

    #[test]
    fn greek_letters_and_signs_are_in_the_symbol_font_each_in_the_middle_of_its_cell() {
        let (lines, export) = formula_orders("\\alpha \\leq \\sum");
        // α is a hair wider than a cell and is narrowed to it; ≤ is
        // narrower and goes in the middle, and so does the sign of the
        // sum, which is the capital letter Σ.
        assert_eq!(
            lines[3..],
            [
                "/F5 12 Tf 95.09 Tz 1 0 0 1 72 710.4 Tm (a) Tj 100 Tz",
                "/F5 12 Tf 1 0 0 1 86.71 710.4 Tm (\\243) Tj",
                "/F5 12 Tf 1 0 0 1 100.85 710.4 Tm (S) Tj",
            ]
        );
        // The font is one more of the standard ones, after the page.
        let text = text_of(&export);
        assert!(text.contains("/Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R /F5 10 0 R >>"));
        assert!(text.contains("10 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>"));
        assert_eq!(export.replaced, 0);
    }

    #[test]
    fn brackets_dots_and_circles_are_drawn_with_curves() {
        // A tall parenthesis: a rounded corner, a line down, a corner.
        let (lines, _) = formula_orders("\\left(\\frac{a}{b}\\right)");
        for order in [
            "75.6 708 m 75.6 714 75.6 714 79.2 714 c S",
            "75.6 708 m 75.6 696 l S",
            "75.6 696 m 75.6 690 75.6 690 79.2 690 c S",
            "104.4 708 m 104.4 696 l S",
        ] {
            assert!(lines.contains(&order.to_string()), "{order}");
        }
        // The integral around a path is three rows: a hook, the letter
        // Φ for its ring, and a hook. The dot of a derivative is a line
        // of no length with round ends, wider than the others, a point
        // over its letter. And ℏ is a slanted h with its bar.
        let (lines, export) = formula_orders("\\dot{x} \\oint \\hbar");
        for order in [
            "/F1 12 Tf 1 0 0 1 72 698.4 Tm (x) Tj",
            "1.2 w 75.6 704.9 m 75.6 704.9 l S 0.5 w",
            "90 708 m 90 714 90 714 93.6 714 c S",
            "/F5 12 Tf 78.64 Tz 1 0 0 1 86.4 698.4 Tm (F) Tj 100 Tz",
            "86.4 690 m 90 690 90 690 90 696 c S",
            "/F3 12 Tf 1 0 0 1 100.8 698.4 Tm (h) Tj",
            "102.24 704.04 m 106.2 705.6 l S",
        ] {
            assert!(lines.contains(&order.to_string()), "{order}");
        }
        assert_eq!(export.replaced, 0);
    }

    #[test]
    fn small_characters_are_the_full_ones_smaller_and_marks_are_lines_over_their_letter() {
        // What is raised is 62% of the size, in the middle of its cell
        // and 3.7 points up; what is lowered, 1.9 points down.
        let (lines, export) = formula_orders("x^2 + a_n");
        assert_eq!(
            lines[3..],
            [
                "/F1 12 Tf 1 0 0 1 72 710.4 Tm (x) Tj",
                "/F1 7.44 Tf 1 0 0 1 80.57 714.1 Tm (2) Tj",
                "/F1 12 Tf 1 0 0 1 93.6 710.4 Tm (+) Tj",
                "/F1 12 Tf 1 0 0 1 108 710.4 Tm (a) Tj",
                "/F1 7.44 Tf 1 0 0 1 116.57 708.5 Tm (n) Tj",
            ]
        );
        assert_eq!(export.replaced, 0);
        // A small capital, which stands for a lowered letter that has no
        // small form, is the capital, small and lowered.
        let (lines, export) = formula_orders("K_d");
        assert_eq!(
            lines[3..],
            [
                "/F1 12 Tf 1 0 0 1 72 710.4 Tm (K) Tj",
                "/F1 7.44 Tf 1 0 0 1 80.57 708.5 Tm (D) Tj",
            ]
        );
        assert_eq!(export.replaced, 0);
        // A small Greek letter is the one of Symbol, small.
        let (lines, _) = formula_orders("x^\\beta");
        assert!(lines[4].starts_with("/F5 7.44 Tf 1 0 0 1 "), "{}", lines[4]);
        assert!(lines[4].ends_with(" 714.1 Tm (b) Tj"), "{}", lines[4]);

        // Marks: an arrow over a capital, as high as the capital; a hat
        // over a tall letter; a line under one; a wave, a bar and two
        // dots over short letters, lower.
        let source = "\\vec{F} \\hat{b} \\underline{c} \\tilde{a} \\bar{x} \\ddot{q}";
        let (lines, export) = formula_orders(source);
        for order in [
            "/F1 12 Tf 1 0 0 1 72 710.4 Tm (F) Tj",
            "73.08 718.8 m 78.12 718.8 l S",
            "76.46 719.34 m 78.12 718.8 l 76.46 718.26 l S",
            "81 718.26 m 82.8 719.34 l 84.6 718.26 l S",
            "86.76 709 m 93.24 709 l S",
            "95.04 716.36 m 96.34 717.44 l 98.06 716.36 l 99.36 717.44 l S",
            "102.24 716.9 m 106.56 716.9 l S",
            "1.2 w 110.38 716.9 m 110.38 716.9 l S 112.82 716.9 m 112.82 716.9 l S 0.5 w",
        ] {
            assert!(lines.contains(&order.to_string()), "{order}");
        }
        assert_eq!(export.replaced, 0);
    }

    #[test]
    fn what_no_font_has_is_a_question_mark_and_the_sets_of_numbers_are_bold() {
        let (lines, export) = formula_orders("\\mp \\mathbb{R}");
        assert_eq!(
            lines[3..],
            [
                "/F1 12 Tf 1 0 0 1 72 710.4 Tm (?) Tj",
                "/F2 12 Tf 1 0 0 1 79.2 710.4 Tm (R) Tj",
            ]
        );
        assert_eq!(export.replaced, 1);
    }

    #[test]
    fn a_formula_follows_its_paragraph_and_one_that_cannot_be_read_leaves_its_room() {
        // Centered: 60 cells are free around its five.
        let mut doc = document("(1)\nfin");
        formula(&mut doc, 0, "x = \\frac{a}{b}");
        align(&mut doc, 0, Alignment::Center);
        assert!(orders(&doc).contains(&"/F1 12 Tf 1 0 0 1 288 698.4 Tm (x) Tj".to_string()));

        // On a later page, it is drawn there and only there.
        let mut doc = document(&format!("{}(1)\nfin", "renglón\n".repeat(54)));
        formula(&mut doc, 54, "x^2");
        let export = to_pdf(&doc, "prueba");
        let pages = streams(&export);
        assert_eq!(export.pages, 2);
        assert!(!pages[0].contains("(x) Tj"));
        assert!(pages[1].contains("/F1 12 Tf 1 0 0 1 72 710.4 Tm (x) Tj"));

        // Text that is not a formula this program can draw.
        let mut doc = document("(1)\nfin");
        formula(&mut doc, 0, "\\unknown");
        let export = to_pdf(&doc, "prueba");
        assert_eq!(export.pictures_left_out, 1);
        assert_eq!(orders(&doc).len(), 3);
    }
}
