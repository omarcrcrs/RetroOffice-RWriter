//! The OpenDocument Text package (`.odt`): what word processors save.
//!
//! An `.odt` file is a ZIP archive. Inside are the same things a `.fodt`
//! file has in one piece, sorted into several XML files:
//!
//! - `mimetype`: one line that says what kind of document this is. It must
//!   be the first file in the archive and must not be compressed, so that
//!   other programs can recognize the file from its first bytes.
//! - `content.xml`: the text, and the styles made for it.
//! - `styles.xml`: the styles of the whole document, and the page.
//! - `meta.xml`: who wrote the file.
//! - `META-INF/manifest.xml`: the list of the files above.
//! - `Pictures/`: the pictures of the document, each the file it came from.
//!
//! This file only packs and unpacks. What goes in the XML is in `fodt.rs`,
//! and how it is read is in `fodt/read.rs`: both formats share all of it.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::Path;

use retro_core::document::Document;
use retro_core::files::write_safely;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::fodt::{Import, MIMETYPE, PackageFiles, from_package, package_files};

/// Builds the bytes of an `.odt` file for a document.
pub fn to_odt(document: &Document) -> io::Result<Vec<u8>> {
    let PackageFiles {
        content,
        styles,
        meta,
        manifest,
        pictures,
        objects,
    } = package_files(document);

    // A fixed date in every entry: saving the same document twice gives
    // the same bytes.
    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default());
    let deflated = stored.compression_method(CompressionMethod::Deflated);

    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("mimetype", stored)?;
    archive.write_all(MIMETYPE.as_bytes())?;
    for (name, text) in [
        ("content.xml", content),
        ("styles.xml", styles),
        ("meta.xml", meta),
        ("META-INF/manifest.xml", manifest),
    ] {
        archive.start_file(name, deflated)?;
        archive.write_all(text.as_bytes())?;
    }
    // PNG and JPEG files are compressed already: they go in as they are.
    for (name, picture) in pictures {
        archive.start_file(name, stored)?;
        archive.write_all(picture.bytes())?;
    }
    // Each formula is a folder with its MathML.
    for (name, text) in objects {
        archive.start_file(format!("{name}/content.xml"), deflated)?;
        archive.write_all(text.as_bytes())?;
    }
    Ok(archive.finish()?.into_inner())
}

/// Writes a document to `path` as an `.odt` file, through a temporary file
/// so that a failure half-way never leaves a damaged document behind.
pub fn save_odt(document: &Document, path: &Path) -> io::Result<()> {
    write_safely(path, &to_odt(document)?)
}

/// Reads the `.odt` file at `path`. The error is a sentence for the user.
pub fn open_odt(path: &Path) -> Result<Import, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    from_odt(&bytes)
}

/// Reads the bytes of an `.odt` file.
pub fn from_odt(bytes: &[u8]) -> Result<Import, String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| "it is not an .odt file (not a ZIP archive)".to_string())?;

    // Spreadsheets, presentations and templates are packages too.
    let kind = entry(&mut archive, "mimetype")?;
    if kind.as_deref().map(str::trim) != Some(MIMETYPE) {
        return Err("it is not an OpenDocument text file".to_string());
    }
    // A file saved with a password has its XML scrambled, and says so in
    // the list of its files.
    let manifest = entry(&mut archive, "META-INF/manifest.xml")?.unwrap_or_default();
    if manifest.contains("encryption-data") {
        return Err("it is protected with a password".to_string());
    }

    let content = entry(&mut archive, "content.xml")?.ok_or("it has no text body")?;
    let styles = entry(&mut archive, "styles.xml")?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.into_owned()))
        .collect();
    // The pictures the text may name: the PNG and JPEG files of the
    // package. (Not the small picture of the first page that LibreOffice
    // keeps for file managers to show.)
    // And the formulas: each a folder with a `content.xml` of its own.
    let mut pictures = HashMap::new();
    for name in &names {
        let lower = name.to_ascii_lowercase();
        let is_picture = [".png", ".jpg", ".jpeg"]
            .iter()
            .any(|ending| lower.ends_with(ending));
        let is_object = name.ends_with("/content.xml");
        if (is_picture && !name.starts_with("Thumbnails/")) || is_object {
            let mut bytes = Vec::new();
            archive
                .by_name(name)
                .and_then(|mut file| Ok(file.read_to_end(&mut bytes)?))
                .map_err(|error| format!("it cannot be unpacked ({error})"))?;
            pictures.insert(name.clone(), bytes);
        }
    }
    let mut import = from_package(&content, styles.as_deref(), &pictures)?;

    // What a package can carry besides its XML, and saving would drop.
    // (Pictures and embedded objects are found by the reader, in the text.)
    let has = |folder: &str| names.iter().any(|name| name.starts_with(folder));
    if has("Basic/") || has("Scripts/") {
        import.lost.push("macros".to_string());
    }
    if has("META-INF/documentsignatures") {
        import.lost.push("signatures".to_string());
    }
    import.lost.sort();
    Ok(import)
}

