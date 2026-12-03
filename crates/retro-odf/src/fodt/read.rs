//! Reading an OpenDocument Text file: a flat one (`.fodt`), or the XML
//! files of a package (`.odt`), which `odt.rs` takes out of their ZIP.
//!
//! Retro Writer holds much less than OpenDocument can express: paragraphs of
//! plain text on a page with margins. A file written by LibreOffice may have
//! tables, images, bold text and a hundred other things. The reader keeps
//! the text it finds and makes a list of every kind of thing it had to leave
//! out, so the editor can warn before such a file is saved over.
//!
//! The rule for that list is strict: whatever the reader does not positively
//! recognize as harmless counts as lost.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use retro_core::document::{
    Alignment, CELL_FRAME, Cell, Document, Format, List, Paragraph, ParagraphStyle, even_widths,
};
use retro_core::page::{CPI, LPI, Margins, PageSetup};
use retro_core::picture::{Picture, PictureData, cells_for, natural_cols};
use roxmltree::Node;

use super::{CHAR_WIDTH_PT, FO, FONT, LINE_HEIGHT_PT, MIMETYPE, OFFICE, STYLE, TEXT};
use crate::base64;

const TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
/// LibreOffice's own bookkeeping attributes, such as revision numbers.
const OFFICEOOO: &str = "http://openoffice.org/2009/office";

/// A document read from a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub document: Document,
    /// The kinds of content in the file that the document does not hold,
    /// such as `"tables"`, in alphabetical order. Empty when nothing was
    /// left out, as with files written by Retro Writer itself.
    pub lost: Vec<String>,
}

/// Reads the file at `path`. The error is a sentence for the user.
pub fn open_fodt(path: &Path) -> Result<Import, String> {
    let xml = fs::read_to_string(path).map_err(|error| error.to_string())?;
    from_fodt(&xml)
}

/// Reads the text of a `.fodt` file.
pub fn from_fodt(xml: &str) -> Result<Import, String> {
    let tree = parse(xml)?;
    let root = tree.root_element();
    if !root.has_tag_name((OFFICE, "document"))
        || root.attribute((OFFICE, "mimetype")) != Some(MIMETYPE)
    {
        return Err(NOT_A_TEXT_FILE.to_string());
    }
    // A flat file has its pictures inside, not in files beside it.
    let parts = Parts {
        styles: root,
        content: root,
    };
    read(parts, &HashMap::new())
}

/// Reads the two XML files of an `.odt` package that hold the document:
/// `content.xml` and, if the package has it, `styles.xml`. `files` are
/// the other files of the package that the text may name, such as its
/// pictures, each under its path in the package.
pub(crate) fn from_package(
    content: &str,
    styles: Option<&str>,
    files: &HashMap<String, Vec<u8>>,
) -> Result<Import, String> {
    let content = parse(content)?;
    let styles = styles.map(parse).transpose()?;
    let content = content.root_element();
    // Without a styles file there is nowhere to look but the content.
    let styles = styles.as_ref().map_or(content, |tree| tree.root_element());
    if !content.has_tag_name((OFFICE, "document-content")) {
        return Err(NOT_A_TEXT_FILE.to_string());
    }
    read(Parts { styles, content }, files)
}

const NOT_A_TEXT_FILE: &str = "it is not an OpenDocument text file";

fn parse(xml: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse(xml).map_err(|error| format!("it is not valid XML ({error})"))
}

/// Where the things of a file are. A flat file has everything under one
/// element. A package keeps the styles of the whole document in one file,
/// and the text, with the styles made for it, in another.
#[derive(Clone, Copy)]
struct Parts<'doc, 'input> {
    styles: Node<'doc, 'input>,
    content: Node<'doc, 'input>,
}

impl<'doc, 'input> Parts<'doc, 'input> {
    /// Every element of the file, the styles file first. Where both files
    /// have a style with the same name, the text means the one that comes
    /// with it: the one seen last here.
    fn elements(self) -> impl Iterator<Item = Node<'doc, 'input>> {
        let styles = (self.styles != self.content).then(|| self.styles.descendants());
        styles
            .into_iter()
            .flatten()
            .chain(self.content.descendants())
    }
}

/// Reads a document from its parts.
fn read(parts: Parts, files: &HashMap<String, Vec<u8>>) -> Result<Import, String> {
    // The page comes first: a table needs to know how wide it is, and a
    // picture how much room there is.
    let page = page_setup(parts);
    let (columns, fancy_cells) = table_styles(parts);
    let area = page.unwrap_or_else(PageSetup::letter).text_area();
    let mut reader = Reader {
        looks: looks(parts),
        list_kinds: list_kinds(parts),
        columns,
        fancy_cells,
        cols: area.cols,
        rows: area.rows,
        files,
        paragraphs: Vec::new(),
        pictures: Vec::new(),
        frames: 0,
        lost: BTreeSet::new(),
    };

    if !is_typewriter(parts) {
        reader.lose("fonts and line spacing");
    }
    let has_header_or_footer = parts
        .elements()
        .any(|node| node.has_tag_name((STYLE, "header")) || node.has_tag_name((STYLE, "footer")));
    if has_header_or_footer {
        reader.lose("headers and footers");
    }

    let body = parts
        .content
        .descendants()
        .find(|node| node.has_tag_name((OFFICE, "text")))
        .ok_or("it has no text body")?;
    reader.read_blocks(body);

    let page = page.unwrap_or_else(|| {
        reader.lose("page size");
        PageSetup::letter()
    });

    let mut document = Document::from_paragraphs(page, reader.paragraphs);
    for picture in reader.pictures {
        document.add_picture(picture);
    }
    Ok(Import {
        document,
        lost: reader.lost.into_iter().map(str::to_string).collect(),
    })
}

/// What is gathered while walking the file.
struct Reader<'doc, 'files> {
    /// What every style of the file says about how text looks.
    looks: Looks<'doc>,
    /// What kind of list every list style of the file makes, and whether it
    /// is a plain one of that kind.
    list_kinds: HashMap<&'doc str, (List, bool)>,
    /// How wide every table column style of the file is, in inches.
    columns: HashMap<&'doc str, f32>,
    /// The table cell styles that say more than Retro Writer keeps: a
    /// background, or no rules.
    fancy_cells: BTreeSet<&'doc str>,
    /// How many characters fit across the text area of the page.
    cols: u16,
    /// How many lines fit down it.
    rows: u16,
    /// The files that come with the text, by their path: its pictures.
    files: &'files HashMap<String, Vec<u8>>,
    /// The paragraphs found so far.
    paragraphs: Vec<Paragraph>,
    /// The pictures those paragraphs show.
    pictures: Vec<Arc<PictureData>>,
    /// How many frames have been found in the text, read or not.
    frames: usize,
    /// The kinds of content left out so far.
    lost: BTreeSet<&'static str>,
}

