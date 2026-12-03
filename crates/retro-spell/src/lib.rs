//! Spell checking, with the dictionaries the system already has.
//!
//! Nearly every free program that checks spelling (LibreOffice, Firefox,
//! Chromium) reads dictionaries in the format of Hunspell: for each
//! language a `.dic` file with the words and an `.aff` file with the rules
//! to build plurals, conjugations and the like from them. On Arch they come
//! in packages such as `hunspell-es_mx` and `hunspell-en_us`, and are
//! installed in `/usr/share/hunspell`. Retro Office reads those same files,
//! so it carries no dictionaries of its own.
//!
//! This crate finds the dictionaries (`Speller::load`), says whether a word
//! is spelled right in any of the languages in use (`Speller::check`),
//! proposes corrections (`Speller::suggest`), and keeps the words the user
//! adds. It also says what counts as a word in a line of text (`words`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasherDefault, DefaultHasher};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A dictionary whose words are always kept in the same order.
///
/// The library's own choice shuffles them differently every time the
/// program runs, and with them the corrections it proposes: the same
/// slip would get `1 world` today and `1 World` tomorrow.
type Dictionary = spellbook::Dictionary<BuildHasherDefault<DefaultHasher>>;

/// For each language that can be asked for by its two letters, the
/// dictionaries to look for, the preferred one first. Any other dictionary
/// of the language will do after these.
const PREFERRED: &[(&str, &[&str])] = &[
    ("es", &["es_MX", "es_ES", "es_ANY", "es"]),
    ("en", &["en_US", "en_GB", "en"]),
];

/// The languages checked when none is named.
pub const DEFAULT_LANGUAGES: &[&str] = &["es", "en"];

/// Checks words against one or more dictionaries at once: a word is right
/// if any of the languages has it, so a text can mix them freely.
pub struct Speller {
    /// Each dictionary with its name, such as `es_MX`.
    dictionaries: Vec<(String, Dictionary)>,
    /// Words the user has added, in lowercase.
    own: HashSet<String>,
    /// Where those words are kept between sessions, one per line.
    own_file: Option<PathBuf>,
    /// The usual languages that were looked for and have no dictionary.
    missing: Vec<String>,
    /// What has been found out about each word so far. Checking a word
    /// against the rules of a language takes a while; a text repeats its
    /// words, and the screen is drawn many times a second.
    seen: RefCell<HashMap<String, bool>>,
}

impl Speller {
    /// A speller with no dictionaries yet: every word is right to it.
    pub fn new() -> Self {
        Self {
            dictionaries: Vec::new(),
            own: HashSet::new(),
            own_file: None,
            missing: Vec::new(),
            seen: RefCell::new(HashMap::new()),
        }
    }

    /// Adds a dictionary from the text of its two files.
    pub fn add_dictionary(&mut self, name: &str, aff: &str, dic: &str) -> Result<(), String> {
        let dictionary = Dictionary::new_with_hasher(aff, dic, BuildHasherDefault::default())
            .map_err(|error| format!("the {name} dictionary cannot be read ({error})"))?;
        self.dictionaries.push((name.to_string(), dictionary));
        self.seen.borrow_mut().clear();
        Ok(())
    }

    /// Finds and reads the dictionaries of `languages` in `folders`. A
    /// language is two letters (`es`: the best Spanish dictionary there
    /// is) or the exact name of a dictionary (`es_AR`). The error is a
    /// sentence for the user that names what is missing.
    pub fn load(languages: &[&str], folders: &[PathBuf]) -> Result<Self, String> {
        let mut speller = Self::new();
        for language in languages {
            let Some((name, dic)) = find(language, folders) else {
                return Err(format!(
                    "No dictionary for \"{language}\". Install one, such as {}",
                    package_for(language)
                ));
            };
            let aff = read_text(&dic.with_extension("aff"))?;
            let dic = read_text(&dic)?;
            speller.add_dictionary(&name, &aff, &dic)?;
        }
        Ok(speller)
    }

