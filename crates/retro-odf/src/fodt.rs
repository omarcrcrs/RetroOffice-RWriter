//! Flat OpenDocument Text files (`.fodt`): writing them and reading them.
//!
//! A `.fodt` is an `.odt` without the zip: one XML file holding the styles,
//! the page setup and the text. LibreOffice opens it like any other document,
//! and being plain text it can be read, searched and compared with `diff`.
//!
//! The files written here ask for the typewriter look: a monospaced font at
//! 12 pt (10 characters per inch) with lines exactly 12 pt apart (6 lines per
//! inch), so that LibreOffice breaks lines and pages where Retro Writer does.
//!
//! This file writes; `fodt/read.rs` reads.

mod read;

use std::io;
use std::path::Path;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use retro_core::document::{Alignment, Attribute, CELL_FRAME, Document, Format, List, Paragraph};
use retro_core::layout::{LIST_INDENT, Layout};
use retro_core::page::{CPI, LPI};
use retro_core::picture::{Picture, PictureData, PictureId};

use crate::base64;

pub(crate) use read::from_package;
pub use read::{Import, from_fodt, open_fodt};

use retro_core::files::write_safely;

// The XML namespaces of OpenDocument. Every element and attribute belongs to
// one; the short prefixes seen in files (`text:p`) are only abbreviations.
const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";

/// What an OpenDocument text file says it is.
pub(crate) const MIMETYPE: &str = "application/vnd.oasis.opendocument.text";

/// The font written in the file. Liberation Mono has the same measures as
/// Courier New and comes with most Linux systems.
const FONT: &str = "Liberation Mono";

/// Width of one character of that font at 12 pt, in points. It is 1229/2048
/// of the font size: a hair more than the 7.2 pt of a perfect tenth of an inch.
const CHAR_WIDTH_PT: f32 = 12.0 * 1229.0 / 2048.0;

/// Distance between lines, in points: 6 lines per inch.
const LINE_HEIGHT_PT: f32 = 12.0;

/// Extra width, in inches, given to the text area in the file.
///
/// 65 characters of Liberation Mono measure 6.501 in, so on a line exactly
/// 6.5 in wide LibreOffice fits only 64 and moves the last one down. And
/// when a line ends in an italic letter, LibreOffice wants about another
/// point of room for its slant. Measured with LibreOffice 24.2: full lines
/// keep their 65 characters, whatever their formats, with any slack from
/// 0.02 in to 0.09 in, and at 0.10 in a 66th character starts to fit. This
/// is the middle of that range; it is half a cell.
const FIT_SLACK_WIDTH_IN: f32 = 0.05;

/// Extra height, in inches, given to the text area in the file, so that the
/// last line of a full page stays on it. Lines are a fixed 12 pt apart
/// whatever their format, so a tenth of a line is enough.
const FIT_SLACK_HEIGHT_IN: f32 = 0.01;

/// The declarations every XML file of ours starts with: the vocabularies
/// it uses and the version of OpenDocument it follows.
const NAMESPACES: &str = r#"    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
    xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
    xmlns:xlink="http://www.w3.org/1999/xlink"
    xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
    xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
    xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"
    office:version="1.3""#;

/// The parts of a file that change with the document. Everything else is
/// the same in every file Retro Writer writes.
struct Pieces {
    /// The paragraph, text and list styles the text uses.
    text_styles: String,
    /// The size of the paper and its margins.
    page_layout: String,
    /// The paragraphs.
    body: String,
    /// The pictures the paragraphs show, each one once.
    pictures: Vec<Arc<PictureData>>,
    /// The formulas the paragraphs show, each as MathML, in the order
    /// they are in the text: the first is "Object 1".
    formulas: Vec<String>,
}

/// Where the bytes of a picture go in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pictures {
    /// Inside the XML, written as base64: a `.fodt` is one file.
    Inside,
    /// In files of their own beside the XML, which names them: an `.odt`
    /// is a package of files.
    Beside,
}

/// Who wrote the file.
fn meta() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!(
        "  <office:meta>
    <meta:generator>RetroWriter/{version}</meta:generator>
  </office:meta>
"
    )
}

/// The one font, declared so that styles can name it.
fn font_faces() -> String {
    format!(
        r#"  <office:font-face-decls>
    <style:font-face style:name="{FONT}" svg:font-family="&apos;{FONT}&apos;" style:font-family-generic="modern" style:font-pitch="fixed"/>
  </office:font-face-decls>
"#
    )
}

/// How all text is set unless a style says otherwise: the typewriter.
///
/// Widow and orphan control is switched off (`0`) because Retro Writer
/// does not have it: with it on, LibreOffice would move lines between
/// pages on its own.
///
/// A document with pictures also has the style LibreOffice calls
/// `Graphics`, which the style of our frames is based on. That is how
/// LibreOffice tells a picture of the text, which it shows and saves as
/// an image, from a drawing that happens to be a picture.
fn common_styles(has_pictures: bool, has_formulas: bool) -> String {
    // The styles LibreOffice gives every image, every text frame and every
    // formula, which ours are made from.
    let mut graphics = String::new();
    if has_pictures {
        graphics.push_str("    <style:style style:name=\"Graphics\" style:family=\"graphic\"/>\n");
    }
    if has_formulas {
        graphics.push_str("    <style:style style:name=\"Frame\" style:family=\"graphic\"/>\n");
        graphics.push_str("    <style:style style:name=\"Formula\" style:family=\"graphic\"/>\n");
    }
    format!(
        r#"  <office:styles>
    <style:default-style style:family="paragraph">
      <style:paragraph-properties fo:line-height="12pt" fo:orphans="0" fo:widows="0"/>
      <style:text-properties style:font-name="{FONT}" fo:font-size="12pt"/>
    </style:default-style>
    <style:style style:name="Standard" style:family="paragraph" style:class="text"/>
{graphics}  </office:styles>
"#
    )
}

/// The one kind of page, which uses the page layout named `pm1`.
const MASTER_STYLES: &str = r#"  <office:master-styles>
    <style:master-page style:name="Standard" style:page-layout-name="pm1"/>
  </office:master-styles>
"#;

/// Builds the parts of the file that depend on the document.
fn pieces(document: &Document, pictures: Pictures) -> Pieces {
    let page = &document.page;
    // The margins are written from the grid of cells, not from the page
    // setup's own numbers: left and top as whole cells, right and bottom as
    // whatever leaves a text area exactly as large as ours, plus the slack.
    let area = page.text_area();
    let left_in = f32::from(area.col) / CPI;
    let top_in = f32::from(area.row) / LPI;
    let right_in = page.width_in - left_in - f32::from(area.cols) / CPI - FIT_SLACK_WIDTH_IN;
    let bottom_in = page.height_in - top_in - f32::from(area.rows) / LPI - FIT_SLACK_HEIGHT_IN;

    let width = inches(page.width_in);
    let height = inches(page.height_in);
    let top = inches(top_in);
    let left = inches(left_in);
    let right = inches(right_in.max(0.0));
    let bottom = inches(bottom_in.max(0.0));

    let mut body = String::new();
    // The kind of list whose `<text:list>` element is open, if one is.
    // Items that follow one another go in the same element: that is what
    // makes a numbered list count up.
    let mut open_list: Option<List> = None;
    // The widths of the table whose `<table:table>` element is open, if
    // one is. Rows that follow one another with the same widths go in the
    // same element: that is what makes them one table.
    let mut open_table: Option<Vec<u8>> = None;
    let mut tables = TableStyles::default();
    // Where our own layout puts each table row, by its first cell.
    let layout = Layout::new(document);
    let on_paper: HashMap<usize, (usize, bool)> = layout
        .table_rows()
        .iter()
        .map(|row| (row.first, (row.height, row.tops_page)))
        .collect();
    // And the column where it puts each picture, by its paragraph.
    let picture_cols: HashMap<usize, u16> = layout
        .pictures()
        .iter()
        .map(|placed| (placed.paragraph, placed.col))
        .collect();
    let mut frames = 0;
    let mut formulas: Vec<String> = Vec::new();

    let paragraphs = document.paragraphs();
    let mut index = 0;
    while index < paragraphs.len() {
        let paragraph = &paragraphs[index];
        let row = document.row_of(index).filter(|row| row.start == index);
        if let Some(row) = row {
            if open_list.take().is_some() {
                body.push_str("      </text:list>\n");
            }
            let cells = &paragraphs[row.clone()];
            let widths: Vec<u8> = cells
                .iter()
                .map(|cell| cell.cell().map_or(1, |cell| cell.width))
                .collect();
            if open_table.as_ref() != Some(&widths) {
                if open_table.is_some() {
                    body.push_str("      </table:table>\n");
                }
                let (number, style) = tables.table(&widths);
                body.push_str(&format!(
                    "      <table:table table:name=\"Table{number}\" table:style-name=\"{style}\">\n"
                ));
                for column in 0..widths.len() {
                    body.push_str(&format!(
                        "        <table:table-column table:style-name=\"{style}.{}\"/>\n",
                        column_name(column)
                    ));
                }
                open_table = Some(widths);
            }
            let (height, tops_page) = on_paper.get(&index).copied().unwrap_or((1, false));
            let (row_style, cell_style) = tables.row(height, tops_page);
            body.push_str(&format!(
                "        <table:table-row table:style-name=\"{row_style}\">\n"
            ));
            for cell in cells {
                body.push_str(&format!(
                    "          <table:table-cell table:style-name=\"{cell_style}\" office:value-type=\"string\">{}</table:table-cell>\n",
                    paragraph_element(cell, "")
                ));
            }
            body.push_str("        </table:table-row>\n");
            index = row.end;
            continue;
        }
        // The picture of the paragraph, if the document has its file: a
        // frame at the start of the paragraph, before its text.
        let col = picture_cols.get(&index).copied().unwrap_or(0);
        let picture = paragraph.picture();
        let frame = match picture.map(|picture| (picture, shown(document, picture.id))) {
            Some((picture, Some(Shown::Image(data)))) => {
                frames += 1;
                frame_element(picture, data, col, frames, pictures)
            }
            Some((picture, Some(Shown::Formula(mathml, source)))) => {
                formulas.push(mathml);
                // One that LibreOffice sets taller than its room is
                // written another way.
                let is_tall = retro_math::is_taller_in_type(source, picture.rows.into());
                formula_element(picture, &formulas, col, is_tall, pictures)
            }
            _ => String::new(),
        };
        index += 1;
        if open_table.take().is_some() {
            body.push_str("      </table:table>\n");
        }
        if open_list != paragraph.list() {
            if open_list.is_some() {
                body.push_str("      </text:list>\n");
            }
            open_list = paragraph.list();
            if let Some(list) = open_list {
                body.push_str(&format!(
                    "      <text:list text:style-name=\"{}\">\n",
                    list_style_name(list)
                ));
            }
        }

        let element = paragraph_element(paragraph, &frame);
        if open_list.is_some() {
            body.push_str(&format!(
                "        <text:list-item>{element}</text:list-item>\n"
            ));
        } else {
            body.push_str(&format!("      {element}\n"));
        }
    }
    if open_list.is_some() {
        body.push_str("      </text:list>\n");
    }
    if open_table.is_some() {
        body.push_str("      </table:table>\n");
    }
    let text_styles = [
        paragraph_styles(document),
        text_styles(document),
        list_styles(document),
        tables.definitions(),
        if frames > 0 { PICTURE_STYLE } else { "" }.to_string(),
        if formulas.is_empty() {
            ""
        } else {
            FORMULA_STYLES
        }
        .to_string(),
    ]
    .concat();
    let pictures = document
        .pictures_in_use()
        .into_iter()
        .filter_map(|id| image_data(document, id).cloned())
        .collect();
    let page_layout = format!(
        r#"    <style:page-layout style:name="pm1">
      <style:page-layout-properties fo:page-width="{width}" fo:page-height="{height}" style:print-orientation="portrait" fo:margin-top="{top}" fo:margin-bottom="{bottom}" fo:margin-left="{left}" fo:margin-right="{right}"/>
    </style:page-layout>
"#
    );
    Pieces {
        text_styles,
        page_layout,
        body,
        pictures,
        formulas,
    }
}