impl<'doc> Reader<'doc, '_> {
    fn lose(&mut self, what: &'static str) {
        self.lost.insert(what);
    }

    /// What the style called `name`, of the given family, says. No name
    /// means no style. A name the file does not define could mean anything,
    /// so it counts as formatting that cannot be kept.
    fn look(&self, family: &'static str, name: Option<&str>) -> Look {
        match name {
            None => Look::default(),
            Some(name) => self.looks.get(&(family, name)).copied().unwrap_or(Look {
                other: true,
                ..Look::default()
            }),
        }
    }

    /// Reads the block-level children of `parent`: paragraphs and the things
    /// that sit between paragraphs.
    fn read_blocks(&mut self, parent: Node<'doc, '_>) {
        for node in parent.children().filter(Node::is_element) {
            self.read_block(node);
        }
    }

    fn read_block(&mut self, node: Node<'doc, '_>) {
        let name = node.tag_name();
        match (name.namespace(), name.name()) {
            (Some(TEXT), "p") => self.read_paragraph(node, None),
            (Some(TEXT), "h") => {
                self.lose("headings");
                self.read_paragraph(node, None);
            }
            (Some(TEXT), "list") => self.read_list(node, None, 1),
            (Some(TABLE), "table") => self.read_table(node),
            (Some(TEXT), "section") => {
                self.lose("sections");
                self.read_blocks(node);
            }
            (
                Some(TEXT),
                "table-of-content" | "alphabetical-index" | "illustration-index" | "table-index",
            )
            | (Some(TEXT), "object-index" | "user-index" | "bibliography") => {
                self.lose("indexes");
                for part in node
                    .children()
                    .filter(|part| part.has_tag_name((TEXT, "index-body")))
                {
                    self.read_blocks(part);
                }
            }
            (Some(TEXT), "index-title") => self.read_blocks(node),
            (Some(TEXT), "tracked-changes") => self.lose("tracked changes"),
            (Some(OFFICE), "forms") => {
                // LibreOffice always writes this element; it matters only
                // when there are form controls inside.
                if node.children().any(|child| child.is_element()) {
                    self.lose("forms");
                }
            }
            // A hint about where LibreOffice broke the page, and declarations
            // that LibreOffice writes in every file: nothing to keep.
            (
                Some(TEXT),
                "soft-page-break" | "sequence-decls" | "variable-decls" | "user-field-decls",
            ) => {}
            (Some(DRAW), "frame") => {
                // A frame between paragraphs is fixed to a page, not to
                // the text. Its picture is kept, in a paragraph here.
                let mut paragraph = Paragraph::default();
                let before = self.pictures.len();
                self.read_frame(node, &mut paragraph, &mut true);
                if self.pictures.len() > before {
                    self.lose("image placement");
                    self.paragraphs.push(paragraph);
                }
            }
            (Some(DRAW), _) => self.lose("images and drawings"),
            _ => self.lose("other content"),
        }
    }

    /// Reads a table. One that is a plain grid becomes a table: every row
    /// with the same number of cells, and one paragraph in each. Of any
    /// other (cells merged, tables inside tables, rows of different
    /// lengths) the text is kept, one paragraph after another.
    fn read_table(&mut self, table: Node<'doc, '_>) {
        let mut shape = TableShape {
            is_plain: true,
            ..TableShape::default()
        };
        shape.gather(table);
        let count = shape.rows.first().map_or(0, Vec::len);
        let is_grid = shape.is_plain
            && u8::try_from(count).is_ok_and(|count| count > 0)
            && shape.rows.iter().all(|row| row.len() == count);
        let widths = is_grid.then(|| self.widths_of(&shape, count)).flatten();
        let Some(widths) = widths else {
            self.lose("tables");
            for cell in shape.rows.iter().flatten() {
                self.read_blocks(*cell);
            }
            return;
        };
        if shape.has_headings {
            self.lose("repeated table headings");
        }
        for row in &shape.rows {
            for (column, (cell, &width)) in row.iter().zip(&widths).enumerate() {
                let is_fancy = cell
                    .attribute((TABLE, "style-name"))
                    .is_some_and(|style| self.fancy_cells.contains(style));
                if is_fancy {
                    self.lose("table formatting");
                }
                // What is in the cell, read as if it were on its own.
                let outside = std::mem::take(&mut self.paragraphs);
                self.read_blocks(*cell);
                let inside = std::mem::replace(&mut self.paragraphs, outside);
                // A cell is one paragraph here. More than one are put one
                // after another with a space between, and noted.
                if inside.len() > 1 || inside.iter().any(|part| part.list().is_some()) {
                    self.lose("table cell contents");
                }
                // And it has no room for a picture: only the text is kept.
                if inside.iter().any(|part| part.picture().is_some()) {
                    self.lose("images and drawings");
                }
                let mut paragraph = Paragraph::default();
                for (number, part) in inside.iter().enumerate() {
                    if number > 0 {
                        paragraph.push(' ', Format::default());
                    }
                    for (&character, &format) in part.chars().iter().zip(part.formats()) {
                        paragraph.push(character, format);
                    }
                }
                paragraph.set_style(ParagraphStyle {
                    alignment: inside.first().map(Paragraph::alignment).unwrap_or_default(),
                    // In range: `count` fits in a `u8`, and so do widths.
                    cell: Some(Cell {
                        column: column as u8,
                        columns: count as u8,
                        width,
                    }),
                    ..ParagraphStyle::default()
                });
                self.paragraphs.push(paragraph);
            }
        }
    }

    /// How many characters fit across each column of a table that is a
    /// plain grid of `count` columns. Our own tables say it exactly: a
    /// column is as wide as its text and three cells more. For any other
    /// width the columns are made to share the page, and that is noted.
    /// `None` when not even that fits.
    fn widths_of(&mut self, shape: &TableShape<'doc, '_>, count: usize) -> Option<Vec<u8>> {
        let exact: Option<Vec<u8>> = (shape.columns.len() == count)
            .then(|| {
                shape
                    .columns
                    .iter()
                    .map(|style| {
                        let cells = self.columns.get((*style)?)? * CPI;
                        let whole = cells.round();
                        let for_text = whole - f32::from(CELL_FRAME);
                        ((cells - whole).abs() < 0.05 && (1.0..=255.0).contains(&for_text))
                            .then_some(for_text as u8)
                    })
                    .collect()
            })
            .flatten();
        let fits = |widths: &Vec<u8>| {
            let across: u16 = widths
                .iter()
                .map(|&width| u16::from(width) + CELL_FRAME)
                .sum();
            across < self.cols
        };
        match exact.filter(fits) {
            Some(widths) => Some(widths),
            None => {
                let widths = even_widths(count, self.cols)?;
                self.lose("table measures");
                Some(widths)
            }
        }
    }

    /// Reads a list: every item becomes a paragraph that is an item of a
    /// list of the same kind.
    ///
    /// Retro Writer has lists of one level, with bullets or with numbers
    /// that count from 1. Whatever else a list has is noted as lost: other
    /// levels, other ways of numbering, items with several paragraphs.
    /// `outer` is the kind of the list this one is inside of, and `level`
    /// how deep it is.
    fn read_list(&mut self, node: Node<'doc, '_>, outer: Option<List>, level: usize) {
        // A list says which style it follows; a list inside another one
        // usually does not, and follows the same.
        let named = node
            .attribute((TEXT, "style-name"))
            .and_then(|name| self.list_kinds.get(name).copied());
        let (kind, is_plain) = match (named, outer) {
            (Some(found), _) => found,
            (None, Some(kind)) => (kind, true),
            // No style to go by: bullets, as LibreOffice shows it.
            (None, None) => (List::Bullets, false),
        };
        let continues = node.attribute((TEXT, "continue-numbering")) == Some("true")
            || node.has_attribute((TEXT, "continue-list"));
        // Two numbered lists one right after the other each count from 1;
        // here they would become a single list.
        let follows_numbers = kind == List::Numbers
            && level == 1
            && self
                .paragraphs
                .last()
                .is_some_and(|paragraph| paragraph.list() == Some(List::Numbers));
        if !is_plain || level > 1 || continues || follows_numbers {
            self.lose("list details");
        }

        for item in node.children().filter(Node::is_element) {
            // A header is a line inside the list with no bullet or number.
            let is_item = item.has_tag_name((TEXT, "list-item"));
            if !is_item || item.has_attribute((TEXT, "start-value")) {
                self.lose("list details");
            }
            let mut is_first = true;
            for block in item.children().filter(Node::is_element) {
                let is_text = block.has_tag_name((TEXT, "p")) || block.has_tag_name((TEXT, "h"));
                if block.has_tag_name((TEXT, "list")) {
                    self.read_list(block, Some(kind), level + 1);
                } else if is_text && is_item && is_first {
                    if block.has_tag_name((TEXT, "h")) {
                        self.lose("headings");
                    }
                    self.read_paragraph(block, Some(kind));
                } else {
                    // More paragraphs of the same item, or something that is
                    // not text: kept, but not as part of the list.
                    self.lose("list details");
                    self.read_block(block);
                }
                is_first = false;
            }
        }
    }

    /// Reads a paragraph. `list` says whether it is an item of a list.
    fn read_paragraph(&mut self, node: Node<'doc, '_>, list: Option<List>) {
        let look = self.look("paragraph", node.attribute((TEXT, "style-name")));
        if look.other {
            self.lose("paragraph formatting");
        }
        // A paragraph style can make all of its text bold, italic or
        // underlined. LibreOffice writes it that way when a whole paragraph
        // has the format.
        let format = look.over(Format::default());

        let mut paragraph = Paragraph::default();
        paragraph.set_style(ParagraphStyle {
            alignment: look.alignment.unwrap_or_default(),
            list,
            ..ParagraphStyle::default()
        });
        // OpenDocument drops spaces at the start of a paragraph, which is the
        // same as saying the paragraph starts right after a space.
        let mut after_space = true;
        let frames = self.frames;
        self.read_inline(node, &mut paragraph, &mut after_space, format);
        self.paragraphs.push(paragraph);
        // Staying whole on one page is what a paragraph with a picture
        // does here anyway. For one with no frame in it, it is something
        // not kept.
        if look.kept_whole == Some(true) && self.frames == frames {
            self.lose("paragraph formatting");
        }
    }

    /// The picture that a `<draw:image>` element holds or names, if it is
    /// one of the kinds a document takes.
    fn picture_of(&self, image: Node<'doc, '_>) -> Option<PictureData> {
        let inside = image
            .children()
            .find(|child| child.has_tag_name((OFFICE, "binary-data")));
        let bytes = match inside {
            Some(data) => base64::decode(data.text()?)?,
            None => {
                let path = image.attribute((XLINK, "href"))?;
                let path = path.strip_prefix("./").unwrap_or(path);
                self.files.get(path)?.clone()
            }
        };
        PictureData::from_bytes(bytes)
    }

    /// Reads a frame found in a paragraph. If it holds a picture, the
    /// paragraph gets it: the picture goes above its text, as its own
    /// files have it. A picture found after some text, or after another
    /// picture, starts a paragraph of its own there.
    ///
    /// A formula is a picture too: the frame that is its room, with the
    /// formula inside, gives the paragraph a formula above its text.
    ///
    /// The paragraphs of a text box are kept, before this one. Anything
    /// else a frame can hold (a drawing, a chart, a formula written in
    /// another program) is left out.
    fn read_frame(
        &mut self,
        frame: Node<'doc, '_>,
        paragraph: &mut Paragraph,
        after_space: &mut bool,
    ) {
        self.frames += 1;
        // An empty text box says nothing. Ours keep the room of a formula
        // with one.
        if is_empty_box(frame) {
            return;
        }
        let found = match formula_object(frame) {
            Some(object) => match self.formula_of(object) {
                Ok(formula) => Some(formula),
                Err(what) => {
                    self.lose(what);
                    None
                }
            },
            None => self.image_of_frame(frame),
        };
        if let Some((data, cols, rows)) = found {
            self.place_picture(frame, data, cols, rows, paragraph, after_space);
        }
    }

    /// The image a frame holds, and the cells it takes. `None`, with what
    /// was lost noted, if the frame holds something else.
    fn image_of_frame(&mut self, frame: Node<'doc, '_>) -> Option<(PictureData, u8, u8)> {
        let text_box = frame
            .children()
            .find(|child| child.has_tag_name((DRAW, "text-box")));
        if let Some(text_box) = text_box {
            self.lose("text boxes");
            self.read_blocks(text_box);
            return None;
        }
        // Several pictures in one frame are the same one in several
        // kinds of file: the first that can be read is the one.
        let data = frame
            .children()
            .filter(|child| child.has_tag_name((DRAW, "image")))
            .find_map(|image| self.picture_of(image));
        let Some(data) = data else {
            self.lose("images and drawings");
            return None;
        };

        // Whole cells, as our own files have them, are taken as they
        // are. Any other size is made of whole cells, as near as can be.
        let length = |name: &str| frame.attribute((SVG, name)).and_then(parse_length);
        let most = (self.cols, self.rows.saturating_sub(1));
        let in_cells = length("width")
            .zip(length("height"))
            .map(|(width, height)| (width * CPI, height * LPI));
        let is_whole = |cells: f32, most: u16| {
            (cells - cells.round()).abs() < 0.05 && (1.0..=f32::from(most)).contains(&cells.round())
        };
        let (cols, rows) = match in_cells {
            // In range: both were just checked against what a page holds.
            Some((cols, rows)) if is_whole(cols, most.0) && is_whole(rows, most.1) => {
                (cols.round() as u8, rows.round() as u8)
            }
            _ => {
                self.lose("image sizes");
                let cols = match in_cells {
                    // In range: limited to what a `u16` holds just before.
                    Some((cols, _)) => cols.round().clamp(1.0, f32::from(u16::MAX)) as u16,
                    None => natural_cols(data.width()),
                };
                cells_for(data.width(), data.height(), cols, most)
            }
        };

        Some((data, cols, rows))
    }

    /// The formula of an embedded object, and the cells its drawing
    /// takes. The error is what is lost: the object is something else, or
    /// a formula that does not come with the LaTeX it was written with,
    /// as ours do: one written in another program, or changed there.
    fn formula_of(&self, object: Node<'doc, '_>) -> Result<(PictureData, u8, u8), &'static str> {
        const NOT_OURS: &str = "formulas written in other programs";
        const NOT_A_FORMULA: &str = "images and drawings";
        let latex = |math: Node| -> Option<String> {
            let annotation = |encoding: &str| {
                let found = math.descendants().find(|node| {
                    node.has_tag_name((MATHML, "annotation"))
                        && node.attribute("encoding") == Some(encoding)
                })?;
                found.text()
            };
            // Ours has the LaTeX it was written with. One that LibreOffice
            // saved again has lost it, but not the text in LibreOffice's
            // own notation, which ends with a note of the LaTeX: that note
            // is good for as long as the formula was not changed there.
            match annotation(retro_math::TEX_ENCODING) {
                Some(latex) => Some(latex.to_string()),
                None => retro_math::from_starmath(annotation(retro_math::STARMATH_ENCODING)?),
            }
        };
        let inside = object
            .children()
            .find(|child| child.has_tag_name((MATHML, "math")));
        let source = match inside {
            // A `.fodt` has the formula right there.
            Some(math) => latex(math).ok_or(NOT_OURS)?,
            // A package has it in a folder of its own.
            None => {
                let path = object.attribute((XLINK, "href")).ok_or(NOT_A_FORMULA)?;
                let path = path.strip_prefix("./").unwrap_or(path);
                let path = format!("{}/content.xml", path.trim_end_matches('/'));
                let bytes = self.files.get(&path).ok_or(NOT_A_FORMULA)?;
                let text = std::str::from_utf8(bytes).map_err(|_| NOT_A_FORMULA)?;
                let parsed = roxmltree::Document::parse(text).map_err(|_| NOT_A_FORMULA)?;
                let math = parsed.root_element();
                if !math.has_tag_name((MATHML, "math")) {
                    return Err(NOT_A_FORMULA);
                }
                latex(math).ok_or(NOT_OURS)?
            }
        };
        // Its size is the size of its drawing, whatever the frame says.
        let drawing = retro_math::draw(&source).map_err(|_| NOT_OURS)?;
        let cols = u8::try_from(drawing.cols()).map_err(|_| NOT_OURS)?;
        let rows = u8::try_from(drawing.rows().len()).map_err(|_| NOT_OURS)?;
        Ok((PictureData::of_formula(&source), cols, rows))
    }

    /// Gives a paragraph the picture that was found in a frame.
    fn place_picture(
        &mut self,
        frame: Node<'doc, '_>,
        data: PictureData,
        cols: u8,
        rows: u8,
        paragraph: &mut Paragraph,
        after_space: &mut bool,
    ) {
        // Where it was: hanging from the start of its paragraph, as here,
        // or somewhere a picture cannot be in this program.
        let anchor = frame.attribute((TEXT, "anchor-type"));
        let mut is_in_place = matches!(anchor, Some("paragraph" | "char"));
        if !paragraph.is_empty() || paragraph.picture().is_some() {
            is_in_place = false;
            let alignment = paragraph.alignment();
            self.paragraphs.push(std::mem::take(paragraph));
            paragraph.set_style(ParagraphStyle {
                alignment,
                ..ParagraphStyle::default()
            });
            *after_space = true;
        }
        if !is_in_place {
            self.lose("image placement");
        }
        if paragraph.list().is_some() {
            // A paragraph with a picture is not an item of a list.
            self.lose("list details");
        }
        let picture = Picture {
            id: data.id(),
            cols,
            rows,
        };
        paragraph.set_style(ParagraphStyle {
            alignment: paragraph.alignment(),
            picture: Some(picture),
            ..ParagraphStyle::default()
        });
        self.pictures.push(Arc::new(data));
    }

    /// Adds a character to a paragraph, noting it if it cannot be stored.
    fn push(&mut self, paragraph: &mut Paragraph, character: char, format: Format) {
        if !paragraph.push(character, format) {
            self.lose("characters that are not one cell wide");
        }
    }

    /// Reads what is inside a paragraph: text, and elements mixed in with
    /// it. `format` is how the text looks at this point.
    fn read_inline(
        &mut self,
        parent: Node<'doc, '_>,
        paragraph: &mut Paragraph,
        after_space: &mut bool,
        format: Format,
    ) {
        for node in parent.children() {
            if node.is_text() {
                // Line breaks and tabs in the XML count as spaces, and several
                // spaces in a row count as one.
                for character in node.text().unwrap_or_default().chars() {
                    let is_space = matches!(character, ' ' | '\t' | '\n' | '\r');
                    if !is_space {
                        self.push(paragraph, character, format);
                    } else if !*after_space {
                        self.push(paragraph, ' ', format);
                    }
                    *after_space = is_space;
                }
                continue;
            }
            if !node.is_element() {
                continue;
            }

            let name = node.tag_name();
            match (name.namespace(), name.name()) {
                (Some(TEXT), "s") => {
                    // Spaces written out one by one: `text:c` says how many.
                    let count = node
                        .attribute((TEXT, "c"))
                        .and_then(|count| count.parse().ok())
                        .unwrap_or(1);
                    for _ in 0..count {
                        self.push(paragraph, ' ', format);
                    }
                    // LibreOffice keeps a plain space that follows one of
                    // these elements, so they do not count as a space here.
                    *after_space = false;
                }
                (Some(TEXT), "tab") => {
                    self.lose("tabs");
                    self.push(paragraph, ' ', format);
                    *after_space = false;
                }
                (Some(TEXT), "line-break") => {
                    // A new line inside a paragraph becomes a new paragraph.
                    self.lose("line breaks");
                    // The rest keeps the alignment; if this is an item of a
                    // list, the rest is not a second item.
                    let alignment = paragraph.alignment();
                    self.paragraphs.push(std::mem::take(paragraph));
                    paragraph.set_style(ParagraphStyle {
                        alignment,
                        ..ParagraphStyle::default()
                    });
                    *after_space = false;
                }
                (Some(TEXT), "span") => {
                    // Bold, italic and underline are kept. Whatever else the
                    // style sets (a color, a size) is not.
                    let look = self.look("text", node.attribute((TEXT, "style-name")));
                    if look.other {
                        self.lose("other character formatting");
                    }
                    self.read_inline(node, paragraph, after_space, look.over(format));
                }
                (Some(TEXT), "a") => {
                    self.lose("links");
                    self.read_inline(node, paragraph, after_space, format);
                }
                (Some(TEXT), "soft-page-break") => {}
                (Some(TEXT), "note") => self.lose("footnotes"),
                (Some(TEXT), "bookmark" | "bookmark-start" | "bookmark-end") => {
                    self.lose("bookmarks")
                }
                (Some(TEXT), "change" | "change-start" | "change-end") => {
                    self.lose("tracked changes")
                }
                (Some(OFFICE), "annotation" | "annotation-end") => self.lose("comments"),
                (Some(DRAW), "frame") => self.read_frame(node, paragraph, after_space),
                (Some(DRAW), _) => self.lose("images and drawings"),
                _ => {
                    // Fields such as the page number or the date carry the
                    // text they showed when the file was saved. Keep that.
                    self.lose("fields");
                    self.read_inline(node, paragraph, after_space, format);
                }
            }
        }
    }
}