    /// Reads the dictionaries of the usual languages, Spanish and English,
    /// that are in `folders`, and takes note of the one that is not
    /// (see `missing`). The error, when neither is, names what to install.
    pub fn load_usual(folders: &[PathBuf]) -> Result<Self, String> {
        let found = installed(DEFAULT_LANGUAGES, folders);
        if found.is_empty() {
            let packages: Vec<String> = DEFAULT_LANGUAGES
                .iter()
                .map(|language| package_for(language))
                .collect();
            return Err(format!(
                "No spelling dictionaries found. Install {}",
                packages.join(" and ")
            ));
        }
        let mut speller = Self::load(&found, folders)?;
        for language in DEFAULT_LANGUAGES {
            if !found.contains(language) {
                speller.note_missing(language);
            }
        }
        Ok(speller)
    }

    /// The speller the program uses: the system's dictionaries for the
    /// languages named, or for the usual ones when none is named, and the
    /// user's own words. The error names what to install.
    pub fn load_system(languages: &[&str]) -> Result<Self, String> {
        let folders = system_folders();
        let speller = if languages.is_empty() {
            Self::load_usual(&folders)?
        } else {
            Self::load(languages, &folders)?
        };
        Ok(match own_words_file() {
            Some(file) => speller.with_own_words(file),
            None => speller,
        })
    }

    /// Takes note that a language was wanted and has no dictionary.
    pub fn note_missing(&mut self, language: &str) {
        self.missing.push(language.to_string());
    }

    /// The usual languages that have no dictionary, such as `es`: words
    /// of theirs will be marked as wrong.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    /// The packages that bring the dictionaries that are missing.
    pub fn missing_packages(&self) -> Vec<String> {
        self.missing
            .iter()
            .map(|language| package_for(language))
            .collect()
    }

    /// Reads the user's own words from a file, one per line, and keeps
    /// the file as the place to write new ones. A file that does not exist
    /// yet is not an error: it will be created with the first word.
    pub fn with_own_words(mut self, file: PathBuf) -> Self {
        if let Ok(text) = fs::read_to_string(&file) {
            self.own.extend(
                text.lines()
                    .map(|word| word.trim().to_lowercase())
                    .filter(|word| !word.is_empty()),
            );
        }
        self.own_file = Some(file);
        self.seen.borrow_mut().clear();
        self
    }