/// The text of a `.fodt` file for the document: everything in one XML
/// file, pictures included.
pub fn to_fodt(document: &Document) -> String {
    let Pieces {
        text_styles,
        page_layout,
        body,
        pictures,
        formulas,
    } = pieces(document, Pictures::Inside);
    let common_styles = common_styles(!pictures.is_empty(), !formulas.is_empty());
    let (meta, font_faces) = (meta(), font_faces());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document
{NAMESPACES}
    office:mimetype="{MIMETYPE}">
{meta}{font_faces}{common_styles}  <office:automatic-styles>
{text_styles}{page_layout}  </office:automatic-styles>
{MASTER_STYLES}  <office:body>
    <office:text>
{body}    </office:text>
  </office:body>
</office:document>
"#
    )
}

/// The XML files of an `.odt` package. They hold the same as a `.fodt`
/// file, sorted into separate files: the styles of the whole document in
/// one, the text with the styles made for it in another.
pub(crate) struct PackageFiles {
    pub content: String,
    pub styles: String,
    pub meta: String,
    /// The list of the files in the package, which goes in the package too.
    pub manifest: String,
    /// The pictures, each with the name of its file in the package.
    pub pictures: Vec<(String, Arc<PictureData>)>,
    /// The formulas: the name of the folder of each, and the text of the
    /// `content.xml` that goes in it.
    pub objects: Vec<(String, String)>,
}

/// The name of the file of a picture inside a package: made from the
/// name the document knows it by, so that it is the same every time.
fn picture_path(data: &PictureData) -> String {
    format!("Pictures/{:016x}.{}", data.id().0, data.kind().extension())
}

/// The files of an `.odt` package for the document.
pub(crate) fn package_files(document: &Document) -> PackageFiles {
    let Pieces {
        text_styles,
        page_layout,
        body,
        pictures,
        formulas,
    } = pieces(document, Pictures::Beside);
    let pictures: Vec<(String, Arc<PictureData>)> = pictures
        .into_iter()
        .map(|data| (picture_path(&data), data))
        .collect();
    let picture_entries: String = pictures
        .iter()
        .map(|(path, data)| {
            format!(
                "  <manifest:file-entry manifest:full-path=\"{path}\" manifest:media-type=\"{}\"/>\n",
                data.kind().media_type()
            )
        })
        .collect();
    // A formula is a small document of its own inside the package: a
    // folder with one file, the MathML.
    let objects: Vec<(String, String)> = formulas
        .into_iter()
        .enumerate()
        .map(|(index, mathml)| {
            let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{mathml}\n");
            (object_name(index + 1), text)
        })
        .collect();
    let object_entries: String = objects
        .iter()
        .map(|(name, _)| {
            format!(
                "  <manifest:file-entry manifest:full-path=\"{name}/content.xml\" manifest:media-type=\"text/xml\"/>\n  \
                 <manifest:file-entry manifest:full-path=\"{name}/\" manifest:version=\"1.3\" manifest:media-type=\"{FORMULA_MIMETYPE}\"/>\n"
            )
        })
        .collect();
    let common_styles = common_styles(!pictures.is_empty(), !objects.is_empty());
    let (meta, font_faces) = (meta(), font_faces());
    let content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
{NAMESPACES}>
{font_faces}  <office:automatic-styles>
{text_styles}  </office:automatic-styles>
  <office:body>
    <office:text>
{body}    </office:text>
  </office:body>
</office:document-content>
"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles
{NAMESPACES}>
{font_faces}{common_styles}  <office:automatic-styles>
{page_layout}  </office:automatic-styles>
{MASTER_STYLES}</office:document-styles>
"#
    );
    let meta = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta
{NAMESPACES}>
{meta}</office:document-meta>
"#
    );
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
  <manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="{MIMETYPE}"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
  <manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>
  <manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>
{picture_entries}{object_entries}</manifest:manifest>
"#
    );
    PackageFiles {
        content,
        styles,
        meta,
        manifest,
        pictures,
        objects,
    }
}

/// Writes a document to `path` as a `.fodt` file, through a temporary file
/// so that a failure half-way never leaves a damaged document behind.
pub fn save_fodt(document: &Document, path: &Path) -> io::Result<()> {
    write_safely(path, to_fodt(document).as_bytes())
}

/// A length in inches the way ODF writes it: `8.5in`, `11in`, `0.95in`.
fn inches(value: f32) -> String {
    let number = format!("{value:.3}");
    let number = number.trim_end_matches('0').trim_end_matches('.');
    format!("{number}in")
}

/// A length in points: `24pt`, `5.75pt`.
fn points(value: f32) -> String {
    let number = format!("{value:.2}");
    let number = number.trim_end_matches('0').trim_end_matches('.');
    format!("{number}pt")
}

/// A paragraph as an element: `<text:p>` with its style and its text.
/// `frame` is the element of its picture, which goes before the text, or
/// nothing.
fn paragraph_element(paragraph: &Paragraph, frame: &str) -> String {
    let style = paragraph_style_name(paragraph.alignment(), !frame.is_empty());
    if paragraph.is_empty() && frame.is_empty() {
        format!("<text:p text:style-name=\"{style}\"/>")
    } else {
        let text = encode_text(paragraph.chars(), paragraph.formats());
        format!("<text:p text:style-name=\"{style}\">{frame}{text}</text:p>")
    }
}

// ----- Pictures -----
//
// On screen a picture takes whole cells of the grid: so many across, so
// many rows down, above the text of its paragraph (see
// `retro_core::layout`). In the file it is a frame that hangs from that
// paragraph, measured so that LibreOffice puts it over the same cells:
//
// - The frame is anchored to the paragraph and starts where the paragraph
//   starts. Text does not go beside it, only above and below: the text of
//   the paragraph, its caption, starts right under it.
// - It is as wide as its cells (a tenth of an inch each) and as tall as
//   its rows (a sixth), and so many cells from the left margin: the
//   paragraph's alignment is worked out here, on the grid, and written as
//   a distance.
// - The paragraph is not cut by the end of a page (`fo:keep-together`).
//   With that, LibreOffice moves picture and caption to the next page
//   together when they do not fit, which is what our layout does. Without
//   it, it would leave the picture behind and move only the caption.
// - The style of the frame is based on the one LibreOffice calls
//   `Graphics`. Without that parent LibreOffice takes the frame for a
//   drawing, and saves it back as one.
//
// All of it measured with LibreOffice 24.2.

/// The one style of all the frames.
const PICTURE_STYLE: &str = r#"    <style:style style:name="RwPicture" style:family="graphic" style:parent-style-name="Graphics">
      <style:graphic-properties style:wrap="none" style:vertical-pos="top" style:vertical-rel="paragraph" style:horizontal-pos="from-left" style:horizontal-rel="paragraph" fo:margin-left="0in" fo:margin-right="0in" fo:margin-top="0in" fo:margin-bottom="0in" fo:border="none" fo:padding="0in"/>
    </style:style>
"#;

/// The frame of a picture: where it is, how large, and the picture itself
/// or the name of its file. `col` is the column our layout puts it at,
/// and `number` tells the frames of a document apart.
fn frame_element(
    picture: Picture,
    data: &PictureData,
    col: u16,
    number: usize,
    pictures: Pictures,
) -> String {
    // Tenths of an inch across and whole lines down: both come out exact.
    let x = inches(f32::from(col) / CPI);
    let width = inches(f32::from(picture.cols) / CPI);
    let height = points(f32::from(picture.rows) * LINE_HEIGHT_PT);
    let kind = data.kind().media_type();
    let image = match pictures {
        Pictures::Inside => format!(
            "<draw:image draw:mime-type=\"{kind}\"><office:binary-data>{}</office:binary-data></draw:image>",
            base64::encode(data.bytes())
        ),
        Pictures::Beside => format!(
            "<draw:image xlink:href=\"{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\" draw:mime-type=\"{kind}\"/>",
            picture_path(data)
        ),
    };
    format!(
        "<draw:frame draw:style-name=\"RwPicture\" draw:name=\"Image{number}\" text:anchor-type=\"paragraph\" svg:x=\"{x}\" svg:y=\"0in\" svg:width=\"{width}\" svg:height=\"{height}\" draw:z-index=\"0\">{image}</draw:frame>"
    )
}