/// Finds out what kind of list each list style of the file makes, going by
/// its first level, and whether it is a plain list of that kind: bullets,
/// or numbers written 1, 2, 3 that start at 1.
fn list_kinds<'doc>(parts: Parts<'doc, '_>) -> HashMap<&'doc str, (List, bool)> {
    let mut kinds = HashMap::new();
    for style in parts
        .elements()
        .filter(|node| node.has_tag_name((TEXT, "list-style")))
    {
        let Some(name) = style.attribute((STYLE, "name")) else {
            continue;
        };
        let first_level = style
            .children()
            .find(|level| level.is_element() && level.attribute((TEXT, "level")) == Some("1"));
        let kind = match first_level {
            Some(level) if level.has_tag_name((TEXT, "list-level-style-bullet")) => {
                (List::Bullets, true)
            }
            Some(level) if level.has_tag_name((TEXT, "list-level-style-number")) => {
                let counts_from_one = level
                    .attribute((TEXT, "start-value"))
                    .is_none_or(|start| start == "1");
                let is_arabic = level.attribute((STYLE, "num-format")) == Some("1");
                (List::Numbers, counts_from_one && is_arabic)
            }
            // A picture as a bullet, or a style with no first level.
            _ => (List::Bullets, false),
        };
        kinds.insert(name, kind);
    }
    kinds
}

/// What a style says about how text looks.
///
/// For each of the things Retro Writer keeps (three attributes of the
/// characters and the alignment of the paragraph) a style can set it or say
/// nothing (`None`), in which case the text looks the way it would without
/// the style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Look {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    alignment: Option<Alignment>,
    /// Whether the paragraph is to stay whole on one page.
    kept_whole: Option<bool>,
    /// Whether the style sets anything else: a color, a size, an indent...
    other: bool,
}

impl Look {
    /// The format of text that had `format` once this style is put on it.
    fn over(self, format: Format) -> Format {
        Format {
            bold: self.bold.unwrap_or(format.bold),
            italic: self.italic.unwrap_or(format.italic),
            underline: self.underline.unwrap_or(format.underline),
        }
    }

    /// This look with the things `child` says replacing what it says.
    fn then(self, child: Look) -> Look {
        Look {
            bold: child.bold.or(self.bold),
            italic: child.italic.or(self.italic),
            underline: child.underline.or(self.underline),
            alignment: child.alignment.or(self.alignment),
            kept_whole: child.kept_whole.or(self.kept_whole),
            other: self.other || child.other,
        }
    }
}

/// What a `<table:table>` element is made of.
#[derive(Default)]
struct TableShape<'doc, 'input> {
    /// The name of the style of each column, when it has one.
    columns: Vec<Option<&'doc str>>,
    /// The cells of each row.
    rows: Vec<Vec<Node<'doc, 'input>>>,
    /// False once something is found that a plain grid does not have:
    /// cells that span several columns or rows, or a table inside a cell.
    is_plain: bool,
    /// Whether some rows are marked to be repeated on every page.
    has_headings: bool,
}

impl<'doc, 'input> TableShape<'doc, 'input> {
    /// Notes the columns and the rows of a table, or of a group of them
    /// inside a table.
    fn gather(&mut self, parent: Node<'doc, 'input>) {
        let repeated = |node: Node, name: &str| {
            node.attribute((TABLE, name))
                .and_then(|count| count.parse::<usize>().ok())
                .unwrap_or(1)
        };
        for node in parent.children().filter(Node::is_element) {
            match node.tag_name().name() {
                "table-column" => {
                    let style = node.attribute((TABLE, "style-name"));
                    let count = repeated(node, "number-columns-repeated").min(1024);
                    self.columns.extend(std::iter::repeat_n(style, count));
                }
                "table-row" => {
                    let mut cells = Vec::new();
                    for cell in node.children().filter(Node::is_element) {
                        let spans = repeated(cell, "number-columns-spanned") > 1
                            || repeated(cell, "number-rows-spanned") > 1
                            || repeated(cell, "number-columns-repeated") > 1;
                        let holds_a_table = cell
                            .descendants()
                            .any(|inner| inner.has_tag_name((TABLE, "table")));
                        match cell.tag_name().name() {
                            "table-cell" if !spans && !holds_a_table => cells.push(cell),
                            "table-cell" => {
                                self.is_plain = false;
                                cells.push(cell);
                            }
                            // The room of a cell merged into another.
                            "covered-table-cell" => self.is_plain = false,
                            _ => {}
                        }
                    }
                    if repeated(node, "number-rows-repeated") > 1 {
                        self.is_plain = false;
                    }
                    self.rows.push(cells);
                }
                "table-header-rows" => {
                    self.has_headings = true;
                    self.gather(node);
                }
                // Groups of columns or rows: they are inside.
                "table-rows"
                | "table-row-group"
                | "table-columns"
                | "table-column-group"
                | "table-header-columns" => self.gather(node),
                _ => {}
            }
        }
    }
}

/// What the table styles of a file say that matters here: how wide every
/// column style is, in inches, and which cell styles have a background
/// color or do without rules.
fn table_styles<'doc>(parts: Parts<'doc, '_>) -> (HashMap<&'doc str, f32>, BTreeSet<&'doc str>) {
    let mut columns = HashMap::new();
    let mut fancy_cells = BTreeSet::new();
    for style in parts
        .elements()
        .filter(|node| node.has_tag_name((STYLE, "style")))
    {
        let Some(name) = style.attribute((STYLE, "name")) else {
            continue;
        };
        let properties = |element: &str| {
            style
                .children()
                .find(|node| node.has_tag_name((STYLE, element)))
        };
        match style.attribute((STYLE, "family")) {
            Some("table-column") => {
                let width = properties("table-column-properties")
                    .and_then(|node| node.attribute((STYLE, "column-width")))
                    .and_then(parse_length);
                if let Some(width) = width {
                    columns.insert(name, width);
                }
            }
            Some("table-cell") => {
                let is_fancy = properties("table-cell-properties").is_some_and(|node| {
                    let color = node.attribute((FO, "background-color"));
                    color.is_some_and(|color| color != "transparent")
                        || node.attribute((FO, "border")) == Some("none")
                });
                if is_fancy {
                    fancy_cells.insert(name);
                }
            }
            _ => {}
        }
    }
    (columns, fancy_cells)
}

/// The look of every style in a file, by family ("paragraph" or "text") and
/// name.
type Looks<'doc> = HashMap<(&'static str, &'doc str), Look>;