    /// The names of the dictionaries in use, such as `es_MX`.
    pub fn languages(&self) -> Vec<&str> {
        self.dictionaries
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Whether a word is spelled right: one of the dictionaries has it, or
    /// the user added it. Things that are not words of a language are
    /// always right: single letters, words with digits (`H2O`, `3D`) and
    /// words all in capitals, which are mostly initials (`PDF`).
    pub fn check(&self, word: &str) -> bool {
        if let Some(&known) = self.seen.borrow().get(word) {
            return known;
        }
        // Typographic apostrophes are the same letter to a dictionary.
        let plain = word.replace('’', "'");
        let letters = plain.chars().filter(|c| c.is_alphabetic()).count();
        let is_exempt = letters < 2
            || plain.chars().any(|c| c.is_numeric())
            || plain.chars().all(|c| !c.is_lowercase());
        let right = is_exempt
            || self.dictionaries.is_empty()
            || self.own.contains(&plain.to_lowercase())
            || self
                .dictionaries
                .iter()
                .any(|(_, dictionary)| dictionary.check(&plain));
        self.seen.borrow_mut().insert(word.to_string(), right);
        right
    }

    /// Words to put in place of a wrong one, the likeliest first, at most
    /// `limit` of them, taken from each language in turn.
    pub fn suggest(&self, word: &str, limit: usize) -> Vec<String> {
        let plain = word.replace('’', "'");
        let mut by_language: Vec<Vec<String>> = Vec::new();
        for (_, dictionary) in &self.dictionaries {
            let mut found = Vec::new();
            dictionary.suggest(&plain, &mut found);
            by_language.push(found);
        }
        // The first of each language, then the second of each, and so on.
        let mut suggestions: Vec<String> = Vec::new();
        let longest = by_language.iter().map(Vec::len).max().unwrap_or(0);
        for rank in 0..longest {
            for found in &by_language {
                if let Some(suggestion) = found.get(rank)
                    && !suggestions.contains(suggestion)
                {
                    suggestions.push(suggestion.clone());
                }
            }
        }
        // A dictionary cannot tell which language the word was meant in,
        // and the first idea of the wrong one is often far from the word.
        // So the nearest come first: fewest slips of the finger away, then
        // those that keep the word's capital or lack of one. The sort keeps
        // the order above among equals.
        let starts_upper = |text: &str| text.chars().next().is_some_and(char::is_uppercase);
        suggestions.sort_by_cached_key(|suggestion| {
            let changes_capital = starts_upper(suggestion) != starts_upper(&plain);
            (slips_between(&plain, suggestion), changes_capital)
        });
        suggestions.truncate(limit);
        suggestions
    }

    /// Takes a word as right from now on, and writes it to the file of the
    /// user's words if there is one. The error says why it could not be
    /// written; the word is still good for this session.
    pub fn add_word(&mut self, word: &str) -> Result<(), String> {
        let word = word.replace('’', "'").to_lowercase();
        if !self.own.insert(word.clone()) {
            return Ok(());
        }
        self.seen.borrow_mut().clear();
        let Some(file) = &self.own_file else {
            return Ok(());
        };
        let mut words: Vec<&str> = self.own.iter().map(String::as_str).collect();
        words.sort_unstable();
        let text = words.join("\n") + "\n";
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        fs::write(file, text).map_err(|error| format!("{}: {error}", file.display()))
    }
}

impl Default for Speller {
    fn default() -> Self {
        Self::new()
    }
}

/// The parts of a line of text to check, as ranges of its characters.
///
/// A word is a run of letters and digits. An apostrophe between two
/// letters is part of the word (`don't`, `l'eau`); hyphens and every other
/// sign separate words, so `bien-estar` is two.
pub fn words(text: &[char]) -> Vec<Range<usize>> {
    let is_apostrophe = |c: char| c == '\'' || c == '’';
    let mut found = Vec::new();
    let mut start = None;
    for (index, &character) in text.iter().enumerate() {
        let joins = is_apostrophe(character)
            && index > 0
            && text[index - 1].is_alphabetic()
            && text.get(index + 1).is_some_and(|next| next.is_alphabetic());
        if character.is_alphanumeric() || joins {
            start.get_or_insert(index);
        } else if let Some(from) = start.take() {
            found.push(from..index);
        }
    }
    if let Some(from) = start {
        found.push(from..text.len());
    }
    found
}

/// The folders where the system keeps Hunspell dictionaries. `DICPATH`,
/// the variable Hunspell itself reads, comes first if it is set.
pub fn system_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::env::var_os("DICPATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    folders.extend(
        [
            "/usr/share/hunspell",
            "/usr/share/myspell/dicts",
            "/usr/share/myspell",
        ]
        .map(PathBuf::from),
    );
    folders
}

/// How many slips of the finger turn one word into the other: a letter
/// missing, one too many, a wrong one, or two neighbours swapped. Capitals
/// do not count.
fn slips_between(one: &str, other: &str) -> usize {
    let one: Vec<char> = one.to_lowercase().chars().collect();
    let other: Vec<char> = other.to_lowercase().chars().collect();
    // rows[i][j]: slips between the first i letters of one word and the
    // first j of the other.
    let mut rows = vec![vec![0usize; other.len() + 1]; one.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=one.len() {
        for j in 1..=other.len() {
            let differs = usize::from(one[i - 1] != other[j - 1]);
            let mut least = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + differs);
            let swapped =
                i > 1 && j > 1 && one[i - 1] == other[j - 2] && one[i - 2] == other[j - 1];
            if swapped {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = least;
        }
    }
    rows[one.len()][other.len()]
}

/// Those of `languages` that have a dictionary in `folders`.
pub fn installed<'a>(languages: &[&'a str], folders: &[PathBuf]) -> Vec<&'a str> {
    languages
        .iter()
        .copied()
        .filter(|language| find(language, folders).is_some())
        .collect()
}

