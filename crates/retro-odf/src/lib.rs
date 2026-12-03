//! Reading and writing OpenDocument Text files for Retro Office.
//!
//! Two forms of the same format:
//! - `.odt`, the package every word processor saves: a ZIP archive with
//!   XML files inside (`odt.rs`).
//! - `.fodt`, the "flat" form: one XML file that can be read, compared and
//!   kept under version control as text (`fodt.rs`).
//!
//! What goes in the XML and how it is read back is the same for both, and
//! lives in `fodt.rs` and `fodt/read.rs`.

mod base64;
pub mod fodt;
pub mod odt;

use std::io;
use std::path::Path;

use retro_core::document::Document;

pub use fodt::Import;

/// The formats a document can be saved in and opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// The package, `.odt`.
    Odt,
    /// The flat file, `.fodt`.
    Fodt,
}

impl FileFormat {
    /// Both formats, the usual one first.
    pub const ALL: [FileFormat; 2] = [FileFormat::Odt, FileFormat::Fodt];

    /// The extension of the format's files, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            FileFormat::Odt => "odt",
            FileFormat::Fodt => "fodt",
        }
    }

    /// The format a file name asks for by its extension, in any letter
    /// case. `None` if it has another extension, or none.
    pub fn of(path: &Path) -> Option<FileFormat> {
        let extension = path.extension()?.to_str()?;
        FileFormat::ALL
            .into_iter()
            .find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }
}

/// Writes a document to `path`, in the format its extension asks for.
pub fn save(document: &Document, path: &Path) -> io::Result<()> {
    match FileFormat::of(path) {
        Some(FileFormat::Odt) => odt::save_odt(document, path),
        Some(FileFormat::Fodt) => fodt::save_fodt(document, path),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only .odt and .fodt files can be written",
        )),
    }
}

/// Reads the document at `path`, in the format its extension says it is.
/// The error is a sentence for the user.
pub fn open(path: &Path) -> Result<Import, String> {
    match FileFormat::of(path) {
        Some(FileFormat::Odt) => odt::open_odt(path),
        Some(FileFormat::Fodt) => fodt::open_fodt(path),
        None => Err("only .odt and .fodt files can be read".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::fodt::testing::styled;

    #[test]
    fn the_extension_chooses_the_format() {
        let format = |name: &str| FileFormat::of(Path::new(name));
        assert_eq!(format("carta.odt"), Some(FileFormat::Odt));
        assert_eq!(format("carta.fodt"), Some(FileFormat::Fodt));
        assert_eq!(format("/tmp/CARTA.ODT"), Some(FileFormat::Odt));
        assert_eq!(format("carta.v2.fodt"), Some(FileFormat::Fodt));
        assert_eq!(format("carta.docx"), None);
        assert_eq!(format("carta"), None);
        assert_eq!(format(".odt"), None);
    }

    #[test]
    fn a_document_goes_to_disk_and_back_in_either_format() {
        let folder = std::env::temp_dir().join(format!("retro-odf-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let document = styled(&[("uno ", ""), ("dos", "B"), ("\ntres", "")]);
        for format in FileFormat::ALL {
            let path = folder.join("carta").with_extension(format.extension());
            save(&document, &path).unwrap();
            let import = open(&path).unwrap();
            assert_eq!(import.document, document, "{format:?}");
            assert!(import.lost.is_empty(), "{format:?}");
        }
        // The two files are different things on disk: one is text, the
        // other a ZIP archive.
        assert!(
            fs::read(folder.join("carta.fodt"))
                .unwrap()
                .starts_with(b"<?xml")
        );
        assert!(
            fs::read(folder.join("carta.odt"))
                .unwrap()
                .starts_with(b"PK")
        );

        let other = folder.join("carta.txt");
        assert!(save(&document, &other).is_err());
        assert!(!other.exists());
        assert_eq!(
            open(&other).unwrap_err(),
            "only .odt and .fodt files can be read"
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