/// Reads what every style of the file says, the styles it is based on
/// included.
///
/// LibreOffice gives most paragraphs a style of their own (`P1`, `P2`...)
/// even when nothing was formatted, only to carry its bookkeeping numbers.
/// Those come out as an empty look, which is what makes them harmless.
fn looks<'doc>(parts: Parts<'doc, '_>) -> Looks<'doc> {
    // First what each style says by itself, and which style it is based on.
    let mut own: HashMap<(&'static str, &'doc str), (Look, Option<&'doc str>)> = HashMap::new();
    for style in parts
        .elements()
        .filter(|node| node.has_tag_name((STYLE, "style")))
    {
        let family = match style.attribute((STYLE, "family")) {
            Some("paragraph") => "paragraph",
            Some("text") => "text",
            _ => continue,
        };
        if let Some(name) = style.attribute((STYLE, "name")) {
            let parent = style.attribute((STYLE, "parent-style-name"));
            own.insert((family, name), (own_look(style), parent));
        }
    }

    // Then each one on top of the style it is based on, and that one on top
    // of its own base, and so on.
    let mut looks = Looks::new();
    for &(family, name) in own.keys() {
        let mut chain = Vec::new();
        let mut current = Some(name);
        while let Some(style) = current {
            // A style based on itself, directly or not, would never end.
            if chain.len() > 32 {
                break;
            }
            match own.get(&(family, style)) {
                Some(&(look, parent)) => {
                    chain.push(look);
                    current = parent;
                }
                None => {
                    // Based on a style the file does not define.
                    chain.push(Look {
                        other: true,
                        ..Look::default()
                    });
                    current = None;
                }
            }
        }
        // From the base up to the style itself.
        let look = chain
            .into_iter()
            .rev()
            .fold(Look::default(), |base, child| base.then(child));
        looks.insert((family, name), look);
    }
    looks
}

/// What one style says by itself, leaving aside the style it is based on.
fn own_look(style: Node) -> Look {
    let mut look = Look::default();
    for properties in style.children().filter(Node::is_element) {
        // Properties with elements inside (tab stops, drop caps, columns)
        // are never something Retro Writer keeps.
        if properties.has_children() {
            look.other = true;
        }
        let is_text = properties.has_tag_name((STYLE, "text-properties"));
        let is_paragraph = properties.has_tag_name((STYLE, "paragraph-properties"));
        if !is_text && !is_paragraph {
            look.other = true;
            continue;
        }

        for attribute in properties.attributes() {
            let value = attribute.value();
            match (attribute.namespace(), attribute.name()) {
                // LibreOffice's revision numbers.
                (Some(OFFICEOOO), _) => {}
                // "The page number does not restart here": no change.
                (Some(STYLE), "page-number") if is_paragraph && value == "auto" => {}
                // "Start" and "end" are left and right in text written from
                // left to right, the only kind Retro Writer handles.
                (Some(FO), "text-align") if is_paragraph => match value {
                    "start" | "left" => look.alignment = Some(Alignment::Left),
                    "center" => look.alignment = Some(Alignment::Center),
                    "end" | "right" => look.alignment = Some(Alignment::Right),
                    "justify" => look.alignment = Some(Alignment::Justified),
                    _ => look.other = true,
                },
                // The ordinary values of the details of a justified
                // paragraph: its last line is not stretched, and neither is
                // a line with a single word.
                // Whether the paragraph can be cut by the end of a page.
                (Some(FO), "keep-together") if is_paragraph => match value {
                    "always" => look.kept_whole = Some(true),
                    "auto" => look.kept_whole = Some(false),
                    _ => look.other = true,
                },
                (Some(FO), "text-align-last") if is_paragraph && value == "start" => {}
                (Some(STYLE), "justify-single-word") if is_paragraph && value == "false" => {}
                (Some(FO), "font-weight") if is_text => match value {
                    "bold" | "700" => look.bold = Some(true),
                    "normal" | "400" => look.bold = Some(false),
                    // Other weights (light, black...) are kept as the nearer
                    // of the two, and noted as a loss.
                    weight => {
                        look.bold = Some(weight.parse::<u32>().is_ok_and(|number| number >= 600));
                        look.other = true;
                    }
                },
                (Some(FO), "font-style") if is_text => match value {
                    "italic" | "oblique" => look.italic = Some(true),
                    "normal" => look.italic = Some(false),
                    _ => look.other = true,
                },
                (Some(STYLE), "text-underline-style") if is_text => match value {
                    "none" => look.underline = Some(false),
                    "solid" => look.underline = Some(true),
                    // Dotted, dashed, wavy: underlined, but not the same.
                    _ => {
                        look.underline = Some(true);
                        look.other = true;
                    }
                },
                // The ordinary values of the details of an underline.
                (Some(STYLE), "text-underline-width") if is_text && value == "auto" => {}
                (Some(STYLE), "text-underline-color") if is_text && value == "font-color" => {}
                (Some(STYLE), "text-underline-type") if is_text && value == "single" => {}
                (Some(STYLE), "text-underline-mode") if is_text && value == "continuous" => {}
                // The same weight and style again, for East Asian and for
                // right-to-left scripts. They follow the main ones.
                (
                    Some(STYLE),
                    "font-weight-asian"
                    | "font-weight-complex"
                    | "font-style-asian"
                    | "font-style-complex",
                ) if is_text => {}
                _ => look.other = true,
            }
        }
    }
    look
}

/// Whether the file's basic text is set the way Retro Writer sets it:
/// the monospaced font at 12 pt, with lines 12 pt apart.
fn is_typewriter(parts: Parts) -> bool {
    let Some(default) = parts.elements().find(|node| {
        node.has_tag_name((STYLE, "default-style"))
            && node.attribute((STYLE, "family")) == Some("paragraph")
    }) else {
        return false;
    };
    let property = |element: &str, name: (&str, &str)| {
        default
            .children()
            .find(|node| node.has_tag_name((STYLE, element)))
            .and_then(|node| node.attribute(name))
    };
    // LibreOffice rewrites lengths in its own units, so compare the sizes
    // and not the way they are spelled.
    let is_12_pt = |value: Option<&str>| {
        value
            .and_then(parse_length)
            .is_some_and(|inches| (inches * 72.0 - 12.0).abs() < 0.1)
    };

    property("text-properties", (STYLE, "font-name")) == Some(FONT)
        && is_12_pt(property("text-properties", (FO, "font-size")))
        && is_12_pt(property("paragraph-properties", (FO, "line-height")))
}

/// Reads the size of the paper and the margins, and fits them to the grid
/// of cells.
fn page_setup(parts: Parts) -> Option<PageSetup> {
    // The page layout in use is the one the master page named "Standard"
    // points to; a file with only one master page may call it anything.
    let masters: Vec<Node> = parts
        .elements()
        .filter(|node| node.has_tag_name((STYLE, "master-page")))
        .collect();
    let master = masters
        .iter()
        .find(|node| node.attribute((STYLE, "name")) == Some("Standard"))
        .or(masters.first())?;
    let layout_name = master.attribute((STYLE, "page-layout-name"))?;
    let properties = parts
        .elements()
        .find(|node| {
            node.has_tag_name((STYLE, "page-layout"))
                && node.attribute((STYLE, "name")) == Some(layout_name)
        })?
        .children()
        .find(|node| node.has_tag_name((STYLE, "page-layout-properties")))?;

    let length = |name: &str| properties.attribute((FO, name)).and_then(parse_length);
    let width = length("page-width")?;
    let height = length("page-height")?;
    // `fo:margin` sets all four sides at once; each side can also have its own.
    let all = length("margin").unwrap_or(0.0);
    let left = length("margin-left").unwrap_or(all);
    let right = length("margin-right").unwrap_or(all);
    let top = length("margin-top").unwrap_or(all);
    let bottom = length("margin-bottom").unwrap_or(all);

    let is_sensible = |inches: f32| inches.is_finite() && (0.0..=200.0).contains(&inches);
    if width < 1.0
        || height < 1.0
        || ![width, height, left, right, top, bottom]
            .into_iter()
            .all(is_sensible)
    {
        return None;
    }

    // Left and top margins become whole cells. For the text area, what
    // counts is how many characters and lines LibreOffice fits in it; the
    // right and bottom margins are then whatever is left of the paper.
    let left_cells = (left * CPI).round();
    let top_cells = (top * LPI).round();
    let cols = ((width - left - right) * 72.0 / CHAR_WIDTH_PT + 0.001)
        .floor()
        .max(0.0);
    let rows = ((height - top - bottom) * 72.0 / LINE_HEIGHT_PT + 0.001)
        .floor()
        .max(0.0);
    let right_cells = ((width * CPI).floor() - left_cells - cols).max(0.0);
    let bottom_cells = ((height * LPI).floor() - top_cells - rows).max(0.0);

    Some(PageSetup {
        width_in: width,
        height_in: height,
        margins: Margins {
            top: top_cells / LPI,
            bottom: bottom_cells / LPI,
            left: left_cells / CPI,
            right: right_cells / CPI,
        },
    })
}

/// Whether a frame is a text box with nothing in it: no text and nothing
/// else that could be shown.
fn is_empty_box(frame: Node) -> bool {
    let mut parts = frame.children().filter(Node::is_element);
    let Some(text_box) = parts
        .next()
        .filter(|part| part.has_tag_name((DRAW, "text-box")))
    else {
        return false;
    };
    parts.next().is_none()
        && text_box.descendants().skip(1).all(|inside| {
            if inside.is_text() {
                inside.text().unwrap_or_default().trim().is_empty()
            } else {
                inside.has_tag_name((TEXT, "p"))
            }
        })
}

/// The embedded object a frame is there for, if it is: either right in
/// the frame, or, as our own files have a formula, alone in a line that
/// is all a text frame holds (the frame is the room the formula takes).
fn formula_object<'doc, 'input>(frame: Node<'doc, 'input>) -> Option<Node<'doc, 'input>> {
    let object_in = |frame: Node<'doc, 'input>| {
        frame
            .children()
            .find(|child| child.has_tag_name((DRAW, "object")))
    };
    if let Some(object) = object_in(frame) {
        return Some(object);
    }
    let text_box = frame
        .children()
        .find(|child| child.has_tag_name((DRAW, "text-box")))?;
    let mut lines = text_box.children().filter(Node::is_element);
    let line = lines.next().filter(|line| line.has_tag_name((TEXT, "p")))?;
    let has_text = line
        .children()
        .any(|child| child.is_text() && !child.text().unwrap_or_default().trim().is_empty());
    let mut inside = line.children().filter(Node::is_element);
    let only = inside
        .next()
        .filter(|only| only.has_tag_name((DRAW, "frame")))?;
    if has_text || inside.next().is_some() || lines.next().is_some() {
        return None;
    }
    object_in(only)
}

/// Turns a length such as `8.5in`, `21.59cm` or `612pt` into inches.
fn parse_length(text: &str) -> Option<f32> {
    let text = text.trim();
    let units = [
        ("in", 1.0),
        ("cm", 2.54),
        ("mm", 25.4),
        ("pt", 72.0),
        ("pc", 6.0),
        ("px", 96.0),
    ];
    units.into_iter().find_map(|(unit, per_inch)| {
        let number: f32 = text.strip_suffix(unit)?.trim().parse().ok()?;
        Some(number / per_inch)
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::{aligned, listed, marked, png, styled, with_table};
    use super::super::to_fodt;
    use super::*;
    use retro_core::document::{Attribute, TextPosition};

    fn document(text: &str) -> Document {
        Document::from_text(PageSetup::letter(), text)
    }

    /// A `.fodt` shaped like the ones LibreOffice writes, with the given
    /// styles and body, set like a typewriter on US Letter with 1 in margins.
    fn file(automatic_styles: &str, body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="{OFFICE}" xmlns:style="{STYLE}" xmlns:text="{TEXT}" xmlns:fo="{FO}"
    xmlns:table="{TABLE}" xmlns:draw="{DRAW}" xmlns:svg="{SVG}" xmlns:xlink="{XLINK}" xmlns:officeooo="{OFFICEOOO}"
    office:version="1.3" office:mimetype="{MIMETYPE}">
  <office:styles>
    <style:default-style style:family="paragraph">
      <style:paragraph-properties fo:line-height="0.1665in" fo:orphans="0" fo:widows="0"/>
      <style:text-properties style:font-name="Liberation Mono" fo:font-size="12pt"/>
    </style:default-style>
    <style:style style:name="Standard" style:family="paragraph" style:class="text"/>
    <style:style style:name="Heading_20_1" style:family="paragraph" style:parent-style-name="Heading">
      <style:text-properties fo:font-size="18pt" fo:font-weight="bold"/>
    </style:style>
  </office:styles>
  <office:automatic-styles>
    {automatic_styles}
    <style:page-layout style:name="pm1">
      <style:page-layout-properties fo:page-width="21.59cm" fo:page-height="27.94cm" fo:margin-top="2.54cm" fo:margin-bottom="2.515cm" fo:margin-left="2.54cm" fo:margin-right="2.515cm"/>
      <style:header-style/>
      <style:footer-style/>
    </style:page-layout>
  </office:automatic-styles>
  <office:master-styles>
    <style:master-page style:name="Standard" style:page-layout-name="pm1"/>
  </office:master-styles>
  <office:body>
    <office:text>
      <office:forms/>
      <text:sequence-decls><text:sequence-decl text:display-outline-level="0" text:name="Illustration"/></text:sequence-decls>
      {body}
    </office:text>
  </office:body>
</office:document>"#
        )
    }

    fn import(automatic_styles: &str, body: &str) -> Import {
        from_fodt(&file(automatic_styles, body)).expect("the file can be read")
    }

    // ----- Files written by Retro Writer -----

    #[test]
    fn what_retro_writer_writes_it_reads_back_exactly() {
        let texts = [
            "",
            "Hola mundo",
            "Primer párrafo.\n\nTercero, tras uno vacío.\n",
            "  sangría,  dobles  espacios   y final ",
            "R&D <b>no</b> es \"negrita\" & 'cita' > fin",
            "¿Qué pingüino añadió ñu? ¡Éste! — «comillas» “tipográficas” … 1 × 2 ÷ 3 € °",
        ];
        for text in texts {
            let original = document(text);
            let import = from_fodt(&to_fodt(&original)).unwrap();
            assert_eq!(import.document, original, "text {text:?}");
            assert!(
                import.lost.is_empty(),
                "text {text:?} lost {:?}",
                import.lost
            );
        }
    }

    #[test]
    fn the_page_setup_comes_back_the_same() {
        let import = from_fodt(&to_fodt(&document("hola"))).unwrap();
        assert_eq!(import.document.page, PageSetup::letter());
    }

    #[test]
    fn saving_and_opening_again_and_again_does_not_move_the_margins() {
        // An A4 sheet with margins that are not whole cells.
        let mut doc = document("hola");
        doc.page = PageSetup {
            width_in: 8.27,
            height_in: 11.69,
            margins: Margins {
                top: 0.5,
                bottom: 0.7,
                left: 1.5,
                right: 0.75,
            },
        };
        // The first round trip fits the margins to the grid of cells...
        let once = from_fodt(&to_fodt(&doc)).unwrap().document;
        assert_eq!(once.page.text_area(), doc.page.text_area());
        // ...and from then on nothing changes.
        let twice = from_fodt(&to_fodt(&once)).unwrap().document;
        assert_eq!(twice.page, once.page);
        let thrice = from_fodt(&to_fodt(&twice)).unwrap().document;
        assert_eq!(thrice.page, once.page);
    }

    // ----- Files written by LibreOffice -----

    #[test]
    fn a_plain_libreoffice_file_is_read_without_losses() {
        // Styles that only carry revision numbers, and the usual first
        // paragraph style that names its page.
        let styles = r#"
            <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard" style:master-page-name="Standard">
              <style:paragraph-properties style:page-number="auto"/>
              <style:text-properties officeooo:rsid="0012ab" officeooo:paragraph-rsid="0012ab"/>
            </style:style>
            <style:style style:name="T1" style:family="text"><style:text-properties officeooo:rsid="001a2b"/></style:style>"#;
        let body = r#"
            <text:p text:style-name="P1">Hola <text:span text:style-name="T1">mundo</text:span> cruel</text:p>
            <text:p text:style-name="Standard"/>
            <text:p text:style-name="Standard">Dos<text:s/> espacios y<text:s text:c="3"/>cuatro.<text:soft-page-break/></text:p>"#;
        let import = import(styles, body);
        assert_eq!(
            import.document.text(),
            "Hola mundo cruel\n\nDos  espacios y   cuatro."
        );
        assert_eq!(import.lost, Vec::<String>::new());
        assert_eq!(import.document.page, PageSetup::letter());
    }

    #[test]
    fn spaces_follow_the_opendocument_rules() {
        // Each case was checked against what LibreOffice 24.2 reads.
        let body = "<text:p>  uno   dos\n      tres\tcuatro  </text:p>\
                    <text:p><text:s text:c=\"2\"/>cinco <text:span> seis</text:span></text:p>\
                    <text:p><text:s/> x</text:p>\
                    <text:p> <text:s/>y</text:p>\
                    <text:p>q<text:span> </text:span> r</text:p>";
        let import = import("", body);
        // Leading spaces go, runs collapse (even across elements), and line
        // breaks and tabs in the XML are spaces. `text:s` is the only way to
        // keep more than one, and a plain space right after it also stays.
        assert_eq!(
            import.document.text(),
            "uno dos tres cuatro \n  cinco seis\n  x\n y\nq r"
        );
    }

    #[test]
    fn formatting_is_reported_and_the_text_is_kept() {
        let styles = r#"
            <style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard">
              <style:paragraph-properties fo:text-align="center"/>
            </style:style>
            <style:style style:name="T2" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>"#;
        let body = r#"
            <text:h text:style-name="Heading_20_1" text:outline-level="1">Título</text:h>
            <text:p text:style-name="P2">Centrado</text:p>
            <text:p>Con <text:span text:style-name="T2">negrita</text:span>.</text:p>"#;
        let import = import(styles, body);
        // The bold of the heading's style and of the span are kept, and so
        // is the centering of the second paragraph.
        assert_eq!(
            marked(&import.document),
            "{B:Título}|(C)Centrado|Con {B:negrita}."
        );
        assert_eq!(import.lost, ["headings", "paragraph formatting"]);
    }

    // ----- Bold, italic and underline -----

    #[test]
    fn formats_written_by_retro_writer_are_read_back_exactly() {
        let documents = [
            styled(&[("uno ", ""), ("dos", "B"), (" tres ", ""), ("fin", "IU")]),
            // Every combination, side by side.
            styled(&[
                ("a", "B"),
                ("b", "I"),
                ("c", "U"),
                ("d", "BI"),
                ("e", "BU"),
                ("f", "IU"),
                ("g", "BIU"),
                ("h", ""),
            ]),
            // Whole paragraphs, empty paragraphs in between, and formats
            // that run across a paragraph break.
            styled(&[
                ("todo en negrita", "B"),
                ("\n\n", ""),
                ("mitad ", "I"),
                ("y mitad\notra", "U"),
            ]),
            // Spaces at every kind of edge.
            styled(&[
                ("  ", "U"),
                ("a ", "B"),
                (" b", ""),
                ("  ", "I"),
                ("c", ""),
                (" ", "BIU"),
            ]),
            styled(&[("R&D ", "B"), ("<b>", "I"), (" \"x\"", "U")]),
        ];
        for document in documents {
            let import = from_fodt(&to_fodt(&document)).unwrap();
            assert_eq!(import.document, document, "{}", marked(&document));
            assert!(import.lost.is_empty(), "{:?}", import.lost);
        }
    }

    #[test]
    fn a_paragraph_style_can_format_the_whole_paragraph() {
        // What LibreOffice writes when a whole paragraph is bold, and when
        // one word of it is then made plain again.
        let styles = r#"
            <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard">
              <style:text-properties fo:font-weight="bold" officeooo:rsid="0012a4c7" officeooo:paragraph-rsid="0012a4c7" style:font-weight-asian="bold" style:font-weight-complex="bold"/>
            </style:style>
            <style:style style:name="T1" style:family="text">
              <style:text-properties fo:font-weight="normal" style:font-weight-asian="normal" style:font-weight-complex="normal"/>
            </style:style>
            <style:style style:name="T2" style:family="text">
              <style:text-properties fo:font-style="italic" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color"/>
            </style:style>"#;
        let body = r#"
            <text:p text:style-name="P1">Todo <text:span text:style-name="T1">menos</text:span> esto <text:span text:style-name="T2">y más</text:span></text:p>
            <text:p text:style-name="Standard">Normal</text:p>"#;
        let import = import(styles, body);
        assert_eq!(
            marked(&import.document),
            "{B:Todo }menos{B: esto }{BIU:y más}|Normal"
        );
        assert!(import.lost.is_empty(), "{:?}", import.lost);
    }

    #[test]
    fn styles_take_their_looks_from_the_style_they_are_based_on() {
        // pandoc marks bold with a named style; LibreOffice bases its own
        // numbered styles on it.
        let styles = r#"
            <style:style style:name="Strong_20_Emphasis" style:display-name="Strong Emphasis" style:family="text">
              <style:text-properties fo:font-weight="bold"/>
            </style:style>
            <style:style style:name="T7" style:family="text" style:parent-style-name="Strong_20_Emphasis">
              <style:text-properties fo:font-style="italic"/>
            </style:style>
            <style:style style:name="T8" style:family="text" style:parent-style-name="T7">
              <style:text-properties fo:font-weight="normal"/>
            </style:style>
            <style:style style:name="Loop" style:family="text" style:parent-style-name="Loop"/>"#;
        let body = r#"
            <text:p><text:span text:style-name="Strong_20_Emphasis">a</text:span><text:span text:style-name="T7">b</text:span><text:span text:style-name="T8">c</text:span><text:span text:style-name="Loop">d</text:span></text:p>
            <text:p><text:span text:style-name="T7">uno <text:span text:style-name="T8">dos</text:span> tres</text:span></text:p>"#;
        let import = import(styles, body);
        assert_eq!(
            marked(&import.document),
            "{B:a}{BI:b}{I:c}d|{BI:uno }{I:dos}{BI: tres}"
        );
        assert!(import.lost.is_empty(), "{:?}", import.lost);
    }

    #[test]
    fn other_character_formatting_is_reported_and_the_three_formats_are_kept() {
        let styles = r##"
            <style:style style:name="T1" style:family="text">
              <style:text-properties fo:color="#c9211e" fo:font-weight="bold"/>
            </style:style>
            <style:style style:name="T2" style:family="text">
              <style:text-properties style:text-underline-style="wave" style:text-underline-width="auto" style:text-underline-color="font-color"/>
            </style:style>
            <style:style style:name="T3" style:family="text">
              <style:text-properties style:text-underline-style="none" fo:font-style="normal"/>
            </style:style>"##;
        let cases = [
            (
                r#"<text:span text:style-name="T1">rojo</text:span>"#,
                "{B:rojo}",
                true,
            ),
            (
                r#"<text:span text:style-name="T2">onda</text:span>"#,
                "{U:onda}",
                true,
            ),
            (
                r#"<text:span text:style-name="T3">nada</text:span>"#,
                "nada",
                false,
            ),
            // A style the file never defines could be anything.
            (
                r#"<text:span text:style-name="Nope">x</text:span>"#,
                "x",
                true,
            ),
            (r#"<text:span>sin estilo</text:span>"#, "sin estilo", false),
        ];
        for (span, expected, is_lossy) in cases {
            let import = import(styles, &format!("<text:p>{span}</text:p>"));
            assert_eq!(marked(&import.document), expected);
            let lost: &[&str] = if is_lossy {
                &["other character formatting"]
            } else {
                &[]
            };
            assert_eq!(import.lost, lost, "{span}");
        }
    }

    #[test]
    fn lists_and_tables_keep_their_text_in_reading_order() {
        let body = r#"
            <text:list><text:list-item><text:p>uno</text:p></text:list-item>
              <text:list-item><text:p>dos</text:p><text:list><text:list-item><text:p>dos y medio</text:p></text:list-item></text:list></text:list-item></text:list>
            <table:table table:name="T"><table:table-column table:number-columns-repeated="2"/>
              <table:table-header-rows><table:table-row><table:table-cell><text:p>A</text:p></table:table-cell><table:table-cell><text:p>B</text:p></table:table-cell></table:table-row></table:table-header-rows>
              <table:table-row><table:table-cell><text:p>1</text:p></table:table-cell><table:table-cell><text:p>2</text:p></table:table-cell></table:table-row>
            </table:table>
            <text:p>fin</text:p>"#;
        let import = import("", body);
        assert_eq!(
            import.document.text(),
            "uno\ndos\ndos y medio\nA\nB\n1\n2\nfin"
        );
        // The list has no style and has a second level: it is read as
        // bullets, and noted. The table is a plain grid and stays a table;
        // its columns say no width, so they share the page, and its
        // first row was one to repeat on every page.
        assert_eq!(
            marked(&import.document),
            "* uno|* dos|* dos y medio|<1/2 29>A|<2/2 29>B|<1/2 29>1|<2/2 29>2|fin"
        );
        assert!(import.document.is_well_formed());
        assert_eq!(
            import.lost,
            ["list details", "repeated table headings", "table measures"]
        );
    }

    // ----- Tables -----

    #[test]
    fn tables_written_by_retro_writer_are_read_back_exactly() {
        let mut document = with_table(
            "antes",
            &[19, 18, 18],
            &["a", "", "c c", "d", "e", ""],
            "fin",
        );
        // Formats and alignment inside cells, a list before, and a second
        // table of another shape right after the first.
        let changes = [
            document.formatting(
                TextPosition::new(3, 0),
                TextPosition::new(3, 1),
                Attribute::Bold,
                true,
            ),
            document.aligning(4, 5, Alignment::Right),
            document.aligning(6, 6, Alignment::Center),
            document.listing(0, 0, Some(List::Bullets)),
            document
                .table_insertion(TextPosition::new(7, 0), &[61], 1)
                .changes,
        ]
        .concat();
        for change in changes {
            document.apply(change);
        }
        assert_eq!(
            marked(&document),
            "* antes|<1/3 19>a|<2/3 18>|<3/3 18>{B:c} c|<1/3 19>(R)d|<2/3 18>(R)e|<3/3 18>(C)|<1/1 61>|fin"
        );
        let import = from_fodt(&to_fodt(&document)).unwrap();
        assert_eq!(import.document, document);
        assert_eq!(import.lost, Vec::<String>::new());

        // A table at the very start and at the very end of a document.
        let rows = with_table("", &[29, 29], &["a", "b"], "");
        let cells = rows.paragraphs()[1..3].to_vec();
        let only = Document::from_paragraphs(PageSetup::letter(), cells);
        let import = from_fodt(&to_fodt(&only)).unwrap();
        assert_eq!(import.document, only);
        assert_eq!(import.lost, Vec::<String>::new());
    }

    /// Cells as LibreOffice writes them: in a style of their own.
    fn cells(texts: &[&str]) -> String {
        texts
            .iter()
            .map(|text| {
                format!(
                    r#"<table:table-cell table:style-name="Table1.A1" office:value-type="string"><text:p text:style-name="Table_20_Contents">{text}</text:p></table:table-cell>"#
                )
            })
            .collect()
    }

    #[test]
    fn a_plain_table_from_libreoffice_is_a_table_whose_columns_share_the_page() {
        // What Table > Insert Table makes: two columns of 8.5 cm, each
        // cell in a style with rules and some padding.
        let styles = r#"
            <style:style style:name="Table_20_Contents" style:family="paragraph" style:parent-style-name="Standard"/>
            <style:style style:name="Table1" style:family="table"><style:table-properties style:width="17cm" table:align="margins"/></style:style>
            <style:style style:name="Table1.A" style:family="table-column"><style:table-column-properties style:column-width="8.5cm" style:rel-column-width="32767*"/></style:style>
            <style:style style:name="Table1.A1" style:family="table-cell"><style:table-cell-properties fo:padding="0.097cm" fo:border-left="0.5pt solid #000000" fo:border-right="none" fo:border-top="0.5pt solid #000000" fo:border-bottom="0.5pt solid #000000"/></style:style>"#;
        let body = format!(
            r#"<text:p>antes</text:p>
            <table:table table:name="Table1" table:style-name="Table1">
              <table:table-column table:style-name="Table1.A" table:number-columns-repeated="2"/>
              <table:table-row>{}</table:table-row>
              <text:soft-page-break/>
              <table:table-row>{}</table:table-row>
            </table:table>
            <text:p>fin</text:p>"#,
            cells(&["a", "b"]),
            cells(&["c", ""])
        );
        let import = import(styles, &body);
        assert_eq!(
            marked(&import.document),
            "antes|<1/2 29>a|<2/2 29>b|<1/2 29>c|<2/2 29>|fin"
        );
        // 8.5 cm is not a whole number of cells: the widths are ours.
        assert_eq!(import.lost, ["table measures"]);

        // Widths that are whole cells are kept as they are, in any unit.
        let exact = styles.replace("8.5cm", "5.588cm");
        let import = self::import(&exact, &body);
        assert_eq!(
            marked(&import.document),
            "antes|<1/2 19>a|<2/2 19>b|<1/2 19>c|<2/2 19>|fin"
        );
        assert_eq!(import.lost, Vec::<String>::new());
        // Unless the table is then wider than the page.
        let wide = styles.replace("8.5cm", "4in");
        let import = self::import(&wide, &body);
        assert_eq!(
            marked(&import.document),
            "antes|<1/2 29>a|<2/2 29>b|<1/2 29>c|<2/2 29>|fin"
        );
        assert_eq!(import.lost, ["table measures"]);
    }

    #[test]
    fn what_a_table_has_beyond_a_plain_grid_is_reported() {
        let column = r#"<style:style style:name="T.A" style:family="table-column"><style:table-column-properties style:column-width="3.2in"/></style:style>"#;
        let table = |rows: &str| {
            format!(
                r#"<table:table table:name="T"><table:table-column table:style-name="T.A" table:number-columns-repeated="2"/>{rows}</table:table>"#
            )
        };
        let plain = |texts: [&str; 2]| {
            format!(
                "<table:table-row><table:table-cell><text:p>{}</text:p></table:table-cell><table:table-cell><text:p>{}</text:p></table:table-cell></table:table-row>",
                texts[0], texts[1]
            )
        };

        // Several paragraphs or a list in a cell: one paragraph, noted.
        let rows = r#"<table:table-row><table:table-cell><text:p>uno</text:p><text:p>dos</text:p></table:table-cell><table:table-cell><text:list><text:list-item><text:p>tres</text:p></text:list-item></text:list></table:table-cell></table:table-row>"#;
        let import = self::import(column, &table(rows));
        assert_eq!(marked(&import.document), "<1/2 29>uno dos|<2/2 29>tres");
        assert_eq!(import.lost, ["list details", "table cell contents"]);

        // A background color, or cells with no rules.
        for properties in [r##"fo:background-color="#ffff00""##, r#"fo:border="none""#] {
            let styles = format!(
                r#"{column}<style:style style:name="T.A1" style:family="table-cell"><style:table-cell-properties {properties}/></style:style>"#
            );
            let rows = plain(["a", "b"]).replace(
                "<table:table-cell>",
                r#"<table:table-cell table:style-name="T.A1">"#,
            );
            let import = self::import(&styles, &table(&rows));
            assert_eq!(marked(&import.document), "<1/2 29>a|<2/2 29>b");
            assert_eq!(import.lost, ["table formatting"], "{properties}");
        }

        // Cells merged, rows of different lengths, a table in a cell: the
        // text is kept as paragraphs, in reading order.
        let merged = r#"<table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>a</text:p></table:table-cell><table:covered-table-cell/></table:table-row>"#;
        let uneven = "<table:table-row><table:table-cell><text:p>c</text:p></table:table-cell></table:table-row>";
        let nested = format!(
            "<table:table-row><table:table-cell><text:p>x</text:p>{}</table:table-cell><table:table-cell><text:p>z</text:p></table:table-cell></table:table-row>",
            table(&plain(["m", "n"]))
        );
        for (rows, text) in [
            (format!("{merged}{}", plain(["c", "d"])), "a|c|d"),
            (format!("{}{uneven}", plain(["a", "b"])), "a|b|c"),
        ] {
            let import = self::import(column, &table(&rows));
            assert_eq!(marked(&import.document), text);
            assert_eq!(import.lost, ["tables"]);
        }
        // The table inside is itself a plain grid, and stays one.
        let import = self::import(column, &table(&nested));
        assert_eq!(marked(&import.document), "x|<1/2 29>m|<2/2 29>n|z");
        assert_eq!(import.lost, ["tables"]);
        assert!(import.document.is_well_formed());

        // More columns than the page has room for.
        let many = format!(
            r#"<table:table table:name="T"><table:table-column table:number-columns-repeated="17"/><table:table-row>{}</table:table-row></table:table>"#,
            "<table:table-cell><text:p>x</text:p></table:table-cell>".repeat(17)
        );
        let import = self::import("", &many);
        assert_eq!(import.document.paragraphs().len(), 17);
        assert_eq!(import.lost, ["tables"]);
        assert!(import.document.is_well_formed());
    }

    #[test]
    fn things_inside_a_paragraph_are_reported() {
        let body = r##"
            <text:p>a<text:tab/>b<text:line-break/>c <text:a href="#">enlace</text:a><text:note><text:note-body><text:p>al pie</text:p></text:note-body></text:note>
              <draw:frame><draw:image/></draw:frame> pág. <text:page-number>7</text:page-number><text:bookmark text:name="x"/><office:annotation><text:p>comentario</text:p></office:annotation></text:p>"##;
        let import = import("", body);
        // The note, the image and the comment are left out; the field keeps
        // the text it was showing.
        assert_eq!(import.document.text(), "a b\nc enlace pág. 7");
        assert_eq!(
            import.lost,
            [
                "bookmarks",
                "comments",
                "fields",
                "footnotes",
                "images and drawings",
                "line breaks",
                "links",
                "tabs"
            ]
        );
    }

    #[test]
    fn unknown_blocks_and_wide_characters_are_reported() {
        let body = r#"<text:p>漢字 y 🙂 no caben</text:p><draw:frame/><text:alien>¿?</text:alien>
            <text:section text:name="S"><text:p>dentro</text:p></text:section>"#;
        let import = import("", body);
        assert_eq!(import.document.text(), " y  no caben\ndentro");
        assert_eq!(
            import.lost,
            [
                "characters that are not one cell wide",
                "images and drawings",
                "other content",
                "sections"
            ]
        );
    }

    #[test]
    fn a_document_that_is_not_set_like_a_typewriter_is_reported() {
        let xml = file("", "<text:p>hola</text:p>").replace("Liberation Mono", "Liberation Serif");
        assert_eq!(from_fodt(&xml).unwrap().lost, ["fonts and line spacing"]);

        let xml = file("", "<text:p>hola</text:p>").replace(" fo:line-height=\"0.1665in\"", "");
        assert_eq!(from_fodt(&xml).unwrap().lost, ["fonts and line spacing"]);
    }

    #[test]
    fn headers_and_footers_are_reported() {
        let xml = file("", "<text:p>hola</text:p>").replace(
            "<style:master-page style:name=\"Standard\" style:page-layout-name=\"pm1\"/>",
            "<style:master-page style:name=\"Standard\" style:page-layout-name=\"pm1\"><style:header><text:p>encabezado</text:p></style:header></style:master-page>",
        );
        let import = from_fodt(&xml).unwrap();
        assert_eq!(import.lost, ["headers and footers"]);
        // The header's own paragraph is not part of the text.
        assert_eq!(import.document.text(), "hola");
    }

    #[test]
    fn libreoffice_margins_are_read_as_what_fits() {
        // Exactly 1 in on every side: LibreOffice fits 64 characters, not 65,
        // so the right margin is one cell wider than the left.
        let xml = file("", "<text:p>hola</text:p>")
            .replace("fo:margin-right=\"2.515cm\"", "fo:margin-right=\"1in\"")
            .replace("fo:margin-bottom=\"2.515cm\"", "fo:margin-bottom=\"1in\"");
        let area = from_fodt(&xml).unwrap().document.page.text_area();
        assert_eq!((area.col, area.cols), (10, 64));
        assert_eq!((area.row, area.rows), (6, 54));
    }

    #[test]
    fn a_missing_page_layout_falls_back_to_letter() {
        let xml = file("", "<text:p>hola</text:p>").replace("style:page-layout-name=\"pm1\"", "");
        let import = from_fodt(&xml).unwrap();
        assert_eq!(import.document.page, PageSetup::letter());
        assert_eq!(import.lost, ["page size"]);
    }

    #[test]
    fn lengths_are_read_in_any_unit() {
        let close = |text: &str, inches: f32| (parse_length(text).unwrap() - inches).abs() < 0.0001;
        assert!(close("8.5in", 8.5));
        assert!(close("21.59cm", 8.5));
        assert!(close("215.9mm", 8.5));
        assert!(close("612pt", 8.5));
        assert!(close(" 51pc ", 8.5));
        assert_eq!(parse_length("ancho"), None);
        assert_eq!(parse_length("12"), None);
    }

    #[test]
    fn files_that_are_not_documents_are_refused() {
        assert_eq!(
            from_fodt("hola").unwrap_err().split(" (").next(),
            Some("it is not valid XML")
        );
        let spreadsheet = file("", "").replace("opendocument.text", "opendocument.spreadsheet");
        assert_eq!(
            from_fodt(&spreadsheet).unwrap_err(),
            "it is not an OpenDocument text file"
        );
        assert_eq!(
            from_fodt("<html/>").unwrap_err(),
            "it is not an OpenDocument text file"
        );
    }

    #[test]
    fn opening_reads_from_disk() {
        let path = std::env::temp_dir().join(format!("retro-odf-read-{}.fodt", std::process::id()));
        super::super::save_fodt(&document("uno\ndos"), &path).unwrap();
        let import = open_fodt(&path).unwrap();
        assert_eq!(import.document.text(), "uno\ndos");
        fs::remove_file(&path).unwrap();
        assert!(open_fodt(&path).is_err());
    }

    // ----- Alignment -----

    #[test]
    fn alignments_written_by_retro_writer_are_read_back_exactly() {
        let documents = [
            aligned(styled(&[("uno\ndos\ntres\ncuatro", "")]), "LCRJ"),
            // Empty paragraphs, and formats together with alignment.
            aligned(
                styled(&[
                    ("Título", "BU"),
                    ("\n\n", ""),
                    ("cuerpo ", ""),
                    ("justificado", "I"),
                ]),
                "CRJ",
            ),
            aligned(styled(&[("  espacios  ", "")]), "R"),
        ];
        for document in documents {
            let import = from_fodt(&to_fodt(&document)).unwrap();
            assert_eq!(import.document, document, "{}", marked(&document));
            assert!(import.lost.is_empty(), "{:?}", import.lost);
        }
    }

    #[test]
    fn alignment_is_read_the_way_libreoffice_writes_it() {
        // LibreOffice 24.2: `end` for right, and a detail of justification
        // spelled out. P4 is based on P1 and only adds bold.
        let styles = r#"
            <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard">
              <style:paragraph-properties fo:text-align="center" style:justify-single-word="false"/>
              <style:text-properties officeooo:rsid="0012a4c7" officeooo:paragraph-rsid="0012a4c7"/>
            </style:style>
            <style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard">
              <style:paragraph-properties fo:text-align="end" style:justify-single-word="false"/>
            </style:style>
            <style:style style:name="P3" style:family="paragraph" style:parent-style-name="Standard">
              <style:paragraph-properties fo:text-align="justify" style:justify-single-word="false"/>
            </style:style>
            <style:style style:name="P4" style:family="paragraph" style:parent-style-name="P1">
              <style:text-properties fo:font-weight="bold"/>
            </style:style>
            <style:style style:name="P5" style:family="paragraph" style:parent-style-name="P2">
              <style:paragraph-properties fo:text-align="start"/>
            </style:style>"#;
        let body = r#"
            <text:p text:style-name="P1">centro</text:p>
            <text:p text:style-name="P2">derecha</text:p>
            <text:p text:style-name="P3">justificado</text:p>
            <text:p text:style-name="P4">centro y negrita</text:p>
            <text:p text:style-name="P5">izquierda otra vez</text:p>
            <text:p text:style-name="P2"/>
            <text:p text:style-name="Standard">normal</text:p>"#;
        let import = import(styles, body);
        assert_eq!(
            marked(&import.document),
            "(C)centro|(R)derecha|(J)justificado|(C){B:centro y negrita}|izquierda otra vez|(R)|normal"
        );
        assert!(import.lost.is_empty(), "{:?}", import.lost);
    }

    #[test]
    fn the_other_spellings_of_alignment_are_understood() {
        for (value, expected) in [
            ("left", "x"),
            ("right", "(R)x"),
            ("start", "x"),
            ("end", "(R)x"),
        ] {
            let styles = format!(
                r#"<style:style style:name="P1" style:family="paragraph"><style:paragraph-properties fo:text-align="{value}"/></style:style>"#
            );
            let import = import(&styles, r#"<text:p text:style-name="P1">x</text:p>"#);
            assert_eq!(marked(&import.document), expected, "{value}");
            assert!(import.lost.is_empty());
        }
    }

    #[test]
    fn paragraph_formatting_beyond_alignment_is_still_reported() {
        // Centered, and also indented: the alignment is kept, the indent is
        // noted as lost. So is a kind of alignment Retro Writer does not have.
        let styles = r#"
            <style:style style:name="P1" style:family="paragraph">
              <style:paragraph-properties fo:text-align="center" fo:margin-left="0.5in"/>
            </style:style>
            <style:style style:name="P2" style:family="paragraph">
              <style:paragraph-properties fo:text-align="justify" fo:text-align-last="center"/>
            </style:style>"#;
        let import = import(
            styles,
            r#"<text:p text:style-name="P1">uno</text:p><text:p text:style-name="P2">dos</text:p>"#,
        );
        assert_eq!(marked(&import.document), "(C)uno|(J)dos");
        assert_eq!(import.lost, ["paragraph formatting"]);
    }

    #[test]
    fn the_paragraphs_made_from_a_line_break_keep_the_alignment() {
        let styles = r#"
            <style:style style:name="P1" style:family="paragraph">
              <style:paragraph-properties fo:text-align="end"/>
            </style:style>"#;
        let import = import(
            styles,
            r#"<text:p text:style-name="P1">uno<text:line-break/>dos</text:p>"#,
        );
        assert_eq!(marked(&import.document), "(R)uno|(R)dos");
        assert_eq!(import.lost, ["line breaks"]);
    }

    // ----- Lists -----

    #[test]
    fn lists_written_by_retro_writer_are_read_back_exactly() {
        let documents = [
            listed(styled(&[("antes\nuno\ndos\n\nfin", "")]), "-bbb-"),
            listed(styled(&[("a\nb\nc\nd\ne", "")]), "nnb-n"),
            // Items with formats and alignment, and a list at each end.
            listed(
                aligned(
                    styled(&[
                        ("uno ", ""),
                        ("dos", "BU"),
                        ("\ntres\n", ""),
                        ("cuatro", "I"),
                    ]),
                    "CLJ",
                ),
                "nbn",
            ),
            listed(styled(&[("  espacios  ", "")]), "b"),
        ];
        for document in documents {
            let import = from_fodt(&to_fodt(&document)).unwrap();
            assert_eq!(import.document, document, "{}", marked(&document));
            assert!(import.lost.is_empty(), "{:?}", import.lost);
        }
    }

    /// List styles the way LibreOffice 24.2 writes them, cut down to what
    /// matters here: `L1` bullets, `L2` numbers, `L3` letters, `L4` numbers
    /// from 5.
    const LIST_STYLES: &str = r#"
        <text:list-style style:name="L1">
          <text:list-level-style-bullet text:level="1" text:style-name="Bullet_20_Symbols" text:bullet-char="•">
            <style:list-level-properties text:list-level-position-and-space-mode="label-alignment">
              <style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="0.5in" fo:text-indent="-0.25in" fo:margin-left="0.5in"/>
            </style:list-level-properties>
          </text:list-level-style-bullet>
          <text:list-level-style-bullet text:level="2" text:bullet-char="◦"/>
        </text:list-style>
        <text:list-style style:name="L2">
          <text:list-level-style-number text:level="1" text:style-name="Numbering_20_Symbols" style:num-suffix="." style:num-format="1"/>
        </text:list-style>
        <text:list-style style:name="L3">
          <text:list-level-style-number text:level="1" style:num-suffix=")" style:num-format="a"/>
        </text:list-style>
        <text:list-style style:name="L4">
          <text:list-level-style-number text:level="1" style:num-suffix="." style:num-format="1" text:start-value="5"/>
        </text:list-style>"#;

    #[test]
    fn plain_lists_from_libreoffice_are_read_without_loss() {
        let body = r#"
            <text:p>antes</text:p>
            <text:list xml:id="list1" text:style-name="L1">
              <text:list-item><text:p text:style-name="P1">uno</text:p></text:list-item>
              <text:list-item><text:p text:style-name="P1">dos</text:p></text:list-item>
            </text:list>
            <text:p>medio</text:p>
            <text:list xml:id="list2" text:style-name="L2">
              <text:list-item><text:p>primero</text:p></text:list-item>
              <text:list-item><text:p/></text:list-item>
            </text:list>"#;
        let styles = format!(
            r#"{LIST_STYLES}<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard" style:list-style-name="L1"/>"#
        );
        let import = import(&styles, body);
        assert_eq!(
            marked(&import.document),
            "antes|* uno|* dos|medio|# primero|# "
        );
        assert!(import.lost.is_empty(), "{:?}", import.lost);
    }

    #[test]
    fn what_a_list_has_beyond_bullets_and_plain_numbers_is_reported() {
        let cases = [
            // A second level: its items are kept as items of the first.
            (
                r#"<text:list text:style-name="L1"><text:list-item><text:p>a</text:p>
                   <text:list><text:list-item><text:p>b</text:p></text:list-item></text:list></text:list-item></text:list>"#,
                "* a|* b",
            ),
            // Letters instead of numbers; numbers that start at 5.
            (
                r#"<text:list text:style-name="L3"><text:list-item><text:p>a</text:p></text:list-item></text:list>"#,
                "# a",
            ),
            (
                r#"<text:list text:style-name="L4"><text:list-item><text:p>a</text:p></text:list-item></text:list>"#,
                "# a",
            ),
            (
                r#"<text:list text:style-name="L2"><text:list-item text:start-value="3"><text:p>a</text:p></text:list-item></text:list>"#,
                "# a",
            ),
            // A list that goes on counting from an earlier one.
            (
                r#"<text:list text:style-name="L2" text:continue-numbering="true"><text:list-item><text:p>a</text:p></text:list-item></text:list>"#,
                "# a",
            ),
            // Two paragraphs in one item, and a line with no number.
            (
                r#"<text:list text:style-name="L2"><text:list-item><text:p>a</text:p><text:p>b</text:p></text:list-item></text:list>"#,
                "# a|b",
            ),
            (
                r#"<text:list text:style-name="L2"><text:list-header><text:p>a</text:p></text:list-header><text:list-item><text:p>b</text:p></text:list-item></text:list>"#,
                "a|# b",
            ),
            // A style the file does not define.
            (
                r#"<text:list text:style-name="Nope"><text:list-item><text:p>a</text:p></text:list-item></text:list>"#,
                "* a",
            ),
        ];
        for (body, expected) in cases {
            let import = import(LIST_STYLES, body);
            assert_eq!(marked(&import.document), expected, "{body}");
            assert_eq!(import.lost, ["list details"], "{body}");
        }
    }

    #[test]
    fn two_numbered_lists_in_a_row_are_reported_because_they_would_become_one() {
        let list = r#"<text:list text:style-name="L2"><text:list-item><text:p>a</text:p></text:list-item></text:list>"#;
        let both = import(LIST_STYLES, &format!("{list}{list}"));
        assert_eq!(marked(&both.document), "# a|# a");
        assert_eq!(both.lost, ["list details"]);
        // With a paragraph in between, each counts from 1 here as well.
        let apart = import(LIST_STYLES, &format!("{list}<text:p>x</text:p>{list}"));
        assert!(apart.lost.is_empty());
        // Bullets do not count, so two lists of them in a row lose nothing.
        let bullets = list.replace("L2", "L1");
        assert!(
            import(LIST_STYLES, &format!("{bullets}{bullets}"))
                .lost
                .is_empty()
        );
    }

    // ----- Pictures in files from other programs -----

    /// A `<draw:frame>` with a picture of 96 by 96 pixels inside, anchored
    /// and sized as the attributes say.
    fn frame(attributes: &str) -> String {
        let data = base64::encode(&png(96, 96));
        format!(
            "<draw:frame {attributes}><draw:image><office:binary-data>{data}</office:binary-data></draw:image></draw:frame>"
        )
    }

    /// A frame the way Retro Writer writes it: 10 cells by 6 rows.
    const OURS: &str =
        r#"text:anchor-type="paragraph" svg:x="0in" svg:y="0in" svg:width="1in" svg:height="72pt""#;

    #[test]
    fn a_picture_at_the_start_of_a_paragraph_is_read_with_nothing_lost() {
        let kept = r#"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:text-align="center" fo:keep-together="always"/></style:style>"#;
        let body = format!(
            "<text:p text:style-name=\"P1\">{}El pie</text:p><text:p>fin</text:p>",
            frame(OURS)
        );
        let read = import(kept, &body);
        assert_eq!(marked(&read.document), "[10x6](C)El pie|fin");
        assert_eq!(read.lost, Vec::<String>::new());
        let [id] = read.document.pictures_in_use()[..] else {
            panic!("one picture expected");
        };
        assert_eq!(read.document.picture_data(id).unwrap().bytes(), png(96, 96));
        // LibreOffice writes the same frame with its own numbers: a
        // height in inches rounded to four places, anchored to a
        // character. It is the same picture in the same place.
        let theirs = r#"draw:style-name="fr1" draw:name="Image1" text:anchor-type="char" svg:x="0in" svg:width="1in" svg:height="1.0001in" draw:z-index="0""#;
        let read = import("", &format!("<text:p>{}El pie</text:p>", frame(theirs)));
        assert_eq!(marked(&read.document), "[10x6]El pie");
        assert_eq!(read.lost, Vec::<String>::new());

        // A paragraph kept whole on a page with no picture in it is
        // something else, and not kept.
        let read = import(kept, "<text:p text:style-name=\"P1\">solo texto</text:p>");
        assert_eq!(marked(&read.document), "(C)solo texto");
        assert_eq!(read.lost, ["paragraph formatting"]);
    }

    #[test]
    fn a_picture_in_the_middle_of_a_line_starts_a_paragraph_of_its_own() {
        let inline = r#"text:anchor-type="as-char" svg:width="1in" svg:height="1in""#;
        let body = format!("<text:p>antes {} después</text:p>", frame(inline));
        let read = import("", &body);
        assert_eq!(marked(&read.document), "antes |[10x6]después");
        assert_eq!(read.lost, ["image placement"]);
        // The same at the start of the line: it was part of the line
        // there, and here it goes above it.
        let read = import("", &format!("<text:p>{}pie</text:p>", frame(inline)));
        assert_eq!(marked(&read.document), "[10x6]pie");
        assert_eq!(read.lost, ["image placement"]);
        // Two pictures in a paragraph are two paragraphs.
        let body = format!("<text:p>{}{}pie</text:p>", frame(OURS), frame(OURS));
        let read = import("", &body);
        assert_eq!(marked(&read.document), "[10x6]|[10x6]pie");
        assert_eq!(read.lost, ["image placement"]);
        assert_eq!(read.document.pictures_in_use().len(), 1);
        // A frame between paragraphs is fixed to the page.
        let page = r#"text:anchor-type="page" text:anchor-page-number="1" svg:x="1in" svg:y="1in" svg:width="1in" svg:height="1in""#;
        let read = import(
            "",
            &format!("<text:p>uno</text:p>{}<text:p>dos</text:p>", frame(page)),
        );
        assert_eq!(marked(&read.document), "uno|[10x6]|dos");
        assert_eq!(read.lost, ["image placement"]);
    }

    #[test]
    fn a_picture_of_another_size_is_made_of_whole_cells() {
        // 5 cm by 3 cm: 19.7 cells across.
        let metric = r#"text:anchor-type="paragraph" svg:width="5cm" svg:height="3cm""#;
        let read = import("", &format!("<text:p>{}pie</text:p>", frame(metric)));
        // Twenty cells, and the rows of a square picture that wide.
        assert_eq!(marked(&read.document), "[20x12]pie");
        assert_eq!(read.lost, ["image sizes"]);
        // With no size, the natural one.
        let bare = r#"text:anchor-type="paragraph""#;
        let read = import("", &format!("<text:p>{}pie</text:p>", frame(bare)));
        assert_eq!(marked(&read.document), "[10x6]pie");
        assert_eq!(read.lost, ["image sizes"]);
        // Wider than the page, or taller: as much as a page holds.
        let huge = r#"text:anchor-type="paragraph" svg:width="20in" svg:height="20in""#;
        let read = import("", &format!("<text:p>{}pie</text:p>", frame(huge)));
        assert_eq!(marked(&read.document), "[65x39]pie");
        assert_eq!(read.lost, ["image sizes"]);
    }

    #[test]
    fn what_is_not_a_picture_a_document_takes_is_reported() {
        let lost = |body: &str| import("", body).lost;
        let gif = base64::encode(b"GIF89a and so on");
        let drawing = format!(
            "<text:p><draw:frame {OURS}><draw:image><office:binary-data>{gif}</office:binary-data></draw:image></draw:frame>pie</text:p>"
        );
        assert_eq!(lost(&drawing), ["images and drawings"]);
        // Named, but not in the file.
        let named = format!(
            "<text:p><draw:frame {OURS}><draw:image xlink:href=\"Pictures/nada.png\"/></draw:frame>pie</text:p>"
        );
        assert_eq!(lost(&named), ["images and drawings"]);
        // Not base64 at all.
        let broken = format!(
            "<text:p><draw:frame {OURS}><draw:image><office:binary-data>¡no!</office:binary-data></draw:image></draw:frame>pie</text:p>"
        );
        assert_eq!(lost(&broken), ["images and drawings"]);
        // A drawing with the same picture as a PNG beside it, as
        // LibreOffice writes them: the PNG is taken.
        let png = base64::encode(&png(96, 96));
        let both = format!(
            "<text:p><draw:frame {OURS}><draw:image><office:binary-data>{gif}</office:binary-data></draw:image><draw:image><office:binary-data>{png}</office:binary-data></draw:image></draw:frame>pie</text:p>"
        );
        let read = import("", &both);
        assert_eq!(marked(&read.document), "[10x6]pie");
        assert_eq!(read.lost, Vec::<String>::new());
    }

    #[test]
    fn a_formula_from_another_program_is_reported_and_its_text_is_kept() {
        const MATH: &str = "http://www.w3.org/1998/Math/MathML";
        let lost = |body: &str| import("", body).lost;
        // As LibreOffice writes one in the middle of a sentence: the
        // formula, and beside it the way LibreOffice itself types it.
        let theirs = format!(
            "<text:p>antes <draw:frame text:anchor-type=\"as-char\" svg:width=\"1in\" svg:height=\"0.3in\"><draw:object><math xmlns=\"{MATH}\"><semantics><mrow><mi>x</mi></mrow><annotation encoding=\"StarMath 5.0\">x</annotation></semantics></math></draw:object></draw:frame> después</text:p>"
        );
        let read = import("", &theirs);
        assert_eq!(read.lost, ["formulas written in other programs"]);
        assert_eq!(marked(&read.document), "antes después");

        // Ours, after LibreOffice saved it again: the room is there, but
        // the LaTeX is gone.
        let resaved = format!(
            "<text:p><draw:frame {OURS}><draw:text-box><text:p><draw:frame text:anchor-type=\"as-char\"><draw:object><math xmlns=\"{MATH}\"><semantics><mi>x</mi><annotation encoding=\"StarMath 5.0\">x</annotation></semantics></math></draw:object><draw:image/></draw:frame></text:p></draw:text-box></draw:frame>(1)</text:p>"
        );
        let read = import("", &resaved);
        assert_eq!(read.lost, ["formulas written in other programs"]);
        assert_eq!(marked(&read.document), "(1)");

        // Ours as it is written now keeps a note of the LaTeX at the end of
        // what LibreOffice saves again to the letter: it comes back.
        let noted = resaved.replace(">x</annotation>", ">x^{2} %%tex: x^2</annotation>");
        let read = import("", &noted);
        assert_eq!(read.lost, Vec::<String>::new());
        assert_eq!(marked(&read.document), "[2x1](1)");
        let [id] = read.document.pictures_in_use()[..] else {
            panic!("one formula expected");
        };
        assert_eq!(
            read.document.picture_data(id).unwrap().formula(),
            Some("x^2")
        );
        // One that was changed in LibreOffice has the note of what it was
        // before: it is not believed.
        let changed = noted.replace(">x^{2} %%tex", ">y^{2} %%tex");
        assert_eq!(lost(&changed), ["formulas written in other programs"]);

        // With the LaTeX, it is read whatever the frames say of sizes.
        let ours = resaved.replace("StarMath 5.0", "application/x-tex");
        let read = import("", &ours);
        assert_eq!(read.lost, Vec::<String>::new());
        assert_eq!(marked(&read.document), "[1x1](1)");
        // LaTeX that this program cannot draw is as good as none.
        let unknown = ours.replace(">x</annotation>", ">\\unknown</annotation>");
        assert_eq!(lost(&unknown), ["formulas written in other programs"]);

        // An empty text box, as the one that keeps the room of a formula
        // of ours, says nothing and loses nothing.
        let empty = format!(
            "<text:p><draw:frame {OURS}><draw:text-box><text:p/></draw:text-box></draw:frame>pie</text:p>"
        );
        let read = import("", &empty);
        assert_eq!(read.lost, Vec::<String>::new());
        assert_eq!(marked(&read.document), "pie");

        // An object that is not a formula (a chart, a spreadsheet) is one
        // more thing a frame can hold.
        let chart = format!(
            "<text:p><draw:frame {OURS}><draw:object xlink:href=\"./Object 1\"/></draw:frame>pie</text:p>"
        );
        assert_eq!(lost(&chart), ["images and drawings"]);
        // A text box with words and a formula is a text box: the words
        // are kept.
        let mixed = format!(
            "<text:p><draw:frame {OURS}><draw:text-box><text:p>caja <draw:frame text:anchor-type=\"as-char\"><draw:object><math xmlns=\"{MATH}\"/></draw:object></draw:frame></text:p></draw:text-box></draw:frame>pie</text:p>"
        );
        let read = import("", &mixed);
        assert_eq!(marked(&read.document), "caja |pie");
        assert_eq!(
            read.lost,
            ["formulas written in other programs", "text boxes"]
        );
    }

    #[test]
    fn pictures_where_this_program_has_none_are_reported() {
        // In a text box, with its caption: the paragraphs are kept.
        let boxed = format!(
            "<text:p><draw:frame text:anchor-type=\"paragraph\" svg:width=\"2in\"><draw:text-box><text:p>{}Figura 1</text:p></draw:text-box></draw:frame>texto</text:p>",
            frame(OURS)
        );
        let read = import("", &boxed);
        assert_eq!(marked(&read.document), "[10x6]Figura 1|texto");
        assert_eq!(read.lost, ["text boxes"]);
        // In an item of a list: the picture is kept, the item is not.
        let item = format!(
            "<text:list><text:list-item><text:p>{}pie</text:p></text:list-item></text:list>",
            frame(OURS)
        );
        let read = import("", &item);
        assert_eq!(marked(&read.document), "[10x6]pie");
        assert!(
            read.lost.contains(&"list details".to_string()),
            "{:?}",
            read.lost
        );
        assert!(read.document.is_well_formed());
        // In a cell of a table: only its text.
        let cell = format!(
            "<table:table><table:table-row><table:table-cell><text:p>{}a</text:p></table:table-cell><table:table-cell><text:p>b</text:p></table:table-cell></table:table-row></table:table>",
            frame(OURS)
        );
        let read = import("", &cell);
        assert_eq!(read.document.text(), "a\nb");
        assert!(
            read.lost.contains(&"images and drawings".to_string()),
            "{:?}",
            read.lost
        );
        assert!(read.document.pictures_in_use().is_empty());
        assert!(read.document.is_well_formed());
    }
}