// ----- Formulas -----
//
// On the page a formula is drawn with characters, in a room of whole cells
// (see the `retro-math` crate). In the file it is a real formula: MathML,
// which LibreOffice sets in type itself, with its own letters. The two
// never come out the same size, so the file says two things apart:
//
// - **The room**: an empty text frame with no border, anchored to the
//   paragraph like a picture and exactly as large as the cells the
//   formula takes on our page. It is what keeps every line after it
//   where we have it.
// - **The formula**, in a second frame at the same place, which the text
//   does not go around: it is over the room, in a centered line of its
//   own. This frame is "at least" as large as the room, and grows to
//   hold a formula that is larger.
//
// Why two? A frame that holds the formula and is of a fixed size cuts off
// what does not fit, and one that grows pushes the text down. And a
// formula of one line is 13.3 points tall in LibreOffice, on lines of 12,
// and 15 with an exponent: it never fits. It hangs over the room by a
// point or two, which nobody sees, and with two frames the text stays
// where it is.
//
// A few formulas are taller there than here by more than can hang: a
// matrix, by 3 points a row, and the sign of a sum on a line of its own
// (see `retro_math::is_taller_in_type`). Those would run into the line
// after them. They get one frame, which holds them and grows, and the
// lines after them go down by what it grew: in LibreOffice only.
//
// How large is the formula itself? LibreOffice stretches a formula to
// whatever size its frame says, so a size that is not in the shape of the
// formula deforms it. In an `.odt` the formula is a small document of its
// own inside the package, and a frame that says no size gets the size
// LibreOffice works out from the formula: its true one. A `.fodt` is one
// file and has to say a size; it says our best guess (see `guessed_size`).
// (Measured with LibreOffice 24.2. It needs its Math part installed, or
// the formula shows as an empty box.)

const FORMULA_MIMETYPE: &str = "application/vnd.oasis.opendocument.formula";

/// The styles of the room of a formula, of the line inside it and of the
/// formula itself. The line is as tall as what it holds (the lines of the
/// text are all 12 points, and a formula is taller).
const FORMULA_STYLES: &str = r#"    <style:style style:name="RwFormulaRoom" style:family="graphic" style:parent-style-name="Frame">
      <style:graphic-properties style:wrap="none" style:vertical-pos="top" style:vertical-rel="paragraph" style:horizontal-pos="from-left" style:horizontal-rel="paragraph" fo:margin-left="0in" fo:margin-right="0in" fo:margin-top="0in" fo:margin-bottom="0in" fo:border="none" fo:padding="0in" draw:fill="none" draw:textarea-vertical-align="middle"/>
    </style:style>
    <style:style style:name="RwFormulaOver" style:family="graphic" style:parent-style-name="Frame">
      <style:graphic-properties style:wrap="run-through" style:run-through="foreground" style:vertical-pos="from-top" style:vertical-rel="paragraph" style:horizontal-pos="from-left" style:horizontal-rel="paragraph" fo:margin-left="0in" fo:margin-right="0in" fo:margin-top="0in" fo:margin-bottom="0in" fo:border="none" fo:padding="0in" draw:fill="none" draw:textarea-vertical-align="middle"/>
    </style:style>
    <style:style style:name="RwFormula" style:family="graphic" style:parent-style-name="Formula">
      <style:graphic-properties style:wrap="none" style:vertical-pos="middle" style:vertical-rel="text" fo:margin-left="0in" fo:margin-right="0in" fo:margin-top="0in" fo:margin-bottom="0in" fo:border="none" fo:padding="0in"/>
    </style:style>
    <style:style style:name="RwFormulaLine" style:family="paragraph">
      <style:paragraph-properties fo:text-align="center" fo:line-height="100%"/>
    </style:style>
"#;

/// The name of the folder of a formula inside a package.
fn object_name(number: usize) -> String {
    format!("Object {number}")
}

/// How far up the frame of a formula starts, in points: so that what
/// hangs out of the room does so a little over it and a little under it.
const FORMULA_RISE_PT: f32 = 1.5;

/// The frames of a formula, to go at the start of its paragraph: its
/// room, `col` cells from the left edge of the text, and the formula,
/// the last of `formulas`, over it. One that `is_tall` has its room for
/// a frame: see the note above.
fn formula_element(
    picture: Picture,
    formulas: &[String],
    col: u16,
    is_tall: bool,
    pictures: Pictures,
) -> String {
    let number = formulas.len();
    let mathml = formulas.last().map_or("", String::as_str);
    let x = inches(f32::from(col) / CPI);
    let (room_width, room_height) = (
        f32::from(picture.cols) / CPI,
        f32::from(picture.rows) * LINE_HEIGHT_PT,
    );
    let (size, object) = match pictures {
        Pictures::Inside => {
            let (width, height) = guessed_size(picture);
            (
                format!(
                    " svg:width=\"{}\" svg:height=\"{}\"",
                    points(width),
                    points(height)
                ),
                format!("<draw:object>{mathml}</draw:object>"),
            )
        }
        Pictures::Beside => (
            String::new(),
            format!(
                "<draw:object xlink:href=\"./{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                object_name(number)
            ),
        ),
    };
    let (width, height) = (inches(room_width), points(room_height));
    let inside = format!(
        "<draw:text-box fo:min-height=\"{height}\" fo:min-width=\"{width}\"><text:p text:style-name=\"RwFormulaLine\"><draw:frame draw:style-name=\"RwFormula\" draw:name=\"Object{number}\" text:anchor-type=\"as-char\"{size} draw:z-index=\"1\">{object}</draw:frame></text:p></draw:text-box></draw:frame>"
    );
    if is_tall {
        return format!(
            "<draw:frame draw:style-name=\"RwFormulaRoom\" draw:name=\"Formula{number}\" text:anchor-type=\"paragraph\" svg:x=\"{x}\" svg:y=\"0in\" svg:width=\"{width}\" draw:z-index=\"0\">{inside}"
        );
    }
    format!(
        "<draw:frame draw:style-name=\"RwFormulaRoom\" draw:name=\"FormulaRoom{number}\" text:anchor-type=\"paragraph\" svg:x=\"{x}\" svg:y=\"0in\" svg:width=\"{width}\" svg:height=\"{height}\" draw:z-index=\"0\"><draw:text-box><text:p text:style-name=\"RwFormulaLine\"/></draw:text-box></draw:frame><draw:frame draw:style-name=\"RwFormulaOver\" draw:name=\"Formula{number}\" text:anchor-type=\"paragraph\" svg:x=\"{x}\" svg:y=\"{}\" svg:width=\"{width}\" draw:z-index=\"1\">{inside}",
        points(-FORMULA_RISE_PT),
    )
}

/// A guess of the size LibreOffice would give a formula, in points, from
/// the cells its drawing takes: for the files that have to say one.
///
/// Set in type, a formula is narrower than drawn with characters, and
/// much less tall: what is raised takes a fraction of a line there and a
/// whole row here. The guess is never larger than the room.
fn guessed_size(picture: Picture) -> (f32, f32) {
    let (cols, rows) = (f32::from(picture.cols), f32::from(picture.rows));
    let room = (cols * 72.0 / CPI, rows * LINE_HEIGHT_PT);
    let width = room.0 * 0.7;
    // One row is one line of type, which is a little over 12 points;
    // every row more adds about half a line.
    let height = (LINE_HEIGHT_PT + (rows - 1.0) * 6.0).min(room.1);
    (width, height)
}

// ----- Tables -----
//
// On screen a table is drawn on the grid of the typewriter: its rules take
// cells of their own (see `retro_core::layout`). In the file it is a real
// table, with rules that are thin lines, measured so that LibreOffice puts
// every character in the cell of the grid where Retro Writer shows it, and
// every rule through the middle of the cells where Retro Writer draws it:
//
// - A column is as wide as its text and the three cells around it (blank,
//   blank, rule). The text starts a cell and a half after the middle of
//   the rule on its left; the half cell that is over on the right is the
//   same slack the page has (see `FIT_SLACK_WIDTH_IN`).
// - A row is as tall as its text and one line more: half a line above the
//   text and half below. The rule above a row is in the middle of the line
//   that Retro Writer gives it. The table itself starts half a line down
//   and leaves half a line under it. (Less, each time, half the width of
//   a rule: a rule has thickness, and LibreOffice counts it.)
// - A row is never cut by the end of a page (`fo:keep-together`).
// - LibreOffice does not leave that half line at the top of a page (other
//   than the first of the document). The row our layout puts there gets it
//   back as room above its text: see `TableRow::tops_page`.
//
// All of it measured with LibreOffice 24.2.

/// How thick the rules of a table are, in points.
const RULE_PT: f32 = 0.5;

/// The name of a column inside its table style: `A`, `B`, `C`...
fn column_name(column: usize) -> String {
    match u8::try_from(column) {
        Ok(letter) if letter < 26 => char::from(b'A' + letter).to_string(),
        _ => format!("C{column}"),
    }
}

/// The table styles a document needs, gathered while its body is written.
#[derive(Default)]
struct TableStyles {
    /// The widths of the columns of every kind of table, in order of
    /// first use. Tables with the same columns share a style.
    shapes: Vec<Vec<u8>>,
    /// The kinds of row in use: how many lines of text, and whether it is
    /// one that our layout puts at the top of a page.
    rows: BTreeSet<(usize, bool)>,
    /// How many tables there are so far.
    count: usize,
}

impl TableStyles {
    /// Counts one more table and returns its number, which goes in its
    /// name, and the name of the style for tables with those widths.
    fn table(&mut self, widths: &[u8]) -> (usize, String) {
        let shape = match self.shapes.iter().position(|shape| shape == widths) {
            Some(shape) => shape,
            None => {
                self.shapes.push(widths.to_vec());
                self.shapes.len() - 1
            }
        };
        self.count += 1;
        (self.count, format!("RwTable{}", shape + 1))
    }

    /// The names of the styles for a row with `height` lines of text and
    /// for its cells.
    fn row(&mut self, height: usize, tops_page: bool) -> (String, &'static str) {
        self.rows.insert((height, tops_page));
        if tops_page {
            (format!("RwRow{height}Top"), "RwCellTop")
        } else {
            (format!("RwRow{height}"), "RwCell")
        }
    }

