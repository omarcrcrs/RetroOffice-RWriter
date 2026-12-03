//! The system clipboard: the one all the programs of the desktop share.
//!
//! A program in a terminal cannot touch it by itself. There are two ways
//! round that, and Retro Writer uses both:
//!
//! - **Asking the terminal**, with an escape sequence known as OSC 52:
//!   `ESC ] 52 ; c ; <text in base64> BEL`. kitty, foot, Alacritty, WezTerm
//!   and most others obey it for writing. It also works through SSH,
//!   because it travels with the rest of the output. Reading this way is
//!   something terminals refuse or ask permission for.
//! - **Running the small programs made for it**: `wl-copy` and `wl-paste`
//!   on Wayland, `xclip` or `xsel` on X11. This is what Neovim does, and it
//!   is the way to read. If none is installed, text from other programs
//!   still comes in through the terminal's own paste (see `App::on_paste`).

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// How long a clipboard program may take before it is given up on. They
/// answer in a few milliseconds; one that hangs must not hang the editor.
const PATIENCE: Duration = Duration::from_millis(500);

/// A set of programs that read and write the system clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `wl-paste` and `wl-copy`, from the package wl-clipboard (Wayland).
    WlClipboard,
    /// `xclip` (X11).
    Xclip,
    /// `xsel` (X11).
    Xsel,
}

impl Tool {
    /// The tool to use in this session, found once and remembered. `None`
    /// when there is no desktop to talk to, or its tool is not installed.
    pub fn find() -> Option<Tool> {
        static FOUND: OnceLock<Option<Tool>> = OnceLock::new();
        *FOUND.get_or_init(|| {
            let is_set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
            Tool::choose(is_set("WAYLAND_DISPLAY"), is_set("DISPLAY"), is_installed)
        })
    }

    /// Which tool fits a session: the Wayland one on Wayland, otherwise
    /// one of the X11 ones. `has` says whether a program is installed.
    fn choose(wayland: bool, x11: bool, has: impl Fn(&str) -> bool) -> Option<Tool> {
        if wayland && has("wl-paste") && has("wl-copy") {
            Some(Tool::WlClipboard)
        } else if x11 && has("xclip") {
            Some(Tool::Xclip)
        } else if x11 && has("xsel") {
            Some(Tool::Xsel)
        } else {
            None
        }
    }

    /// The command that prints what the clipboard holds.
    fn reader(self) -> (&'static str, &'static [&'static str]) {
        match self {
            // Without the flag, wl-paste adds a line break of its own.
            Tool::WlClipboard => ("wl-paste", &["--no-newline"]),
            Tool::Xclip => ("xclip", &["-selection", "clipboard", "-o"]),
            Tool::Xsel => ("xsel", &["--clipboard", "--output"]),
        }
    }

    /// The command that puts on the clipboard what it is given to read.
    fn writer(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Tool::WlClipboard => ("wl-copy", &[]),
            Tool::Xclip => ("xclip", &["-selection", "clipboard", "-i"]),
            Tool::Xsel => ("xsel", &["--clipboard", "--input"]),
        }
    }
}

/// The text on the system clipboard. `None` when there is no tool to read
/// it with, when it holds nothing, or when what it holds is not text.
pub fn read_system() -> Option<String> {
    let (program, arguments) = Tool::find()?.reader();
    let bytes = run(program, arguments, None, PATIENCE)?;
    String::from_utf8(bytes).ok()
}

/// Puts text on the system clipboard with the session's tool. Returns
/// whether there was a tool and it took the text.
pub fn write_system(text: &str) -> bool {
    Tool::find().is_some_and(|tool| {
        let (program, arguments) = tool.writer();
        run(program, arguments, Some(text), PATIENCE).is_some()
    })
}

/// Whether a program can be found in the folders of `PATH`.
fn is_installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|folders| {
        std::env::split_paths(&folders).any(|folder| folder.join(program).is_file())
    })
}

