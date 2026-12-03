//! Finishing the name of a file that is being typed in the command line.
//!
//! After `:e inf`, the Tab key looks in the folder for what starts with
//! `inf` and writes the rest. This file is the looking: which names of a
//! folder can follow what was typed. What Tab then does with them (write
//! the one there is, or go through several) is in `app.rs`.
//!
//! A name is typed as a path: folders, with `/` after each, and then the
//! start of the name. So there are two parts to it: the folder to look
//! in, which is everything up to the last `/`, and the start of the name,
//! which is what follows.

use std::fs;
use std::path::{Path, PathBuf};

use crate::app::typed_path;

/// The files a command works with, which are the ones Tab offers for it.
/// Folders are always offered: the file may be inside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// Documents: for `:e` and `:w`.
    Documents,
    /// Pictures: for `:image`.
    Pictures,
    /// PDF files: for `:pdf`, to save over one.
    Pdfs,
}

impl Wanted {
    /// What a command of the command line works with. `None` is a command
    /// that takes no file.
    pub(crate) fn by(command: &str) -> Option<Self> {
        match command.strip_suffix('!').unwrap_or(command) {
            "w" | "save" | "e" | "open" => Some(Self::Documents),
            "image" | "img" => Some(Self::Pictures),
            "pdf" => Some(Self::Pdfs),
            _ => None,
        }
    }

    /// Whether a file with this extension is one of them.
    fn takes(self, extension: &str) -> bool {
        let extensions: &[&str] = match self {
            Self::Documents => &["odt", "fodt"],
            Self::Pictures => &["png", "jpg", "jpeg"],
            Self::Pdfs => &["pdf"],
        };
        extensions
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    }
}

/// The names that can follow what was typed, each written as it would be
/// typed whole: with the folders that were typed before it, and with a
/// `/` at the end if it is a folder itself. In alphabetical order.
///
/// Capital letters count: `inf` is not `Inf`. But when nothing starts
/// with what was typed as it was typed, what starts with it in other
/// capitals is offered: better than nothing.
pub(crate) fn options(typed: &str, wanted: Wanted, home: Option<&str>) -> Vec<String> {
    // `~` alone is the home folder, about to be looked into.
    if typed == "~" && home.is_some() {
        return vec!["~/".to_string()];
    }
    let (folder, start) = match typed.rfind('/') {
        Some(slash) => typed.split_at(slash + 1),
        None => ("", typed),
    };
    let place = match folder {
        "" => PathBuf::from("."),
        folder => typed_path(folder, home),
    };
    let Ok(entries) = fs::read_dir(&place) else {
        return Vec::new();
    };
    // Everything in the folder that this command could take.
    let names: Vec<(String, bool)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            // Hidden files are for who asks for them.
            if name.starts_with('.') && !start.starts_with('.') {
                return None;
            }
            // A link to a folder is a folder to who types.
            let is_folder = fs::metadata(entry.path()).is_ok_and(|found| found.is_dir());
            let is_wanted = Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| wanted.takes(extension));
            (is_folder || is_wanted).then_some((name, is_folder))
        })
        .collect();
    let starting = |is_exact: bool| -> Vec<String> {
        let lowered = start.to_lowercase();
        names
            .iter()
            .filter(|(name, _)| {
                if is_exact {
                    name.starts_with(start)
                } else {
                    name.to_lowercase().starts_with(&lowered)
                }
            })
            .map(|(name, is_folder)| {
                let slash = if *is_folder { "/" } else { "" };
                format!("{folder}{name}{slash}")
            })
            .collect()
    };
    let mut found = starting(true);
    if found.is_empty() {
        found = starting(false);
    }
    found.sort_by_key(|name| name.to_lowercase());
    found
}

/// What all the names start with: as far as Tab can write when there are
/// several to choose from.
pub(crate) fn common_start(names: &[String]) -> String {
    let Some((first, rest)) = names.split_first() else {
        return String::new();
    };
    let mut length = first.chars().count();
    for name in rest {
        let same = first
            .chars()
            .zip(name.chars())
            .take_while(|(one, other)| one == other)
            .count();
        length = length.min(same);
    }
    first.chars().take(length).collect()
}