/// The text of one file of the package, or `None` if it has no such file.
fn entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Option<String>, String> {
    let mut file = match archive.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(format!("it cannot be unpacked ({error})")),
    };
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|error| format!("it cannot be unpacked ({error})"))?;
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fodt::testing::{aligned, listed, marked, png, styled, with_formula, with_picture};
    use crate::fodt::{from_fodt, to_fodt};

    /// A document with every kind of thing Retro Writer can hold.
    fn sample() -> Document {
        let document = styled(&[
            ("Informe", "B"),
            ("\nuno ", ""),
            ("dos", "IU"),
            (" tres\nprimero\nsegundo\nfin   ", ""),
        ]);
        let document = aligned(document, "CLLLR");
        listed(document, "--nn-")
    }

    /// A package built by hand, for the cases our own writer never makes.
    fn package(files: &[(&str, &str)]) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(text.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn what_is_saved_as_odt_is_read_back_exactly() {
        let document = sample();
        let import = from_odt(&to_odt(&document).unwrap()).unwrap();
        assert_eq!(import.document, document);
        assert!(import.lost.is_empty(), "{:?}", import.lost);
        assert_eq!(
            marked(&import.document),
            "(C){B:Informe}|uno {IU:dos} tres|# primero|# segundo|(R)fin   "
        );
        // An empty document too.
        let empty = styled(&[]);
        assert_eq!(from_odt(&to_odt(&empty).unwrap()).unwrap().document, empty);
    }

    #[test]
    fn both_formats_hold_the_same_document() {
        let document = sample();
        let flat = from_fodt(&to_fodt(&document)).unwrap();
        let packed = from_odt(&to_odt(&document).unwrap()).unwrap();
        assert_eq!(flat, packed);
    }

    #[test]
    fn the_package_starts_with_an_uncompressed_mimetype() {
        let bytes = to_odt(&sample()).unwrap();
        // A ZIP entry is a 30-byte header, the name, then the data. With
        // the name `mimetype` first and its data stored as it is, the kind
        // of document can be read at byte 38 of any `.odt` file.
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert_eq!(&bytes[30..38], b"mimetype");
        assert_eq!(&bytes[38..38 + MIMETYPE.len()], MIMETYPE.as_bytes());

        let mut archive = ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
        let names: Vec<String> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "mimetype",
                "content.xml",
                "styles.xml",
                "meta.xml",
                "META-INF/manifest.xml"
            ]
        );
        // The list of files names each of the XML files.
        let manifest = entry(&mut archive, "META-INF/manifest.xml")
            .unwrap()
            .unwrap();
        for name in ["content.xml", "styles.xml", "meta.xml"] {
            assert!(
                manifest.contains(&format!("full-path=\"{name}\"")),
                "{name}"
            );
        }
        // The text is compressed; the whole file is smaller than its flat form.
        assert!(bytes.len() < to_fodt(&sample()).len());
    }

    #[test]
    fn saving_twice_gives_the_same_bytes() {
        assert_eq!(to_odt(&sample()).unwrap(), to_odt(&sample()).unwrap());
    }

    #[test]
    fn every_file_of_the_package_is_valid_xml_with_the_right_root() {
        let files = package_files(&sample());
        for (text, root) in [
            (&files.content, "document-content"),
            (&files.styles, "document-styles"),
            (&files.meta, "document-meta"),
            (&files.manifest, "manifest"),
        ] {
            let tree = roxmltree::Document::parse(text).unwrap();
            assert_eq!(tree.root_element().tag_name().name(), root);
        }
        // The text and its styles on one side, the page on the other.
        assert!(files.content.contains("<office:text>") && files.content.contains("RwCenter"));
        assert!(!files.content.contains("page-layout"));
        assert!(files.styles.contains("fo:page-width=\"8.5in\""));
        assert!(!files.styles.contains("<office:text>"));
    }

    #[test]
    fn a_style_of_the_text_wins_over_one_of_the_page_with_the_same_name() {
        // LibreOffice numbers its automatic styles P1, P2... in each file
        // on its own: `P1` in styles.xml belongs to a header or footer.
        let files = package_files(&styled(&[("hola", "")]));
        let content = files.content.replace(
            "<office:automatic-styles>",
            "<office:automatic-styles><style:style style:name=\"P1\" style:family=\"paragraph\">\
             <style:paragraph-properties fo:text-align=\"center\"/></style:style>",
        );
        let content = content.replace("text:style-name=\"Standard\"", "text:style-name=\"P1\"");
        let styles = files.styles.replace(
            "<office:automatic-styles>",
            "<office:automatic-styles><style:style style:name=\"P1\" style:family=\"paragraph\">\
             <style:paragraph-properties fo:text-align=\"end\"/></style:style>",
        );
        let import = from_package(&content, Some(&styles), &HashMap::new()).unwrap();
        assert_eq!(marked(&import.document), "(C)hola");
        assert!(import.lost.is_empty(), "{:?}", import.lost);
    }

    #[test]
    fn a_package_without_styles_is_read_and_says_what_it_lacks() {
        let files = package_files(&styled(&[("hola", "")]));
        let bytes = package(&[("mimetype", MIMETYPE), ("content.xml", &files.content)]);
        let import = from_odt(&bytes).unwrap();
        assert_eq!(marked(&import.document), "hola");
        // Its paragraphs name a style that is defined nowhere, so how they
        // were meant to look is unknown as well.
        assert_eq!(
            import.lost,
            [
                "fonts and line spacing",
                "page size",
                "paragraph formatting"
            ]
        );
    }

    #[test]
    fn macros_and_signatures_are_reported() {
        let files = package_files(&styled(&[("hola", "")]));
        let bytes = package(&[
            ("mimetype", MIMETYPE),
            ("content.xml", &files.content),
            ("styles.xml", &files.styles),
            ("Basic/Standard/Module1.xml", "<x/>"),
            ("META-INF/documentsignatures.xml", "<x/>"),
        ]);
        let import = from_odt(&bytes).unwrap();
        assert_eq!(import.lost, ["macros", "signatures"]);
        assert_eq!(marked(&import.document), "hola");
    }

    #[test]
    fn files_that_are_not_text_documents_are_refused() {
        let error = |bytes: &[u8]| from_odt(bytes).unwrap_err();
        assert_eq!(error(b"hola"), "it is not an .odt file (not a ZIP archive)");
        assert_eq!(error(b""), "it is not an .odt file (not a ZIP archive)");

        let files = package_files(&styled(&[("hola", "")]));
        let spreadsheet = "application/vnd.oasis.opendocument.spreadsheet";
        let bytes = package(&[("mimetype", spreadsheet), ("content.xml", &files.content)]);
        assert_eq!(error(&bytes), "it is not an OpenDocument text file");
        // Any other ZIP archive.
        let bytes = package(&[("notas.txt", "hola")]);
        assert_eq!(error(&bytes), "it is not an OpenDocument text file");

        let bytes = package(&[("mimetype", MIMETYPE)]);
        assert_eq!(error(&bytes), "it has no text body");
        let bytes = package(&[("mimetype", MIMETYPE), ("content.xml", "<a>")]);
        assert!(error(&bytes).starts_with("it is not valid XML"));
        let bytes = package(&[("mimetype", MIMETYPE), ("content.xml", &files.styles)]);
        assert_eq!(error(&bytes), "it is not an OpenDocument text file");

        let locked = "<manifest:encryption-data/>";
        let bytes = package(&[
            ("mimetype", MIMETYPE),
            ("META-INF/manifest.xml", locked),
            ("content.xml", "\u{1}\u{2}"),
        ]);
        assert_eq!(error(&bytes), "it is protected with a password");
    }

    #[test]
    fn saving_and_opening_go_through_the_disk() {
        let folder = std::env::temp_dir().join(format!("retro-odt-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("carta.odt");
        let document = sample();
        save_odt(&document, &path).unwrap();
        assert_eq!(open_odt(&path).unwrap().document, document);
        // No temporary file is left behind.
        let names: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["carta.odt"]);
        assert!(open_odt(&folder.join("nada.odt")).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    // ----- Pictures -----

    /// The start of a JPEG file of 300 by 200 pixels.
    fn jpeg() -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8];
        bytes.extend([0, 200, 1, 44, 3, 1, 0x22, 0]);
        bytes
    }

    #[test]
    fn pictures_go_in_the_package_as_the_files_they_are() {
        let document = with_picture(sample(), 1, png(96, 96), (10, 6));
        let document = with_picture(document, 4, jpeg(), (30, 12));
        let bytes = to_odt(&document).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
        let names: Vec<String> = archive
            .file_names()
            .filter_map(|name| name.ok().map(|name| name.into_owned()))
            .collect();
        let pictures: Vec<&String> = names
            .iter()
            .filter(|name| name.starts_with("Pictures/"))
            .collect();
        // One file for each, named after what the document calls it.
        let [first, second] = pictures[..] else {
            panic!("two pictures expected in {names:?}");
        };
        assert!(
            first.ends_with(".png") && second.ends_with(".jpg"),
            "{names:?}"
        );
        assert_eq!(first.len(), "Pictures/0123456789abcdef.png".len());
        // Byte for byte, and not compressed again.
        let mut file = archive.by_name(first).unwrap();
        assert_eq!(file.compression(), CompressionMethod::Stored);
        let mut inside = Vec::new();
        file.read_to_end(&mut inside).unwrap();
        assert_eq!(inside, png(96, 96));
        drop(file);

        // The text names them, and so does the list of files.
        let content = entry(&mut archive, "content.xml").unwrap().unwrap();
        assert!(content.contains(&format!("<draw:image xlink:href=\"{first}\"")));
        assert!(content.contains(&format!("<draw:image xlink:href=\"{second}\"")));
        assert!(!content.contains("binary-data"));
        let manifest = entry(&mut archive, "META-INF/manifest.xml")
            .unwrap()
            .unwrap();
        assert!(manifest.contains(&format!(
            "manifest:full-path=\"{first}\" manifest:media-type=\"image/png\""
        )));
        assert!(manifest.contains(&format!(
            "manifest:full-path=\"{second}\" manifest:media-type=\"image/jpeg\""
        )));
        roxmltree::Document::parse(&manifest).unwrap();
        roxmltree::Document::parse(&content).unwrap();
    }

    #[test]
    fn pictures_are_read_back_from_the_package_exactly() {
        let document = with_picture(sample(), 1, png(96, 96), (10, 6));
        let document = with_picture(document, 4, jpeg(), (30, 12));
        let import = from_odt(&to_odt(&document).unwrap()).unwrap();
        assert_eq!(import.lost, Vec::<String>::new());
        assert_eq!(import.document, document);
        assert_eq!(import.document.pictures_in_use().len(), 2);
        // Both formats hold the same document, pictures and all.
        let flat = from_fodt(&to_fodt(&document)).unwrap();
        assert_eq!(flat.document, import.document);
        // And saving it again gives the same bytes.
        assert_eq!(
            to_odt(&import.document).unwrap(),
            to_odt(&document).unwrap()
        );
    }

    #[test]
    fn a_formula_goes_in_the_package_as_a_folder_with_its_mathml() {
        let document = with_formula(sample(), 1, "x^2");
        let document = with_formula(document, 4, "\\frac{a}{b}");
        let bytes = to_odt(&document).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
        let names: Vec<String> = archive
            .file_names()
            .filter_map(|name| name.ok().map(|name| name.into_owned()))
            .collect();
        assert_eq!(
            names,
            [
                "mimetype",
                "content.xml",
                "styles.xml",
                "meta.xml",
                "META-INF/manifest.xml",
                "Object 1/content.xml",
                "Object 2/content.xml"
            ]
        );
        let mut text = |name: &str| {
            let mut text = String::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            text
        };
        assert_eq!(
            text("Object 1/content.xml"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><semantics><mrow><msup><mi>x</mi><mn>2</mn></msup></mrow><annotation encoding=\"StarMath 5.0\">x^{2} %%tex: x^2</annotation><annotation encoding=\"application/x-tex\">x^2</annotation></semantics></math>\n"
        );
        let manifest = text("META-INF/manifest.xml");
        for entry in [
            "<manifest:file-entry manifest:full-path=\"Object 1/content.xml\" manifest:media-type=\"text/xml\"/>",
            "<manifest:file-entry manifest:full-path=\"Object 2/\" manifest:version=\"1.3\" manifest:media-type=\"application/vnd.oasis.opendocument.formula\"/>",
        ] {
            assert!(manifest.contains(entry), "{entry}");
        }
        // The text names the folder, and says no size for the formula:
        // LibreOffice gives it the one it works out.
        let content = text("content.xml");
        let named = "<draw:frame draw:style-name=\"RwFormula\" draw:name=\"Object2\" text:anchor-type=\"as-char\" draw:z-index=\"1\"><draw:object xlink:href=\"./Object 2\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/></draw:frame>";
        assert!(content.contains(named), "{content}");
        assert!(
            text("styles.xml")
                .contains("<style:style style:name=\"Formula\" style:family=\"graphic\"/>")
        );
    }

    #[test]
    fn formulas_are_read_back_from_the_package_exactly() {
        let document = with_formula(sample(), 1, "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}");
        let document = with_formula(document, 4, "x^2");
        let document = with_picture(document, 0, png(96, 96), (10, 6));
        let packed = to_odt(&document).unwrap();
        let import = from_odt(&packed).unwrap();
        assert_eq!(import.lost, Vec::<String>::new());
        assert_eq!(import.document, document);
        // Both formats hold the same document, and saving it again gives
        // the same bytes.
        let flat = from_fodt(&to_fodt(&document)).unwrap();
        assert_eq!(flat.document, import.document);
        assert_eq!(to_odt(&import.document).unwrap(), packed);
    }

    #[test]
    fn a_picture_the_package_names_but_does_not_have_is_reported() {
        let document = with_picture(sample(), 1, png(96, 96), (10, 6));
        let whole = to_odt(&document).unwrap();
        // The same package without its pictures.
        let mut archive = ZipArchive::new(Cursor::new(&whole[..])).unwrap();
        let mut files = Vec::new();
        for name in [
            "mimetype",
            "content.xml",
            "styles.xml",
            "META-INF/manifest.xml",
        ] {
            files.push((name, entry(&mut archive, name).unwrap().unwrap()));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, text)| (*name, text.as_str()))
            .collect();
        let import = from_odt(&package(&files)).unwrap();
        assert_eq!(import.lost, ["images and drawings"]);
        assert!(import.document.pictures_in_use().is_empty());
        assert_eq!(import.document.text(), document.text());
    }
}
