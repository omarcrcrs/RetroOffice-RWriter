//! Writing files without ever leaving half of one behind.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Writes `bytes` to a temporary file next to `path` and then renames it
/// over `path`. The file is either the old one or the whole new one, never
/// part of each, whatever goes wrong on the way.
pub fn write_safely(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);

    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        // Best effort: do not leave the temporary file lying around.
        let _ = fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_replaced_whole_and_nothing_else_is_left() {
        let folder = std::env::temp_dir().join(format!("retro-files-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("nota.txt");
        write_safely(&path, b"uno").unwrap();
        write_safely(&path, b"dos y tres").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"dos y tres");
        let names: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["nota.txt"]);

        // A folder that does not exist: an error, and still no stray file.
        let missing = folder.join("no").join("nota.txt");
        assert!(write_safely(&missing, b"x").is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }
}