/// Runs a program and returns what it printed. With `input`, the program
/// is given that text to read instead, and what it prints is thrown away.
/// `None` if it cannot be started, ends with an error, or takes longer
/// than `patience`, in which case it is stopped.
fn run(
    program: impl AsRef<Path>,
    arguments: &[&str],
    input: Option<&str>,
    patience: Duration,
) -> Option<Vec<u8>> {
    let pipe_if = |wanted: bool| {
        if wanted {
            Stdio::piped()
        } else {
            Stdio::null()
        }
    };
    let mut child = Command::new(program.as_ref())
        .args(arguments)
        .stdin(pipe_if(input.is_some()))
        .stdout(pipe_if(input.is_none()))
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        // Closing the pipe, at the end of this block, tells the program
        // that the text is complete.
        let _ = stdin.write_all(text.as_bytes());
    }
    // What it prints is collected on another thread: a program stops and
    // waits when nobody reads its output, and would then never finish.
    let (sender, receiver) = mpsc::channel();
    let output = child.stdout.take();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut output) = output {
            let _ = output.read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });

    let deadline = Instant::now() + patience;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = receiver.recv_timeout(patience).ok()?;
                return status.success().then_some(bytes);
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => {
                // Too slow, or gone wrong: stop it and do without.
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// The escape sequences that put `text` on the system clipboard.
pub fn copy_sequence(text: &str) -> String {
    // kitty, depending on its version and settings, joins the texts of
    // successive requests instead of replacing one with the next. So the
    // clipboard is emptied first: `!` is not base64, and to every terminal
    // that means "empty it".
    format!("\x1b]52;c;!\x07\x1b]52;c;{}\x07", base64(text.as_bytes()))
}

/// Base64: a way of writing any bytes using only letters, digits, `+` and
/// `/`. Every three bytes become four characters. (The pictures sent to
/// the terminal are written this way too: see `graphics.rs`.)
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        // Up to three bytes side by side in one number, 24 bits wide.
        let mut group = 0u32;
        for (index, &byte) in chunk.iter().enumerate() {
            group |= u32::from(byte) << (16 - 8 * index);
        }
        // Read back six bits at a time. A short last chunk is padded with `=`.
        for index in 0..4 {
            if index <= chunk.len() {
                let six_bits = (group >> (18 - 6 * index)) & 0b11_1111;
                text.push(char::from(ALPHABET[six_bits as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// Runs a line of shell.
    fn shell(line: &str, input: Option<&str>, patience: Duration) -> Option<Vec<u8>> {
        run("sh", &["-c", line], input, patience)
    }

    #[test]
    fn the_tool_follows_the_kind_of_desktop_and_what_is_installed() {
        let all = |_: &str| true;
        let none = |_: &str| false;
        let only = |wanted: &'static str| move |program: &str| program == wanted;
        assert_eq!(Tool::choose(true, false, all), Some(Tool::WlClipboard));
        // Wayland sessions usually offer X11 too: Wayland's own tool wins.
        assert_eq!(Tool::choose(true, true, all), Some(Tool::WlClipboard));
        assert_eq!(Tool::choose(false, true, all), Some(Tool::Xclip));
        assert_eq!(Tool::choose(false, true, only("xsel")), Some(Tool::Xsel));
        // On Wayland without wl-clipboard, an X11 tool still works.
        assert_eq!(Tool::choose(true, true, only("xclip")), Some(Tool::Xclip));
        // Half of wl-clipboard is not enough.
        assert_eq!(Tool::choose(true, false, only("wl-paste")), None);
        // No desktop (a console, SSH), or nothing installed.
        assert_eq!(Tool::choose(false, false, all), None);
        assert_eq!(Tool::choose(true, true, none), None);
    }

    #[test]
    fn each_tool_has_its_commands() {
        assert_eq!(
            Tool::WlClipboard.reader(),
            ("wl-paste", &["--no-newline"][..])
        );
        assert_eq!(Tool::WlClipboard.writer(), ("wl-copy", &[][..]));
        for tool in [Tool::Xclip, Tool::Xsel] {
            // Both must be told to use the clipboard of Ctrl+C and Ctrl+V,
            // not the one of the middle mouse button.
            let reader = tool.reader().1.join(" ");
            let writer = tool.writer().1.join(" ");
            assert!(reader.contains("clipboard") && writer.contains("clipboard"));
            assert_ne!(reader, writer);
        }
    }

    #[test]
    fn a_program_is_run_and_what_it_prints_comes_back() {
        assert_eq!(
            shell("printf 'hola\\nñ'", None, SECOND).unwrap(),
            "hola\nñ".as_bytes()
        );
        assert_eq!(shell("true", None, SECOND).unwrap(), b"");
        // More than a pipe holds at once.
        let big = shell("head -c 300000 /dev/zero", None, SECOND).unwrap();
        assert_eq!(big.len(), 300_000);
    }

    #[test]
    fn a_program_is_given_the_text_to_read() {
        let file = std::env::temp_dir().join(format!("retro-clip-{}.txt", std::process::id()));
        let line = format!("cat > '{}'", file.display());
        assert!(shell(&line, Some("uno\ndos ñ"), SECOND).is_some());
        assert_eq!(fs::read_to_string(&file).unwrap(), "uno\ndos ñ");
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_program_that_fails_hangs_or_is_missing_gives_nothing() {
        assert_eq!(shell("printf 'x'; exit 3", None, SECOND), None);
        assert_eq!(run("no-such-program-anywhere", &[], None, SECOND), None);
        // One that never ends is stopped, and soon.
        let start = Instant::now();
        assert_eq!(shell("sleep 30", None, Duration::from_millis(100)), None);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn programs_are_looked_for_in_the_path() {
        assert!(is_installed("sh"));
        assert!(!is_installed("no-such-program-anywhere"));
    }

    #[test]
    fn base64_matches_the_standard_examples() {
        // The test vectors of RFC 4648, the document that defines base64.
        let examples = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in examples {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn base64_handles_every_byte_value() {
        let bytes: Vec<u8> = (0..=255).collect();
        let encoded = base64(&bytes);
        assert_eq!(encoded.len(), 344);
        assert!(encoded.starts_with("AAECAwQFBgcICQoL"));
        assert!(encoded.ends_with("+fr7/P3+/w=="));
    }

    #[test]
    fn copying_empties_the_clipboard_and_then_sets_it() {
        // "año" is 4 bytes in UTF-8: 61 C3 B1 6F.
        assert_eq!(
            copy_sequence("año"),
            "\x1b]52;c;!\x07\x1b]52;c;YcOxbw==\x07"
        );
    }
}