/// The last part of a name as `options` gives it: the name alone, without
/// the folders before it. This is what is shown in a list.
pub(crate) fn short(name: &str) -> &str {
    let end = name.strip_suffix('/').unwrap_or(name);
    match end.rfind('/') {
        Some(slash) => &name[slash + 1..],
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::TestFolder;

    /// A folder with a bit of everything, and its path with a `/` after.
    fn folder(test: &str) -> (TestFolder, String) {
        let folder = TestFolder::new(test);
        for name in [
            "informe.odt",
            "informe-2.fodt",
            "Indice.ODT",
            "notas.txt",
            "foto.png",
            "salida.pdf",
            ".oculto.odt",
            "imagenes/lago.jpg",
            "imagenes/datos.csv",
        ] {
            let path = PathBuf::from(folder.file(name));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
        let path = format!("{}/", folder.file(""));
        (folder, path.replace("//", "/"))
    }

    /// The names found, without the folder they are in.
    fn found(path: &str, typed: &str, wanted: Wanted) -> Vec<String> {
        options(&format!("{path}{typed}"), wanted, None)
            .iter()
            .map(|name| name.strip_prefix(path).expect("in the folder").to_string())
            .collect()
    }

    #[test]
    fn each_command_is_offered_its_files_and_every_folder() {
        let (_folder, path) = folder("complete-kinds");
        assert_eq!(
            found(&path, "", Wanted::Documents),
            ["imagenes/", "Indice.ODT", "informe-2.fodt", "informe.odt"]
        );
        assert_eq!(
            found(&path, "", Wanted::Pictures),
            ["foto.png", "imagenes/"]
        );
        assert_eq!(found(&path, "", Wanted::Pdfs), ["imagenes/", "salida.pdf"]);
        // Inside a folder, the same.
        assert_eq!(
            found(&path, "imagenes/", Wanted::Pictures),
            ["imagenes/lago.jpg"]
        );
        assert_eq!(
            found(&path, "imagenes/", Wanted::Documents),
            Vec::<String>::new()
        );

        assert_eq!(Wanted::by("e"), Some(Wanted::Documents));
        assert_eq!(Wanted::by("w!"), Some(Wanted::Documents));
        assert_eq!(Wanted::by("save"), Some(Wanted::Documents));
        assert_eq!(Wanted::by("img"), Some(Wanted::Pictures));
        assert_eq!(Wanted::by("pdf!"), Some(Wanted::Pdfs));
        assert_eq!(Wanted::by("bold"), None);
        assert_eq!(Wanted::by("math"), None);
    }

    #[test]
    fn only_what_starts_with_what_was_typed_is_offered() {
        let (_folder, path) = folder("complete-start");
        assert_eq!(
            found(&path, "inf", Wanted::Documents),
            ["informe-2.fodt", "informe.odt"]
        );
        assert_eq!(found(&path, "informe.", Wanted::Documents), ["informe.odt"]);
        assert_eq!(found(&path, "im", Wanted::Documents), ["imagenes/"]);
        assert_eq!(found(&path, "zzz", Wanted::Documents), Vec::<String>::new());
        // Capitals count...
        assert_eq!(found(&path, "In", Wanted::Documents), ["Indice.ODT"]);
        assert_eq!(
            found(&path, "i", Wanted::Documents),
            ["imagenes/", "informe-2.fodt", "informe.odt"]
        );
        // ...until nothing is found with them.
        assert_eq!(
            found(&path, "INF", Wanted::Documents),
            ["informe-2.fodt", "informe.odt"]
        );
        // Hidden files, only when asked for.
        assert_eq!(found(&path, ".", Wanted::Documents), [".oculto.odt"]);
        // A folder that is not there has nothing.
        assert_eq!(
            found(&path, "nada/", Wanted::Documents),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_home_folder_and_the_folder_of_the_program_are_looked_in() {
        let (folder, _) = folder("complete-home");
        let home = folder.file("");
        let home = home.trim_end_matches('/');
        assert_eq!(options("~", Wanted::Documents, Some(home)), ["~/"]);
        assert_eq!(
            options("~/inf", Wanted::Documents, Some(home)),
            ["~/informe-2.fodt", "~/informe.odt"]
        );
        assert_eq!(
            options("~/imagenes/l", Wanted::Pictures, Some(home)),
            ["~/imagenes/lago.jpg"]
        );
        // Without a folder, the one the program was started in: for the
        // tests, the folder of this crate.
        assert_eq!(options("sr", Wanted::Documents, None), ["src/"]);
        assert_eq!(
            options("src/zz", Wanted::Documents, None),
            Vec::<String>::new()
        );
    }

    #[test]
    fn several_names_are_written_as_far_as_they_are_the_same() {
        let names =
            |list: &[&str]| -> Vec<String> { list.iter().map(|name| name.to_string()).collect() };
        assert_eq!(
            common_start(&names(&["informe.odt", "informe-2.fodt"])),
            "informe"
        );
        assert_eq!(common_start(&names(&["a/b.odt", "a/c.odt"])), "a/");
        assert_eq!(common_start(&names(&["año.odt", "añil.odt"])), "añ");
        assert_eq!(common_start(&names(&["uno.odt"])), "uno.odt");
        assert_eq!(common_start(&names(&["x", "y"])), "");
        assert_eq!(common_start(&[]), "");

        assert_eq!(short("a/b/informe.odt"), "informe.odt");
        assert_eq!(short("a/b/imagenes/"), "imagenes/");
        assert_eq!(short("informe.odt"), "informe.odt");
        assert_eq!(short("~/"), "~/");
    }
}