/// Where the user's own words are kept between sessions:
/// `~/.config/retro-office/words.txt`, or under `XDG_CONFIG_HOME` if set.
fn own_words_file() -> Option<PathBuf> {
    let is_set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let config = is_set("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| is_set("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("retro-office").join("words.txt"))
}

/// The dictionary for a language: its name and its `.dic` file. Only a
/// dictionary with both of its files counts.
fn find(language: &str, folders: &[PathBuf]) -> Option<(String, PathBuf)> {
    let is_whole = |dic: &Path| dic.is_file() && dic.with_extension("aff").is_file();
    let preferred = PREFERRED
        .iter()
        .find(|(short, _)| *short == language)
        .map_or(&[][..], |(_, names)| *names);
    // A name given exactly, then the preferred ones, in every folder.
    for name in std::iter::once(&language).chain(preferred) {
        for folder in folders {
            let dic = folder.join(format!("{name}.dic"));
            if is_whole(&dic) {
                return Some((name.to_string(), dic));
            }
        }
    }
    // Any other dictionary of the language: `es_AR` for `es`.
    let prefix = format!("{language}_");
    for folder in folders {
        let mut others: Vec<PathBuf> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|extension| extension == "dic")
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with(&prefix))
                    && is_whole(path)
            })
            .collect();
        others.sort();
        if let Some(dic) = others.into_iter().next() {
            let name = dic.file_stem()?.to_str()?.to_string();
            return Some((name, dic));
        }
    }
    None
}

/// The Arch package that brings a dictionary for a language.
fn package_for(language: &str) -> String {
    match language {
        "es" => "hunspell-es_mx".to_string(),
        "en" => "hunspell-en_us".to_string(),
        other => format!("hunspell-{}", other.to_lowercase()),
    }
}