    /// The definitions of all of them.
    fn definitions(&self) -> String {
        let cell_in = 1.0 / CPI;
        let line_pt = 72.0 / LPI;
        let half_line = line_pt / 2.0;
        // Half of each rule lies inside the cell and counts as its room;
        // the other half of the first and of the last rule of a table
        // adds to its height, and comes off the room around it.
        let above = half_line - RULE_PT / 2.0;
        let mut xml = String::new();
        for (shape, widths) in self.shapes.iter().enumerate() {
            let name = format!("RwTable{}", shape + 1);
            let column_in = |width: u8| (f32::from(width) + f32::from(CELL_FRAME)) * cell_in;
            let total: f32 = widths.iter().map(|&width| column_in(width)).sum();
            // The left edge of the table is the middle of its first rule.
            xml.push_str(&format!(
                "    <style:style style:name=\"{name}\" style:family=\"table\">\n      <style:table-properties style:width=\"{}\" table:align=\"left\" fo:margin-left=\"{}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" table:border-model=\"collapsing\"/>\n    </style:style>\n",
                inches(total),
                inches(cell_in / 2.0),
                points(above),
                points(above),
            ));
            for (column, &width) in widths.iter().enumerate() {
                xml.push_str(&format!(
                    "    <style:style style:name=\"{name}.{}\" style:family=\"table-column\">\n      <style:table-column-properties style:column-width=\"{}\"/>\n    </style:style>\n",
                    column_name(column),
                    inches(column_in(width)),
                ));
            }
        }
        for &(height, tops_page) in &self.rows {
            // At the top of a page: the half line LibreOffice leaves
            // out, less the half rule it adds to the height it is given.
            let extra = if tops_page {
                half_line - RULE_PT / 2.0
            } else {
                0.0
            };
            // usize to f32: a row has few lines.
            let tall = (height as f32 + 1.0) * line_pt + extra;
            xml.push_str(&format!(
                "    <style:style style:name=\"RwRow{height}{}\" style:family=\"table-row\">\n      <style:table-row-properties style:min-row-height=\"{}\" fo:keep-together=\"always\"/>\n    </style:style>\n",
                if tops_page { "Top" } else { "" },
                points(tall),
            ));
        }
        // At the top of a page LibreOffice counts a whole rule above the
        // text of the row, and when the table comes from the page before,
        // another half under it. Both come off its room.
        let cells = [
            (false, "RwCell", above, above),
            (
                true,
                "RwCellTop",
                above + half_line - RULE_PT / 2.0,
                above - RULE_PT / 2.0,
            ),
        ];
        for (tops_page, name, top, bottom) in cells {
            if self.rows.iter().any(|&(_, top_row)| top_row == tops_page) {
                xml.push_str(&format!(
                    "    <style:style style:name=\"{name}\" style:family=\"table-cell\">\n      <style:table-cell-properties fo:padding-left=\"{}\" fo:padding-right=\"{}\" fo:padding-top=\"{}\" fo:padding-bottom=\"{}\" fo:border=\"{} solid #000000\"/>\n    </style:style>\n",
                    inches(cell_in * 1.5),
                    inches(cell_in),
                    points(top),
                    points(bottom),
                    points(RULE_PT),
                ));
            }
        }
        xml
    }
}

/// Whether a paragraph has a picture that the document can write: one
/// whose file it has, or a formula that can be read. A paragraph that
/// only names a picture is written as the text it is.
fn shows_picture(document: &Document, paragraph: &Paragraph) -> bool {
    paragraph
        .picture()
        .is_some_and(|picture| shown(document, picture.id).is_some())
}

/// What a file holds for a picture of the document.
enum Shown<'a> {
    /// An image: its file.
    Image(&'a PictureData),
    /// A formula: its MathML, and the LaTeX it was written with.
    Formula(String, &'a str),
}

/// What is written for a picture. `None` if the document does not have
/// it, or if it is a formula that cannot be read.
fn shown(document: &Document, id: PictureId) -> Option<Shown<'_>> {
    let data = document.picture_data(id)?;
    match data.formula() {
        Some(source) => retro_math::to_mathml(source)
            .ok()
            .map(|mathml| Shown::Formula(mathml, source)),
        None => Some(Shown::Image(data)),
    }
}

/// The file of a picture, for the pictures that are files.
fn image_data(document: &Document, id: PictureId) -> Option<&Arc<PictureData>> {
    document
        .picture_data(id)
        .filter(|data| data.formula().is_none())
}

/// The name of the paragraph style for an alignment. Left-aligned
/// paragraphs need none of their own: they use the standard style. A
/// paragraph with a picture has a style of its own for each alignment,
/// which also keeps it whole on one page.
fn paragraph_style_name(alignment: Alignment, has_picture: bool) -> &'static str {
    match (alignment, has_picture) {
        (Alignment::Left, false) => "Standard",
        (Alignment::Center, false) => "RwCenter",
        (Alignment::Right, false) => "RwRight",
        (Alignment::Justified, false) => "RwJustified",
        (Alignment::Left, true) => "RwFigure",
        (Alignment::Center, true) => "RwFigureCenter",
        (Alignment::Right, true) => "RwFigureRight",
        (Alignment::Justified, true) => "RwFigureJustified",
    }
}

/// The definitions of the paragraph styles a document uses: one for every
/// alignment other than left that appears in it, and one for every
/// alignment that a paragraph with a picture has.
fn paragraph_styles(document: &Document) -> String {
    // "end" is the right margin in text written left to right. It is the
    // word LibreOffice writes.
    let alignments = [
        (Alignment::Left, ""),
        (Alignment::Center, " fo:text-align=\"center\""),
        (Alignment::Right, " fo:text-align=\"end\""),
        (Alignment::Justified, " fo:text-align=\"justify\""),
    ];
    let mut xml = String::new();
    for has_picture in [false, true] {
        for (alignment, aligned) in alignments {
            let name = paragraph_style_name(alignment, has_picture);
            let is_used = document.paragraphs().iter().any(|paragraph| {
                paragraph.alignment() == alignment
                    && shows_picture(document, paragraph) == has_picture
            });
            if !is_used || name == "Standard" {
                continue;
            }
            let kept = if has_picture {
                " fo:keep-together=\"always\""
            } else {
                ""
            };
            xml.push_str(&format!(
                "    <style:style style:name=\"{name}\" style:family=\"paragraph\" style:parent-style-name=\"Standard\">\n      <style:paragraph-properties{aligned}{kept}/>\n    </style:style>\n"
            ));
        }
    }
    xml
}

/// The name of the list style for a kind of list.
fn list_style_name(list: List) -> &'static str {
    match list {
        List::Bullets => "RwBullets",
        List::Numbers => "RwNumbers",
    }
}

/// The definitions of the list styles a document uses.
///
/// Each says what goes before an item (a bullet, or the number and a dot)
/// and where things go. The text of an item starts `LIST_INDENT` cells in
/// (`fo:margin-left`, and a tab stop there for its first line). The label
/// is set flush right (`fo:text-align="end"`) against a point one cell
/// before that (`fo:text-indent` is counted back from the margin). The
/// bullet is asked for in the typewriter font, so that it is one cell wide
/// like everything else.
fn list_styles(document: &Document) -> String {
    let text_at = inches(f32::from(LIST_INDENT) / CPI);
    let label_back = inches(1.0 / CPI);
    let position = format!(
        "        <style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\" fo:text-align=\"end\">\n          <style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"{text_at}\" fo:text-indent=\"-{label_back}\" fo:margin-left=\"{text_at}\"/>\n        </style:list-level-properties>\n"
    );
    let is_used = |list: List| {
        document
            .paragraphs()
            .iter()
            .any(|paragraph| paragraph.list() == Some(list))
    };

    let mut xml = String::new();
    if is_used(List::Bullets) {
        xml.push_str(&format!(
            "    <text:list-style style:name=\"RwBullets\">\n      <text:list-level-style-bullet text:level=\"1\" text:bullet-char=\"•\">\n{position}        <style:text-properties style:font-name=\"{FONT}\"/>\n      </text:list-level-style-bullet>\n    </text:list-style>\n"
        ));
    }
    if is_used(List::Numbers) {
        xml.push_str(&format!(
            "    <text:list-style style:name=\"RwNumbers\">\n      <text:list-level-style-number text:level=\"1\" style:num-format=\"1\" style:num-suffix=\".\">\n{position}      </text:list-level-style-number>\n    </text:list-style>\n"
        ));
    }
    xml
}

/// The name of the text style for a format, such as `RwBoldItalic`.
fn style_name(format: Format) -> String {
    let mut name = String::from("Rw");
    for (attribute, word) in Attribute::ALL
        .into_iter()
        .zip(["Bold", "Italic", "Underline"])
    {
        if format.has(attribute) {
            name.push_str(word);
        }
    }
    name
}

/// The definitions of the text styles a document uses: one for every
/// combination of bold, italic and underline that appears in it.
///
/// The `-asian` and `-complex` twins of each property are what LibreOffice
/// itself writes; they make the format hold for every script.
fn text_styles(document: &Document) -> String {
    // The eight combinations, plain first, in a fixed order so that the same
    // document always gives the same file.
    let combinations = (0..8).map(|bits| Format {
        bold: bits & 1 != 0,
        italic: bits & 2 != 0,
        underline: bits & 4 != 0,
    });
    let is_used = |format: Format| {
        document
            .paragraphs()
            .iter()
            .any(|paragraph| paragraph.formats().contains(&format))
    };

    let mut xml = String::new();
    for format in combinations.filter(|format| !format.is_plain() && is_used(*format)) {
        let mut properties = String::new();
        if format.bold {
            properties.push_str(
                " fo:font-weight=\"bold\" style:font-weight-asian=\"bold\" style:font-weight-complex=\"bold\"",
            );
        }
        if format.italic {
            properties.push_str(
                " fo:font-style=\"italic\" style:font-style-asian=\"italic\" style:font-style-complex=\"italic\"",
            );
        }
        if format.underline {
            properties.push_str(
                " style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"",
            );
        }
        xml.push_str(&format!(
            "    <style:style style:name=\"{}\" style:family=\"text\">\n      <style:text-properties{properties}/>\n    </style:style>\n",
            style_name(format)
        ));
    }
    xml
}

/// Turns the characters of a paragraph, and how they look, into XML.
///
/// Three things need care. The characters `&`, `<` and `>` have a meaning in
/// XML and must be written as entities. OpenDocument, like HTML, treats
/// several spaces in a row as one and drops spaces at the start of a
/// paragraph; spaces that must survive are written as `<text:s/>` elements,
/// and only a single space between two words is written as a plain space.
/// And every stretch of characters that share a format other than plain goes
/// inside a `<text:span>` that names the style for that format.
fn encode_text(chars: &[char], formats: &[Format]) -> String {
    let mut xml = String::new();
    // The format of the span that is open, if one is.
    let mut open: Option<Format> = None;
    let mut index = 0;

    while index < chars.len() {
        let format = formats.get(index).copied().unwrap_or_default();
        if open != Some(format) {
            if open.is_some() {
                xml.push_str("</text:span>");
            }
            open = (!format.is_plain()).then_some(format);
            if open.is_some() {
                xml.push_str(&format!(
                    "<text:span text:style-name=\"{}\">",
                    style_name(format)
                ));
            }
        }

        match chars[index] {
            ' ' => {
                // Whether a space can be plain depends on the whole run of
                // spaces it is part of, whatever their formats are.
                let start = chars[..index]
                    .iter()
                    .rev()
                    .take_while(|&&c| c == ' ')
                    .count();
                let rest = chars[index..].iter().take_while(|&&c| c == ' ').count();
                let run_start = index - start;
                let run_len = start + rest;
                let between_words = run_start > 0 && run_start + run_len < chars.len();
                if run_len == 1 && between_words {
                    xml.push(' ');
                } else {
                    // As many of the following spaces as share this format
                    // go in one element.
                    let same = (index..index + rest)
                        .take_while(|&at| formats.get(at).copied().unwrap_or_default() == format)
                        .count();
                    if same == 1 {
                        xml.push_str("<text:s/>");
                    } else {
                        xml.push_str(&format!("<text:s text:c=\"{same}\"/>"));
                    }
                    index += same;
                    continue;
                }
            }
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            other => xml.push(other),
        }
        index += 1;
    }
    if open.is_some() {
        xml.push_str("</text:span>");
    }

    xml
}