/// Reads a dictionary file. Most are UTF-8; older ones are Latin-1, where
/// every byte is the character of the same number.
fn read_text(file: &Path) -> Result<String, String> {
    let bytes = fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => error.into_bytes().into_iter().map(char::from).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two tiny dictionaries. `/S` lets a word take the ending of rule S.
    const AFF: &str = "SET UTF-8\nTRY aeiouslnrdtcmp\nSFX S Y 1\nSFX S 0 s [aeiou]\n";
    const SPANISH: &str = "5\nhola\ncasa/S\nmundo/S\nniño/S\nMéxico\n";
    const ENGLISH: &str = "4\nhello\nworld/S\ndon't\nhouse/S\n";

    fn speller() -> Speller {
        let mut speller = Speller::new();
        speller.add_dictionary("es_XX", AFF, SPANISH).unwrap();
        speller.add_dictionary("en_XX", AFF, ENGLISH).unwrap();
        speller
    }

    /// A folder for the files of one test, removed when it ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("retro-spell-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// Writes the two files of a dictionary.
        fn dictionary(&self, name: &str, dic: &str) {
            fs::write(self.0.join(format!("{name}.aff")), AFF).unwrap();
            fs::write(self.0.join(format!("{name}.dic")), dic).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_word_is_right_if_any_of_the_languages_has_it() {
        let speller = speller();
        for word in ["hola", "casas", "niños", "hello", "houses", "don't"] {
            assert!(speller.check(word), "{word}");
        }
        for word in ["holaa", "casaz", "wrold", "helo"] {
            assert!(!speller.check(word), "{word}");
        }
        assert_eq!(speller.languages(), ["es_XX", "en_XX"]);
        // The answer is the same the second time, when it is remembered.
        assert!(!speller.check("holaa") && speller.check("hola"));
    }

    #[test]
    fn capitals_follow_the_rules_of_the_dictionary() {
        let speller = speller();
        // At the start of a sentence any word may have a capital.
        assert!(speller.check("Hola") && speller.check("Hello"));
        // A name is right only with its capital.
        assert!(speller.check("México") && !speller.check("méxico"));
        assert!(!speller.check("Holaa"));
    }

    #[test]
    fn what_is_not_a_word_of_a_language_is_never_wrong() {
        let speller = speller();
        // Single letters, words with digits, and initials.
        for word in ["a", "y", "x", "H2O", "3D", "mp3", "PDF", "INEC", "ÑU"] {
            assert!(speller.check(word), "{word}");
        }
        // A typographic apostrophe is an apostrophe.
        assert!(speller.check("don’t"));
        assert!(!speller.check("dont"));
        // With no dictionaries, nothing is wrong.
        assert!(Speller::new().check("xyzzy"));
    }

    #[test]
    fn corrections_are_proposed_from_every_language() {
        let speller = speller();
        assert_eq!(
            speller.suggest("hla", 5).first().map(String::as_str),
            Some("hola")
        );
        assert!(speller.suggest("wrld", 5).contains(&"world".to_string()));
        assert!(speller.suggest("casaz", 1).len() <= 1);
        assert!(Speller::new().suggest("hla", 5).is_empty());
    }

    #[test]
    fn the_nearest_corrections_come_first() {
        assert_eq!(slips_between("hola", "hola"), 0);
        assert_eq!(slips_between("hla", "hola"), 1);
        assert_eq!(slips_between("holaa", "hola"), 1);
        assert_eq!(slips_between("hila", "hola"), 1);
        // Two neighbours swapped are one slip, not two.
        assert_eq!(slips_between("wrold", "world"), 1);
        assert_eq!(slips_between("tambien", "también"), 1);
        assert_eq!(slips_between("Wrold", "world"), 1);
        assert_eq!(slips_between("", "dos"), 3);
        assert_eq!(slips_between("casa", "mundo"), 5);

        // "wrold" is one slip from the English word and further from
        // anything Spanish, whichever language is asked first.
        const AFF: &str = "SET UTF-8\nTRY aeiouslnrdtcmpw\n";
        let mut speller = Speller::new();
        speller
            .add_dictionary("es_XX", AFF, "3\nrolde\nrol\noro\n")
            .unwrap();
        speller
            .add_dictionary("en_XX", AFF, "3\nWorld\nworld\nwold\n")
            .unwrap();
        let found = speller.suggest("wrold", 9);
        // Of those as near, the ones written like the word come first; the
        // Spanish idea, two slips away, comes last.
        assert_eq!(found, ["world", "wold", "World", "rolde"]);
        let found = speller.suggest("Wrold", 9);
        assert_eq!(found[..2], ["World", "Wold"], "{found:?}");
    }

    #[test]
    fn words_the_user_adds_are_right_and_are_kept() {
        let folder = Folder::new("own");
        let file = folder.0.join("config").join("words.txt");
        let mut speller = speller().with_own_words(file.clone());
        assert!(!speller.check("Omar") && !speller.check("kitty"));
        speller.add_word("Omar").unwrap();
        speller.add_word("kitty").unwrap();
        speller.add_word("kitty").unwrap();
        // In any letter case, since they were added without one in mind.
        assert!(speller.check("Omar") && speller.check("omar") && speller.check("Kitty"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "kitty\nomar\n");
        // Another session reads them back.
        let later = self::speller().with_own_words(file);
        assert!(later.check("Omar") && !later.check("holaa"));
        // Without a file they last as long as the speller.
        let mut loose = self::speller();
        loose.add_word("zzyzx").unwrap();
        assert!(loose.check("zzyzx"));
    }

    #[test]
    fn a_line_is_split_into_the_words_to_check() {
        let split = |text: &str| -> Vec<String> {
            let chars: Vec<char> = text.chars().collect();
            words(&chars)
                .into_iter()
                .map(|range| chars[range].iter().collect())
                .collect()
        };
        assert_eq!(
            split("Hola, mundo: ¿qué tal?"),
            ["Hola", "mundo", "qué", "tal"]
        );
        assert_eq!(split("don't  'quoted' l’eau"), ["don't", "quoted", "l’eau"]);
        assert_eq!(
            split("bien-estar (3D) mp3 año2026"),
            ["bien", "estar", "3D", "mp3", "año2026"]
        );
        assert_eq!(split("fin'"), ["fin"]);
        assert!(split("").is_empty() && split(" .,; ").is_empty());
        // The ranges are positions in the line.
        let chars: Vec<char> = "a bc".chars().collect();
        assert_eq!(words(&chars), [0..1, 2..4]);
    }

    #[test]
    fn dictionaries_are_found_by_language_or_by_name() {
        let folder = Folder::new("find");
        let other = Folder::new("find-other");
        folder.dictionary("es_ES", SPANISH);
        folder.dictionary("es_AR", SPANISH);
        other.dictionary("es_MX", SPANISH);
        other.dictionary("en_GB", ENGLISH);
        fs::write(folder.0.join("fr_FR.dic"), "1\nbonjour\n").unwrap();
        let folders = [folder.0.clone(), other.0.clone()];
        let name = |language: &str| find(language, &folders).map(|(name, _)| name);

        // The preferred one wins, whatever folder it is in.
        assert_eq!(name("es").as_deref(), Some("es_MX"));
        assert_eq!(name("en").as_deref(), Some("en_GB"));
        // An exact name is taken as it is.
        assert_eq!(name("es_AR").as_deref(), Some("es_AR"));
        // A `.dic` without its `.aff` is not a dictionary; nor is one
        // that is not there.
        assert_eq!(name("fr"), None);
        assert_eq!(name("de"), None);
        // The usual languages: with both there, nothing is missing.
        let usual = Speller::load_usual(&folders).unwrap();
        assert_eq!(usual.languages(), ["es_MX", "en_GB"]);
        assert!(usual.missing().is_empty() && usual.missing_packages().is_empty());
        // Which of the usual languages there is something for.
        assert_eq!(installed(&["es", "en", "fr"], &folders), ["es", "en"]);
        assert!(installed(&["es"], &[]).is_empty());
        // With none of the preferred ones, any of the language will do.
        let only = [folder.0.clone()];
        fs::remove_file(folder.0.join("es_ES.dic")).unwrap();
        assert_eq!(
            find("es", &only).map(|(name, _)| name).as_deref(),
            Some("es_AR")
        );
    }

    #[test]
    fn loading_reads_the_files_and_says_what_is_missing() {
        let folder = Folder::new("load");
        folder.dictionary("es_MX", SPANISH);
        let folders = [folder.0.clone()];
        let speller = Speller::load(&["es"], &folders).unwrap();
        assert_eq!(speller.languages(), ["es_MX"]);
        assert!(speller.check("casas") && !speller.check("hello"));

        let error = Speller::load(&["es", "en"], &folders).err().unwrap();
        assert_eq!(
            error,
            "No dictionary for \"en\". Install one, such as hunspell-en_us"
        );
        // Of the usual languages only Spanish is there: it is read, and
        // English is noted as missing, with what would bring it.
        let usual = Speller::load_usual(&folders).unwrap();
        assert_eq!(usual.languages(), ["es_MX"]);
        assert_eq!(usual.missing(), ["en"]);
        assert_eq!(usual.missing_packages(), ["hunspell-en_us"]);
        // With neither there is nothing to check with.
        assert_eq!(
            Speller::load_usual(&[]).err().unwrap(),
            "No spelling dictionaries found. Install hunspell-es_mx and hunspell-en_us"
        );
        // An old dictionary in Latin-1 is read too: byte 0xF1 is ñ.
        fs::write(folder.0.join("es_OLD.aff"), "SET ISO8859-1\n").unwrap();
        fs::write(folder.0.join("es_OLD.dic"), b"1\nni\xf1o\n").unwrap();
        let old = Speller::load(&["es_OLD"], &folders).unwrap();
        assert!(old.check("niño"));
    }

    #[test]
    fn the_system_folders_start_with_dicpath_when_it_is_set() {
        let folders = system_folders();
        assert!(folders.contains(&PathBuf::from("/usr/share/hunspell")));
    }
}