/// Helpers for the tests of this file and of `read.rs`.
#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Arc;

    use retro_core::document::{
        Alignment, Attribute, Change, Document, Format, Fragment, List, ParagraphStyle,
        TextPosition,
    };
    use retro_core::page::PageSetup;
    use retro_core::picture::{Picture, PictureData};

    /// A document that is the paragraphs of `before`, a table with a
    /// column for each of `widths` whose cells hold `cells` in reading
    /// order, and the paragraph `after`.
    pub fn with_table(before: &str, widths: &[u8], cells: &[&str], after: &str) -> Document {
        let mut document = Document::from_text(PageSetup::letter(), &format!("{before}\n{after}"));
        let first = before.split('\n').count();
        let at = TextPosition::new(first, 0);
        let table = document.table_insertion(at, widths, cells.len() / widths.len());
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

    /// Makes the paragraphs of a document items of lists, one letter each:
    /// `b` bullets, `n` numbers, `-` none. `listed(doc, "-bb")` makes the
    /// second and the third bullets.
    pub fn listed(mut document: Document, letters: &str) -> Document {
        for (index, letter) in letters.chars().enumerate() {
            let list = match letter {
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

    /// Gives alignments to the paragraphs of a document, one letter each:
    /// `L`, `C`, `R` or `J`. `aligned(doc, "LC")` centers the second one.
    pub fn aligned(mut document: Document, letters: &str) -> Document {
        for (index, letter) in letters.chars().enumerate() {
            let alignment = match letter {
                'C' => Alignment::Center,
                'R' => Alignment::Right,
                'J' => Alignment::Justified,
                _ => Alignment::Left,
            };
            for change in document.aligning(index, index, alignment) {
                document.apply(change);
            }
        }
        document
    }

    /// The start of a PNG file of `width` by `height` pixels: enough for
    /// a document to take it as a picture. Nothing here draws it.
    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        bytes.extend(b"IHDR");
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    /// Gives paragraph `index` of a document a formula, with the size of
    /// its drawing.
    pub fn with_formula(mut document: Document, index: usize, source: &str) -> Document {
        let drawing = retro_math::draw(source).expect("a formula that can be drawn");
        let id = document.add_picture(Arc::new(PictureData::of_formula(source)));
        let style = document.paragraphs()[index].style();
        document.apply(Change::Restyle {
            paragraph: index,
            from: style,
            to: ParagraphStyle {
                picture: Some(Picture {
                    id,
                    cols: drawing.cols() as u8,
                    rows: drawing.rows().len() as u8,
                }),
                ..style
            },
        });
        document
    }

    /// Gives paragraph `index` of a document the picture with the given
    /// bytes, `size.0` cells across and `size.1` rows down.
    pub fn with_picture(
        mut document: Document,
        index: usize,
        bytes: Vec<u8>,
        size: (u8, u8),
    ) -> Document {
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
        assert!(document.is_well_formed());
        document
    }

    /// The format written as letters: `"B"`, `"IU"`, `""` for plain.
    pub fn format(letters: &str) -> Format {
        Format {
            bold: letters.contains('B'),
            italic: letters.contains('I'),
            underline: letters.contains('U'),
        }
    }

    /// A document made of pieces of text, each with its format in letters:
    /// `styled(&[("uno ", ""), ("dos", "B")])`. A line break in the text
    /// starts a new paragraph.
    pub fn styled(parts: &[(&str, &str)]) -> Document {
        let mut document = Document::new(PageSetup::letter());
        for &(text, letters) in parts {
            let (fragment, _) = Fragment::from_text(text, format(letters));
            let insertion = document.insertion(document.end(), &fragment);
            for change in insertion.changes {
                document.apply(change);
            }
        }
        document
    }

    /// The text of a document with its formats marked, the way a test can
    /// read them: `uno {B:dos} tres`. Paragraphs are separated by `|`. One
    /// that is not aligned left starts with `(C)`, `(R)` or `(J)`, and an
    /// item of a list with `* ` (bullets) or `# ` (numbers). A picture
    /// shows as its size in cells before all that: `[10x6]`.
    pub fn marked(document: &Document) -> String {
        let mut text = String::new();
        for (index, paragraph) in document.paragraphs().iter().enumerate() {
            if index > 0 {
                text.push('|');
            }
            // A cell of a table: which one of how many, and its width.
            if let Some(cell) = paragraph.cell() {
                text.push_str(&format!(
                    "<{}/{} {}>",
                    cell.column + 1,
                    cell.columns,
                    cell.width
                ));
            }
            if let Some(picture) = paragraph.picture() {
                text.push_str(&format!("[{}x{}]", picture.cols, picture.rows));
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
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::testing::{
        aligned, format, listed, marked, png, styled, with_formula, with_picture, with_table,
    };
    use super::*;
    use retro_core::document::TextPosition;
    use retro_core::page::{Margins, PageSetup};

    fn document(text: &str) -> Document {
        Document::from_text(PageSetup::letter(), text)
    }

    /// Reads a `.fodt` back with an XML parser and returns the text of each
    /// paragraph, applying the OpenDocument rules for spaces.
    fn paragraphs_in(xml: &str) -> Vec<String> {
        let tree = roxmltree::Document::parse(xml).expect("the file is well-formed XML");
        tree.descendants()
            .filter(|node| node.has_tag_name((TEXT, "p")))
            .map(|paragraph| {
                let mut text = String::new();
                for child in paragraph.children() {
                    if child.has_tag_name((TEXT, "s")) {
                        let count = child
                            .attribute((TEXT, "c"))
                            .map_or(1, |c| c.parse().unwrap());
                        text.push_str(&" ".repeat(count));
                    } else if let Some(piece) = child.text() {
                        text.push_str(piece);
                    }
                }
                text
            })
            .collect()
    }

    /// The value of an attribute of the first element with the given name.
    fn attribute(xml: &str, element: (&str, &str), name: (&str, &str)) -> String {
        let tree = roxmltree::Document::parse(xml).unwrap();
        let node = tree
            .descendants()
            .find(|node| node.has_tag_name(element))
            .expect("element exists");
        node.attribute(name).expect("attribute exists").to_string()
    }

    #[test]
    fn the_text_survives_a_round_trip() {
        let text = "Primer párrafo.\n\nTercero, tras uno vacío.";
        let xml = to_fodt(&document(text));
        assert_eq!(paragraphs_in(&xml).join("\n"), text);
    }

    #[test]
    fn spaces_survive_wherever_they_are() {
        for text in [
            " uno",
            "  dos al inicio",
            "al final ",
            "al final   ",
            "a  b   c",
            " ",
            "    ",
        ] {
            let xml = to_fodt(&document(text));
            assert_eq!(paragraphs_in(&xml), [text], "text {text:?}");
        }
    }

    #[test]
    fn only_a_single_space_between_words_is_written_as_a_space() {
        let plain = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            encode_text(&chars, &vec![Format::default(); chars.len()])
        };
        assert_eq!(plain("a b"), "a b");
        assert_eq!(plain("a  b"), "a<text:s text:c=\"2\"/>b");
        assert_eq!(plain(" a"), "<text:s/>a");
        assert_eq!(plain("a "), "a<text:s/>");
    }

    // ----- Formats -----

    /// The XML of the first paragraph of a document.
    fn first_paragraph(document: &Document) -> String {
        let xml = to_fodt(document);
        let open = "<text:p text:style-name=\"Standard\">";
        let start = xml.find(open).unwrap() + open.len();
        let end = xml[start..].find("</text:p>").unwrap();
        xml[start..start + end].to_string()
    }

    #[test]
    fn formatted_text_is_written_inside_spans() {
        let document = styled(&[("uno ", ""), ("dos", "B"), (" tres ", ""), ("fin", "IU")]);
        assert_eq!(
            first_paragraph(&document),
            "uno <text:span text:style-name=\"RwBold\">dos</text:span> tres \
             <text:span text:style-name=\"RwItalicUnderline\">fin</text:span>"
        );
    }

    #[test]
    fn a_style_is_defined_for_each_format_in_use_and_no_other() {
        let xml = to_fodt(&styled(&[("a", "B"), ("b", "BIU"), ("c", "")]));
        let tree = roxmltree::Document::parse(&xml).unwrap();
        let names: Vec<&str> = tree
            .descendants()
            .filter(|node| {
                node.has_tag_name((STYLE, "style"))
                    && node.attribute((STYLE, "family")) == Some("text")
            })
            .filter_map(|node| node.attribute((STYLE, "name")))
            .collect();
        assert_eq!(names, ["RwBold", "RwBoldItalicUnderline"]);
        assert!(xml.contains("fo:font-weight=\"bold\""));
        assert!(xml.contains("fo:font-style=\"italic\""));
        assert!(xml.contains("style:text-underline-style=\"solid\""));

        // A plain document defines none.
        assert!(!to_fodt(&document("plano")).contains("style:family=\"text\""));
    }

    #[test]
    fn every_combination_has_its_own_style_name() {
        let names: Vec<String> = ["B", "I", "U", "BI", "BU", "IU", "BIU"]
            .into_iter()
            .map(|letters| style_name(format(letters)))
            .collect();
        assert_eq!(
            names,
            [
                "RwBold",
                "RwItalic",
                "RwUnderline",
                "RwBoldItalic",
                "RwBoldUnderline",
                "RwItalicUnderline",
                "RwBoldItalicUnderline"
            ]
        );
    }

    #[test]
    fn spaces_are_protected_the_same_way_whatever_their_format() {
        // One space between two words stays a plain space, on either side
        // of the edge of a span.
        assert_eq!(
            first_paragraph(&styled(&[("uno ", "B"), ("dos", "")])),
            "<text:span text:style-name=\"RwBold\">uno </text:span>dos"
        );
        assert_eq!(
            first_paragraph(&styled(&[("uno", ""), (" dos", "B")])),
            "uno<text:span text:style-name=\"RwBold\"> dos</text:span>"
        );
        // Two spaces in a row are both protected, even when each has its
        // own format; so are spaces at the ends of the paragraph.
        assert_eq!(
            first_paragraph(&styled(&[("a ", "U"), (" b", "")])),
            "<text:span text:style-name=\"RwUnderline\">a<text:s/></text:span><text:s/>b"
        );
        assert_eq!(
            first_paragraph(&styled(&[("  ", "U"), ("a", ""), (" ", "U")])),
            "<text:span text:style-name=\"RwUnderline\"><text:s text:c=\"2\"/></text:span>a\
             <text:span text:style-name=\"RwUnderline\"><text:s/></text:span>"
        );
    }

    // ----- Alignment -----

    #[test]
    fn aligned_paragraphs_name_a_style_and_left_ones_use_the_standard() {
        let xml = to_fodt(&aligned(document("uno\ndos\n\ncuatro\ncinco"), "LCRJL"));
        assert!(xml.contains("<text:p text:style-name=\"Standard\">uno</text:p>"));
        assert!(xml.contains("<text:p text:style-name=\"RwCenter\">dos</text:p>"));
        // An empty paragraph keeps its alignment too.
        assert!(xml.contains("<text:p text:style-name=\"RwRight\"/>"));
        assert!(xml.contains("<text:p text:style-name=\"RwJustified\">cuatro</text:p>"));
        assert!(xml.contains("<text:p text:style-name=\"Standard\">cinco</text:p>"));
    }

    #[test]
    fn a_paragraph_style_is_defined_for_each_alignment_in_use_and_no_other() {
        let styles = |xml: &str| -> Vec<(String, String)> {
            let tree = roxmltree::Document::parse(xml).unwrap();
            tree.descendants()
                .filter(|node| {
                    node.has_tag_name((STYLE, "style"))
                        && node
                            .attribute((STYLE, "name"))
                            .is_some_and(|name| name.starts_with("Rw"))
                })
                .map(|node| {
                    let properties = node.first_element_child().unwrap();
                    (
                        node.attribute((STYLE, "name")).unwrap().to_string(),
                        properties
                            .attribute((FO, "text-align"))
                            .unwrap()
                            .to_string(),
                    )
                })
                .collect()
        };
        let pair = |name: &str, value: &str| (name.to_string(), value.to_string());

        let all = to_fodt(&aligned(document("a\nb\nc\nd"), "LCRJ"));
        assert_eq!(
            styles(&all),
            [
                pair("RwCenter", "center"),
                pair("RwRight", "end"),
                pair("RwJustified", "justify")
            ]
        );
        let one = to_fodt(&aligned(document("a\nb"), "LR"));
        assert_eq!(styles(&one), [pair("RwRight", "end")]);
        // A document with everything on the left defines none.
        assert!(
            !to_fodt(&document("a\nb"))
                .contains("style:family=\"paragraph\" style:parent-style-name")
        );
    }

    // ----- Lists -----

    /// The body of the file with the line breaks and indentation between
    /// its elements taken out.
    fn body_of(document: &Document) -> String {
        let xml = to_fodt(document);
        let start = xml.find("<office:text>").unwrap() + "<office:text>".len();
        let end = xml.find("</office:text>").unwrap();
        xml[start..end].lines().map(str::trim).collect()
    }

    #[test]
    fn items_that_follow_one_another_go_in_one_list() {
        let document = listed(document("antes\nuno\ndos\n\nfin"), "-bbb-");
        assert_eq!(
            body_of(&document),
            "<text:p text:style-name=\"Standard\">antes</text:p>\
             <text:list text:style-name=\"RwBullets\">\
             <text:list-item><text:p text:style-name=\"Standard\">uno</text:p></text:list-item>\
             <text:list-item><text:p text:style-name=\"Standard\">dos</text:p></text:list-item>\
             <text:list-item><text:p text:style-name=\"Standard\"/></text:list-item>\
             </text:list>\
             <text:p text:style-name=\"Standard\">fin</text:p>"
        );
    }

    #[test]
    fn a_change_of_kind_or_a_plain_paragraph_ends_a_list() {
        let document = listed(document("a\nb\nc\nd\ne"), "nnb-n");
        let body = body_of(&document);
        assert_eq!(
            body.matches("<text:list text:style-name=\"RwNumbers\">")
                .count(),
            2
        );
        assert_eq!(
            body.matches("<text:list text:style-name=\"RwBullets\">")
                .count(),
            1
        );
        assert_eq!(body.matches("</text:list>").count(), 3);
        // A list at the very end is closed too.
        assert!(body.ends_with("<text:list-item><text:p text:style-name=\"Standard\">e</text:p></text:list-item></text:list>"));
    }

    #[test]
    fn an_item_keeps_its_alignment_and_its_formats() {
        let document = listed(aligned(styled(&[("uno ", ""), ("dos", "B")]), "C"), "n");
        assert!(body_of(&document).contains(
            "<text:list-item><text:p text:style-name=\"RwCenter\">uno <text:span text:style-name=\"RwBold\">dos</text:span></text:p></text:list-item>"
        ));
    }

    // ----- Tables -----

    /// The attributes of the properties element of a style, by the name
    /// of the style.
    fn properties_of(xml: &str, style: &str) -> Vec<(String, String)> {
        let tree = roxmltree::Document::parse(xml).unwrap();
        let node = tree
            .descendants()
            .find(|node| {
                node.has_tag_name((STYLE, "style"))
                    && node.attribute((STYLE, "name")) == Some(style)
            })
            .unwrap_or_else(|| panic!("no style {style}"));
        let properties = node.first_element_child().expect("properties");
        properties
            .attributes()
            .map(|attribute| (attribute.name().to_string(), attribute.value().to_string()))
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|&(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn rows_that_follow_one_another_go_in_one_table() {
        let document = with_table("antes", &[29, 29], &["a", "b", "c", ""], "fin");
        assert_eq!(
            body_of(&document),
            concat!(
                r#"<text:p text:style-name="Standard">antes</text:p>"#,
                r#"<table:table table:name="Table1" table:style-name="RwTable1">"#,
                r#"<table:table-column table:style-name="RwTable1.A"/>"#,
                r#"<table:table-column table:style-name="RwTable1.B"/>"#,
                r#"<table:table-row table:style-name="RwRow1">"#,
                r#"<table:table-cell table:style-name="RwCell" office:value-type="string"><text:p text:style-name="Standard">a</text:p></table:table-cell>"#,
                r#"<table:table-cell table:style-name="RwCell" office:value-type="string"><text:p text:style-name="Standard">b</text:p></table:table-cell>"#,
                r#"</table:table-row>"#,
                r#"<table:table-row table:style-name="RwRow1">"#,
                r#"<table:table-cell table:style-name="RwCell" office:value-type="string"><text:p text:style-name="Standard">c</text:p></table:table-cell>"#,
                r#"<table:table-cell table:style-name="RwCell" office:value-type="string"><text:p text:style-name="Standard"/></table:table-cell>"#,
                r#"</table:table-row>"#,
                r#"</table:table>"#,
                r#"<text:p text:style-name="Standard">fin</text:p>"#,
            )
        );

        // Rows of another shape are another table, with a style of its
        // own; a third table with the columns of the first shares its.
        let mut document = with_table("", &[29, 29], &["a", "b"], "");
        for (place, widths) in [(3, &[61][..]), (4, &[29, 29][..])] {
            let at = TextPosition::new(place, 0);
            for change in document.table_insertion(at, widths, 1).changes {
                document.apply(change);
            }
        }
        assert_eq!(
            marked(&document),
            "|<1/2 29>a|<2/2 29>b|<1/1 61>|<1/2 29>|<2/2 29>|"
        );
        let body = body_of(&document);
        assert_eq!(body.matches("<table:table ").count(), 3);
        for table in [
            r#"<table:table table:name="Table1" table:style-name="RwTable1">"#,
            r#"<table:table table:name="Table2" table:style-name="RwTable2">"#,
            r#"<table:table table:name="Table3" table:style-name="RwTable1">"#,
        ] {
            assert!(body.contains(table), "{table}");
        }
        // A list right before a table is closed first.
        let mut document = with_table("uno", &[61], &["a"], "");
        for change in document.listing(0, 0, Some(List::Bullets)) {
            document.apply(change);
        }
        assert!(body_of(&document).contains("</text:list><table:table "));
    }

    #[test]
    fn a_table_is_measured_to_fall_on_the_grid_of_the_typewriter() {
        let xml = to_fodt(&with_table("", &[19, 18, 18], &["a", "b", "c"], ""));
        // The three columns and their rules take 64 cells: 6.4 in, from
        // the middle of the first rule, half a cell in.
        assert_eq!(
            properties_of(&xml, "RwTable1"),
            pairs(&[
                ("width", "6.4in"),
                ("align", "left"),
                ("margin-left", "0.05in"),
                ("margin-top", "5.75pt"),
                ("margin-bottom", "5.75pt"),
                ("border-model", "collapsing"),
            ])
        );
        // A column: its text and three cells more.
        assert_eq!(
            properties_of(&xml, "RwTable1.A"),
            pairs(&[("column-width", "2.2in")])
        );
        assert_eq!(
            properties_of(&xml, "RwTable1.C"),
            pairs(&[("column-width", "2.1in")])
        );
        // A row of one line of text is two lines tall and is kept whole.
        assert_eq!(
            properties_of(&xml, "RwRow1"),
            pairs(&[("min-row-height", "24pt"), ("keep-together", "always")])
        );
        // The text starts a cell and a half from the rule and half a line
        // under it, less the half of the rule that is inside the cell.
        assert_eq!(
            properties_of(&xml, "RwCell"),
            pairs(&[
                ("padding-left", "0.15in"),
                ("padding-right", "0.1in"),
                ("padding-top", "5.75pt"),
                ("padding-bottom", "5.75pt"),
                ("border", "0.5pt solid #000000"),
            ])
        );
        assert!(!xml.contains("RwCellTop") && !xml.contains("RwRow2"));
        // A document without tables has none of this.
        let plain = to_fodt(&document("uno"));
        assert!(
            !plain.contains("RwTable") && !plain.contains("RwCell") && !plain.contains("RwRow")
        );

        // A row is as tall as its tallest cell.
        let long = "x".repeat(40);
        let xml = to_fodt(&with_table("", &[29, 29], &["a", &long, "c", "d"], ""));
        assert_eq!(
            properties_of(&xml, "RwRow2"),
            pairs(&[("min-row-height", "36pt"), ("keep-together", "always")])
        );
        assert!(xml.contains(r#"<table:table-row table:style-name="RwRow2">"#));
        assert!(xml.contains(r#"<table:table-row table:style-name="RwRow1">"#));
    }

    #[test]
    fn the_row_that_starts_a_page_gets_back_the_half_line_libreoffice_leaves_out() {
        // 52 lines: the first row of the table would have its text on the
        // last row of the page and no room for a rule under it, so our
        // layout starts the next page with it.
        let before = vec!["x"; 52].join("\n");
        let document = with_table(&before, &[29, 29], &["a", "b", "c", "d"], "");
        let xml = to_fodt(&document);
        let body = body_of(&document);
        assert_eq!(body.matches(r#"table:style-name="RwRow1Top""#).count(), 1);
        assert_eq!(body.matches(r#"table:style-name="RwCellTop""#).count(), 2);
        assert_eq!(body.matches(r#"table:style-name="RwRow1""#).count(), 1);
        assert_eq!(body.matches(r#"table:style-name="RwCell""#).count(), 2);
        // Half a line more than any other row, less half a rule; and its
        // text further down by as much, less the rule that is all its own.
        assert_eq!(
            properties_of(&xml, "RwRow1Top"),
            pairs(&[("min-row-height", "29.75pt"), ("keep-together", "always")])
        );
        assert_eq!(
            properties_of(&xml, "RwCellTop")[2..4],
            pairs(&[("padding-top", "11.5pt"), ("padding-bottom", "5.5pt")])
        );
        // One line less before it and the table stays on the first page.
        let before = vec!["x"; 51].join("\n");
        let xml = to_fodt(&with_table(&before, &[29, 29], &["a", "b"], ""));
        assert!(!xml.contains("Top"));
        // At the top of the first page nothing is left out.
        let xml = to_fodt(&with_table("", &[29, 29], &["a", "b"], ""));
        assert!(!xml.contains("Top"));
    }

    #[test]
    fn a_list_style_is_defined_for_each_kind_in_use_and_no_other() {
        let names = |xml: &str| -> Vec<String> {
            let tree = roxmltree::Document::parse(xml).unwrap();
            tree.descendants()
                .filter(|node| node.has_tag_name((TEXT, "list-style")))
                .filter_map(|node| node.attribute((STYLE, "name")).map(str::to_string))
                .collect()
        };
        assert!(names(&to_fodt(&document("a"))).is_empty());
        assert_eq!(names(&to_fodt(&listed(document("a"), "n"))), ["RwNumbers"]);
        let both = to_fodt(&listed(document("a\nb"), "bn"));
        assert_eq!(names(&both), ["RwBullets", "RwNumbers"]);
        // Where things go: the text half an inch in, and the label flush
        // right against a point a tenth of an inch before it.
        assert!(both.contains("fo:margin-left=\"0.5in\""));
        assert!(both.contains("fo:text-indent=\"-0.1in\""));
        assert!(both.contains("text:list-tab-stop-position=\"0.5in\""));
        assert!(both.contains("text:bullet-char=\"•\""));
        assert!(both.contains("style:num-format=\"1\" style:num-suffix=\".\""));
    }

    #[test]
    fn the_test_helpers_show_formats_as_marks() {
        let document = styled(&[("uno ", ""), ("dos", "B"), ("\n", ""), ("tres", "BIU")]);
        assert_eq!(marked(&document), "uno {B:dos}|{BIU:tres}");
        let document = aligned(document, "CJ");
        assert_eq!(marked(&document), "(C)uno {B:dos}|(J){BIU:tres}");
        assert_eq!(
            marked(&listed(document, "bn")),
            "(C)* uno {B:dos}|(J)# {BIU:tres}"
        );
    }

    #[test]
    fn characters_with_a_meaning_in_xml_are_escaped() {
        let text = "R&D <b>no</b> es \"negrita\" & 'cita' > fin";
        let xml = to_fodt(&document(text));
        assert!(xml.contains("R&amp;D &lt;b&gt;no&lt;/b&gt;"));
        assert_eq!(paragraphs_in(&xml), [text]);
    }

    #[test]
    fn spanish_text_is_written_as_is() {
        let text = "¿Qué pingüino añadió ñu? ¡Éste!";
        let xml = to_fodt(&document(text));
        assert!(xml.contains(text));
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    }

    #[test]
    fn the_file_declares_itself_a_text_document() {
        let xml = to_fodt(&document("hola"));
        let mimetype = attribute(&xml, (OFFICE, "document"), (OFFICE, "mimetype"));
        assert_eq!(mimetype, "application/vnd.oasis.opendocument.text");
    }

    #[test]
    fn the_page_is_letter_with_the_document_margins() {
        let xml = to_fodt(&document("hola"));
        let page = |name| attribute(&xml, (STYLE, "page-layout-properties"), (FO, name));
        assert_eq!(page("page-width"), "8.5in");
        assert_eq!(page("page-height"), "11in");
        assert_eq!(page("margin-top"), "1in");
        assert_eq!(page("margin-left"), "1in");
        // Right and bottom carry the slack that makes 65 x 54 cells fit.
        assert_eq!(page("margin-right"), "0.95in");
        assert_eq!(page("margin-bottom"), "0.99in");
    }

    #[test]
    fn other_page_setups_are_written_too() {
        let mut doc = document("hola");
        doc.page = PageSetup {
            width_in: 8.27,
            height_in: 11.69,
            margins: Margins {
                top: 0.5,
                bottom: 0.0,
                left: 1.5,
                right: 0.75,
            },
        };
        let xml = to_fodt(&doc);
        let page = |name| attribute(&xml, (STYLE, "page-layout-properties"), (FO, name));
        assert_eq!(page("page-width"), "8.27in");
        assert_eq!(page("page-height"), "11.69in");
        assert_eq!(page("margin-top"), "0.5in");
        assert_eq!(page("margin-left"), "1.5in");
        // The text area is 59 x 67 cells: 15 columns of left margin and 8 of
        // right margin out of 82, and 3 rows of top margin out of 70. Right
        // and bottom are what is left of the paper after that, less the slack.
        assert_eq!(page("margin-right"), "0.82in");
        assert_eq!(page("margin-bottom"), "0.013in");
    }

    #[test]
    fn the_text_is_set_like_a_typewriter() {
        let xml = to_fodt(&document("hola"));
        assert_eq!(
            attribute(&xml, (STYLE, "text-properties"), (STYLE, "font-name")),
            "Liberation Mono"
        );
        assert_eq!(
            attribute(&xml, (STYLE, "text-properties"), (FO, "font-size")),
            "12pt"
        );
        assert_eq!(
            attribute(&xml, (STYLE, "paragraph-properties"), (FO, "line-height")),
            "12pt"
        );
        assert_eq!(
            attribute(&xml, (STYLE, "paragraph-properties"), (FO, "widows")),
            "0"
        );
    }

    #[test]
    fn saving_writes_the_file_and_leaves_no_temporary_one() {
        let folder = std::env::temp_dir().join(format!("retro-odf-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("prueba.fodt");

        save_fodt(&document("uno\ndos"), &path).unwrap();
        // Saving again replaces the file.
        save_fodt(&document("tres"), &path).unwrap();

        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(paragraphs_in(&saved), ["tres"]);
        let files: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, ["prueba.fodt"]);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn saving_into_a_folder_that_does_not_exist_is_an_error() {
        let path = std::env::temp_dir()
            .join("retro-odf-no-such-folder")
            .join("prueba.fodt");
        assert!(save_fodt(&document("hola"), &path).is_err());
    }

    // ----- Pictures -----

    #[test]
    fn a_picture_is_a_frame_at_the_start_of_its_paragraph() {
        let document = with_picture(document("uno\npie\ntres"), 1, png(40, 40), (10, 6));
        let document = aligned(document, "LCL");
        let xml = to_fodt(&document);
        // A frame that hangs from the paragraph, ten cells across and six
        // lines down, and 28 cells in: where our layout centers it.
        let frame = concat!(
            "<draw:frame draw:style-name=\"RwPicture\" draw:name=\"Image1\" ",
            "text:anchor-type=\"paragraph\" svg:x=\"2.8in\" svg:y=\"0in\" ",
            "svg:width=\"1in\" svg:height=\"72pt\" draw:z-index=\"0\">",
            "<draw:image draw:mime-type=\"image/png\"><office:binary-data>"
        );
        let caption = "</office:binary-data></draw:image></draw:frame>pie</text:p>";
        let start = format!("<text:p text:style-name=\"RwFigureCenter\">{frame}");
        assert!(xml.contains(&start), "{xml}");
        assert!(xml.contains(caption), "{xml}");
        // The picture is in the file, whole.
        assert!(xml.contains(&crate::base64::encode(&png(40, 40))));
        // Its paragraph is centered and is not cut by the end of a page.
        assert_eq!(
            properties_of(&xml, "RwFigureCenter"),
            pairs(&[("text-align", "center"), ("keep-together", "always")])
        );
        // Text goes above and below the frame, never beside it, and the
        // frame is measured from the corner of its paragraph.
        let graphic = properties_of(&xml, "RwPicture");
        for expected in pairs(&[
            ("wrap", "none"),
            ("vertical-pos", "top"),
            ("vertical-rel", "paragraph"),
            ("horizontal-pos", "from-left"),
            ("horizontal-rel", "paragraph"),
            ("margin-top", "0in"),
            ("margin-bottom", "0in"),
            ("border", "none"),
            ("padding", "0in"),
        ]) {
            assert!(graphic.contains(&expected), "{expected:?} in {graphic:?}");
        }
        // The other paragraphs are as they always were.
        assert_eq!(paragraphs_in(&xml)[0], "uno");
        assert_eq!(xml.matches("<draw:frame").count(), 1);
        // Based on the style LibreOffice has for the pictures of a text,
        // which the file brings along.
        assert!(xml.contains(
            "<style:style style:name=\"RwPicture\" style:family=\"graphic\" style:parent-style-name=\"Graphics\">"
        ));
        assert!(xml.contains("<style:style style:name=\"Graphics\" style:family=\"graphic\"/>"));
    }

    #[test]
    fn a_document_without_pictures_has_nothing_about_them() {
        let xml = to_fodt(&aligned(document("uno\ndos"), "LC"));
        assert!(!xml.contains("RwPicture") && !xml.contains("RwFigure"));
        assert!(!xml.contains("<draw:") && !xml.contains("Graphics"));
    }

    #[test]
    fn each_picture_paragraph_is_placed_and_styled_by_its_alignment() {
        let mut document = document("a\nb\nc\nd");
        for index in 0..4 {
            document = with_picture(document, index, png(40, 40), (20, 5));
        }
        let xml = to_fodt(&aligned(document, "LCRJ"));
        // 65 cells across, 20 of picture: 45 free.
        for (number, (style, x)) in [
            ("RwFigure", "0in"),
            ("RwFigureCenter", "2.3in"),
            ("RwFigureRight", "4.5in"),
            ("RwFigureJustified", "0in"),
        ]
        .into_iter()
        .enumerate()
        {
            let start = format!(
                "<text:p text:style-name=\"{style}\"><draw:frame draw:style-name=\"RwPicture\" draw:name=\"Image{}\" text:anchor-type=\"paragraph\" svg:x=\"{x}\"",
                number + 1
            );
            assert!(xml.contains(&start), "{start}");
        }
        assert_eq!(
            properties_of(&xml, "RwFigure"),
            pairs(&[("keep-together", "always")])
        );
        // No style for alignments that only pictures have.
        assert!(!xml.contains("\"RwCenter\"") && !xml.contains("\"RwRight\""));
    }

    #[test]
    fn pictures_survive_a_round_trip() {
        let mut document = styled(&[
            ("Informe\n", "B"),
            ("Figura 1. ", "I"),
            ("El lago", ""),
            ("\nfin\n", ""),
        ]);
        document = with_picture(document, 1, png(960, 600), (46, 17));
        // The same picture again, smaller, with no caption.
        document = with_picture(document, 3, png(960, 600), (10, 4));
        document = aligned(document, "LCLR");
        assert_eq!(
            marked(&document),
            "{B:Informe}|[46x17](C){I:Figura 1. }El lago|fin|[10x4](R)"
        );
        let import = from_fodt(&to_fodt(&document)).unwrap();
        assert_eq!(import.lost, Vec::<String>::new());
        assert_eq!(marked(&import.document), marked(&document));
        // The file itself came back, byte for byte, and only once.
        assert_eq!(import.document, document);
        let [id] = import.document.pictures_in_use()[..] else {
            panic!("one picture expected");
        };
        assert_eq!(
            import.document.picture_data(id).unwrap().bytes(),
            png(960, 600)
        );
    }

    #[test]
    fn a_formula_is_a_room_of_its_cells_with_the_formula_inside() {
        let written = with_formula(document("antes\n(1)\ndespués"), 1, "x = \\frac{a}{b}");
        assert_eq!(marked(&written), "antes|[5x3](1)|después");
        let xml = to_fodt(&written);
        // The room: an empty text frame hanging from the paragraph, five
        // cells across and three lines down, as the drawing is on our
        // page. Over it, a frame the text does not go around, at least
        // as large, with the formula in a line of its own.
        let room = "<text:p text:style-name=\"RwFigure\"><draw:frame draw:style-name=\"RwFormulaRoom\" draw:name=\"FormulaRoom1\" text:anchor-type=\"paragraph\" svg:x=\"0in\" svg:y=\"0in\" svg:width=\"0.5in\" svg:height=\"36pt\" draw:z-index=\"0\"><draw:text-box><text:p text:style-name=\"RwFormulaLine\"/></draw:text-box></draw:frame><draw:frame draw:style-name=\"RwFormulaOver\" draw:name=\"Formula1\" text:anchor-type=\"paragraph\" svg:x=\"0in\" svg:y=\"-1.5pt\" svg:width=\"0.5in\" draw:z-index=\"1\"><draw:text-box fo:min-height=\"36pt\" fo:min-width=\"0.5in\"><text:p text:style-name=\"RwFormulaLine\">";
        assert!(xml.contains(room), "{xml}");
        // Inside, the formula as a character of a line, at the size that
        // was guessed for it, as MathML with the formula in LibreOffice's
        // notation and the LaTeX beside it.
        let formula = "<draw:frame draw:style-name=\"RwFormula\" draw:name=\"Object1\" text:anchor-type=\"as-char\" svg:width=\"25.2pt\" svg:height=\"24pt\" draw:z-index=\"1\"><draw:object><math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><semantics><mrow><mi>x</mi><mo>=</mo><mfrac><mi>a</mi><mi>b</mi></mfrac></mrow><annotation encoding=\"StarMath 5.0\">x = {{a} over {b}} %%tex: x = \\frac{a}{b}</annotation><annotation encoding=\"application/x-tex\">x = \\frac{a}{b}</annotation></semantics></math></draw:object></draw:frame></text:p></draw:text-box></draw:frame>(1)</text:p>";
        assert!(xml.contains(formula), "{xml}");
        for style in [
            "<style:style style:name=\"RwFormulaRoom\" style:family=\"graphic\" style:parent-style-name=\"Frame\">",
            "<style:style style:name=\"RwFormulaOver\" style:family=\"graphic\" style:parent-style-name=\"Frame\">",
            "<style:style style:name=\"RwFormula\" style:family=\"graphic\" style:parent-style-name=\"Formula\">",
            "<style:style style:name=\"RwFormulaLine\" style:family=\"paragraph\">",
            "<style:style style:name=\"Frame\" style:family=\"graphic\"/>",
            "<style:style style:name=\"Formula\" style:family=\"graphic\"/>",
        ] {
            assert!(xml.contains(style), "{style}");
        }
        // It is not an image: nothing of those.
        assert!(!xml.contains("RwPicture") && !xml.contains("\"Graphics\""));
        roxmltree::Document::parse(&xml).expect("well-formed XML");

        // A matrix is taller in LibreOffice than its two lines here: it
        // would run into the line after it. Its room is the frame that
        // holds it, and it grows.
        let matrix = "\\begin{bmatrix} a \\\\ b \\end{bmatrix}";
        let tall = to_fodt(&with_formula(document("(2)"), 0, matrix));
        let room = "<text:p text:style-name=\"RwFigure\"><draw:frame draw:style-name=\"RwFormulaRoom\" draw:name=\"Formula1\" text:anchor-type=\"paragraph\" svg:x=\"0in\" svg:y=\"0in\" svg:width=\"0.5in\" draw:z-index=\"0\"><draw:text-box fo:min-height=\"24pt\" fo:min-width=\"0.5in\"><text:p text:style-name=\"RwFormulaLine\"><draw:frame draw:style-name=\"RwFormula\"";
        assert!(tall.contains(room), "{tall}");
        assert!(!tall.contains("FormulaRoom1"));

        // A document without formulas has nothing about them.
        let plain = to_fodt(&document("antes\ndespués"));
        assert!(!plain.contains("Formula") && !plain.contains("\"Frame\""));
    }

    #[test]
    fn the_guess_of_the_size_of_a_formula_fits_in_its_room() {
        let cells = |cols, rows| Picture {
            id: retro_core::picture::PictureId(1),
            cols,
            rows,
        };
        // One row is one line of type; more rows add half a line each.
        let guess = |cols, rows| {
            let (width, height) = guessed_size(cells(cols, rows));
            (points(width), points(height))
        };
        assert_eq!(guess(10, 1), ("50.4pt".to_string(), "12pt".to_string()));
        assert_eq!(guess(19, 5), ("95.76pt".to_string(), "36pt".to_string()));
        for (cols, rows) in [(1, 1), (65, 2), (30, 40)] {
            let (width, height) = guessed_size(cells(cols, rows));
            assert!(width <= f32::from(cols) * 7.2 && height <= f32::from(rows) * 12.0);
        }
    }

    #[test]
    fn formulas_survive_a_round_trip() {
        let mut document = styled(&[("Raíces\n", "B"), ("(1)", "I"), ("\ntexto\n\nfin", "")]);
        document = with_formula(document, 1, "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}");
        document = with_formula(document, 3, "a < b \\& \\text{más}");
        document = with_picture(document, 4, png(96, 96), (10, 6));
        document = aligned(document, "LCLRL");
        assert_eq!(
            marked(&document),
            "{B:Raíces}|[19x4](C){I:(1)}|texto|[9x1](R)|[10x6]fin"
        );
        let import = from_fodt(&to_fodt(&document)).unwrap();
        assert_eq!(import.lost, Vec::<String>::new());
        assert_eq!(import.document, document);
        // What came back is the formula as it was written, to the letter.
        let picture = import.document.paragraphs()[3].picture().unwrap();
        let data = import.document.picture_data(picture.id).unwrap();
        assert_eq!(data.formula(), Some("a < b \\& \\text{más}"));
    }

    #[test]
    fn a_picture_the_document_does_not_have_is_written_as_its_text() {
        use retro_core::document::{Change, ParagraphStyle};
        use retro_core::picture::{Picture, PictureId};
        let mut document = aligned(document("uno\npie"), "LC");
        let style = document.paragraphs()[1].style();
        let picture = Picture {
            id: PictureId(7),
            cols: 10,
            rows: 6,
        };
        document.apply(Change::Restyle {
            paragraph: 1,
            from: style,
            to: ParagraphStyle {
                picture: Some(picture),
                ..style
            },
        });
        let xml = to_fodt(&document);
        assert!(!xml.contains("<draw:") && !xml.contains("RwFigure"));
        assert_eq!(paragraphs_in(&xml), ["uno", "pie"]);
        let import = from_fodt(&xml).unwrap();
        assert_eq!(marked(&import.document), "uno|(C)pie");
        assert_eq!(import.lost, Vec::<String>::new());
    }
}
