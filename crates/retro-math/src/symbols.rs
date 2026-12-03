//! The names LaTeX gives to characters: `\alpha` is α, `\leq` is ≤.
//!
//! These are tables and nothing else. To teach the program a new name,
//! add a line to the one it belongs in.

/// The character a name stands for: a Greek letter, a sign, an arrow.
pub(crate) fn symbol(name: &str) -> Option<char> {
    Some(match name {
        // Greek letters, small.
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" | "varepsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "vartheta" => 'ϑ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "pi" => 'π',
        "rho" => 'ρ',
        "sigma" => 'σ',
        "varsigma" => 'ς',
        "tau" => 'τ',
        "upsilon" => 'υ',
        "phi" | "varphi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        // Greek letters, capital. (The ones that look like Latin
        // letters have no name in LaTeX: they are typed as A, B, E...)
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Theta" => 'Θ',
        "Lambda" => 'Λ',
        "Xi" => 'Ξ',
        "Pi" => 'Π',
        "Sigma" => 'Σ',
        "Upsilon" => 'Υ',
        "Phi" => 'Φ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
        // Signs between two things.
        "cdot" => '·',
        "times" => '×',
        "div" => '÷',
        "pm" => '±',
        "mp" => '∓',
        "circ" => '∘',
        "ast" => '∗',
        "oplus" => '⊕',
        "otimes" => '⊗',
        "cup" => '∪',
        "cap" => '∩',
        "land" | "wedge" => '∧',
        "lor" | "vee" => '∨',
        // Signs that compare.
        "leq" | "le" => '≤',
        "geq" | "ge" => '≥',
        "neq" | "ne" => '≠',
        "approx" => '≈',
        "equiv" => '≡',
        "sim" => '∼',
        "simeq" => '≃',
        "cong" => '≅',
        "propto" => '∝',
        "ll" => '≪',
        "gg" => '≫',
        "in" => '∈',
        "notin" => '∉',
        "ni" => '∋',
        "subset" => '⊂',
        "subseteq" => '⊆',
        "supset" => '⊃',
        "supseteq" => '⊇',
        "perp" => '⊥',
        "parallel" => '∥',
        "mid" => '∣',
        // Arrows.
        "to" | "rightarrow" => '→',
        "gets" | "leftarrow" => '←',
        "leftrightarrow" => '↔',
        "Rightarrow" | "implies" => '⇒',
        "Leftarrow" => '⇐',
        "Leftrightarrow" | "iff" => '⇔',
        "uparrow" => '↑',
        "downarrow" => '↓',
        "mapsto" => '↦',
        // Everything else.
        "infty" => '∞',
        "partial" => '∂',
        "nabla" => '∇',
        "forall" => '∀',
        "exists" => '∃',
        "neg" | "lnot" => '¬',
        "emptyset" | "varnothing" => '∅',
        "angle" => '∠',
        "triangle" => '△',
        "bullet" => '•',
        "star" => '⋆',
        "ldots" | "dots" => '…',
        "cdots" => '⋯',
        "vdots" => '⋮',
        "ddots" => '⋱',
        "prime" => '′',
        "degree" => '°',
        "hbar" => 'ℏ',
        "ell" => 'ℓ',
        "Re" => 'ℜ',
        "Im" => 'ℑ',
        "aleph" => 'ℵ',
        "langle" => '⟨',
        "rangle" => '⟩',
        "lfloor" => '⌊',
        "rfloor" => '⌋',
        "lceil" => '⌈',
        "rceil" => '⌉',
        "lbrace" => '{',
        "rbrace" => '}',
        "lbrack" => '[',
        "rbrack" => ']',
        "vert" => '|',
        "Vert" => '‖',
        "backslash" => '\\',
        _ => return None,
    })
}

/// Whether a name is a function written in upright letters, such as
/// `\sin`. `Some(true)` for the ones that take what is written under
/// them, such as `\lim`.
pub(crate) fn function(name: &str) -> Option<bool> {
    match name {
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh"
        | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "dim" | "ker" | "deg"
        | "arg" | "hom" => Some(false),
        "lim" | "max" | "min" | "sup" | "inf" | "limsup" | "liminf" | "det" | "gcd" | "Pr" => {
            Some(true)
        }
        _ => None,
    }
}

/// The sign of a large operator, such as `\sum`: what is written with
/// `_` and `^` goes under and over it.
pub(crate) fn large(name: &str) -> Option<char> {
    Some(match name {
        "sum" => '∑',
        "prod" => '∏',
        "coprod" => '∐',
        "int" => '∫',
        "iint" => '∬',
        "iiint" => '∭',
        "oint" => '∮',
        "bigcup" => '⋃',
        "bigcap" => '⋂',
        _ => return None,
    })
}

/// The "blackboard" letter of `\mathbb{R}`: the sets of numbers.
pub(crate) fn blackboard(letter: char) -> Option<char> {
    Some(match letter {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        _ => return None,
    })
}

/// How a character behaves among its neighbors, which decides the blank
/// cells around it: `a+b=c` is drawn `a + b = c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// A letter, a digit, or anything else that stands by itself.
    Ordinary,
    /// A function or a large operator: `sin`, `lim`, ∑.
    Operator,
    /// A sign between two things: + × ·
    Binary,
    /// A sign with nothing before it, which belongs to what follows:
    /// the `-` of `-b`. No character is one by itself: a sign becomes
    /// one by where it is.
    Sign,
    /// A sign that compares or points: = ≤ →
    Relation,
    /// An opening bracket.
    Open,
    /// A closing bracket.
    Close,
    /// A comma or a semicolon.
    Punctuation,
    /// Blank cells asked for by name, such as `\quad`: nothing is added
    /// next to them.
    Space,
}

/// The class of a character.
pub(crate) fn class_of(character: char) -> Class {
    match character {
        '+' | '-' | '±' | '∓' | '×' | '÷' | '·' | '∘' | '∗' | '⊕' | '⊗' | '∪' | '∩' | '∧' | '∨' => {
            Class::Binary
        }
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '≃' | '≅' | '∝' | '≪' | '≫' | '∈'
        | '∉' | '∋' | '⊂' | '⊆' | '⊃' | '⊇' | '⊥' | '∥' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔'
        | '↦' | ':' | '∣' => Class::Relation,
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Class::Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' => Class::Close,
        ',' | ';' => Class::Punctuation,
        _ => Class::Ordinary,
    }
}

/// Where a small character goes: higher than the line, or lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Small {
    Raised,
    Lowered,
}

/// The characters that have a small raised form of their own in Unicode,
/// each with that form: `2` and `²`. They are what lets `x²` be written
/// in one cell after the `x`, on the same row.
///
/// Not every character has one: there is no small raised `q`, and of the
/// capitals only these. (The ring that stands for degrees is the raised
/// form of the little circle of `\circ`.)
const RAISED: &[(char, char)] = &[
    ('0', '⁰'),
    ('1', '¹'),
    ('2', '²'),
    ('3', '³'),
    ('4', '⁴'),
    ('5', '⁵'),
    ('6', '⁶'),
    ('7', '⁷'),
    ('8', '⁸'),
    ('9', '⁹'),
    ('+', '⁺'),
    ('-', '⁻'),
    ('=', '⁼'),
    ('(', '⁽'),
    (')', '⁾'),
    ('a', 'ᵃ'),
    ('b', 'ᵇ'),
    ('c', 'ᶜ'),
    ('d', 'ᵈ'),
    ('e', 'ᵉ'),
    ('f', 'ᶠ'),
    ('g', 'ᵍ'),
    ('h', 'ʰ'),
    ('i', 'ⁱ'),
    ('j', 'ʲ'),
    ('k', 'ᵏ'),
    ('l', 'ˡ'),
    ('m', 'ᵐ'),
    ('n', 'ⁿ'),
    ('o', 'ᵒ'),
    ('p', 'ᵖ'),
    ('r', 'ʳ'),
    ('s', 'ˢ'),
    ('t', 'ᵗ'),
    ('u', 'ᵘ'),
    ('v', 'ᵛ'),
    ('w', 'ʷ'),
    ('x', 'ˣ'),
    ('y', 'ʸ'),
    ('z', 'ᶻ'),
    ('A', 'ᴬ'),
    ('B', 'ᴮ'),
    ('D', 'ᴰ'),
    ('E', 'ᴱ'),
    ('G', 'ᴳ'),
    ('H', 'ᴴ'),
    ('I', 'ᴵ'),
    ('J', 'ᴶ'),
    ('K', 'ᴷ'),
    ('L', 'ᴸ'),
    ('M', 'ᴹ'),
    ('N', 'ᴺ'),
    ('O', 'ᴼ'),
    ('P', 'ᴾ'),
    ('R', 'ᴿ'),
    ('T', 'ᵀ'),
    ('U', 'ᵁ'),
    ('V', 'ⱽ'),
    ('W', 'ᵂ'),
    ('β', 'ᵝ'),
    ('γ', 'ᵞ'),
    ('δ', 'ᵟ'),
    ('θ', 'ᶿ'),
    ('φ', 'ᵠ'),
    ('χ', 'ᵡ'),
    ('∘', '°'),
    ('′', '′'),
];

/// The characters that have a small lowered form, each with it: `n` and
/// `ₙ`. Fewer than the raised ones: of the letters, only these. (A comma
/// is low on the line as it is.)
const LOWERED: &[(char, char)] = &[
    ('0', '₀'),
    ('1', '₁'),
    ('2', '₂'),
    ('3', '₃'),
    ('4', '₄'),
    ('5', '₅'),
    ('6', '₆'),
    ('7', '₇'),
    ('8', '₈'),
    ('9', '₉'),
    ('+', '₊'),
    ('-', '₋'),
    ('=', '₌'),
    ('(', '₍'),
    (')', '₎'),
    ('a', 'ₐ'),
    ('e', 'ₑ'),
    ('h', 'ₕ'),
    ('i', 'ᵢ'),
    ('j', 'ⱼ'),
    ('k', 'ₖ'),
    ('l', 'ₗ'),
    ('m', 'ₘ'),
    ('n', 'ₙ'),
    ('o', 'ₒ'),
    ('p', 'ₚ'),
    ('r', 'ᵣ'),
    ('s', 'ₛ'),
    ('t', 'ₜ'),
    ('u', 'ᵤ'),
    ('v', 'ᵥ'),
    ('x', 'ₓ'),
    ('β', 'ᵦ'),
    ('γ', 'ᵧ'),
    ('ρ', 'ᵨ'),
    ('φ', 'ᵩ'),
    ('χ', 'ᵪ'),
    (',', ','),
];

/// The small capitals: a small letter for each letter of the alphabet,
/// capital or not. They are what a lowered letter is written with when it
/// has no small lowered form: there is no small lowered `d`, so the `d` of
/// `K_d` is `ᴅ`. (There is no small capital `x`: the small lowered one
/// stands for it.)
const SMALL_CAPITALS: &[(char, char)] = &[
    ('A', 'ᴀ'),
    ('B', 'ʙ'),
    ('C', 'ᴄ'),
    ('D', 'ᴅ'),
    ('E', 'ᴇ'),
    ('F', 'ꜰ'),
    ('G', 'ɢ'),
    ('H', 'ʜ'),
    ('I', 'ɪ'),
    ('J', 'ᴊ'),
    ('K', 'ᴋ'),
    ('L', 'ʟ'),
    ('M', 'ᴍ'),
    ('N', 'ɴ'),
    ('O', 'ᴏ'),
    ('P', 'ᴘ'),
    ('Q', 'ꞯ'),
    ('R', 'ʀ'),
    ('S', 'ꜱ'),
    ('T', 'ᴛ'),
    ('U', 'ᴜ'),
    ('V', 'ᴠ'),
    ('W', 'ᴡ'),
    ('X', 'ₓ'),
    ('Y', 'ʏ'),
    ('Z', 'ᴢ'),
];

/// A letter or a digit as it is written in a lowered name that has no
/// small lowered letters: the small capital of the letter, and the small
/// lowered digit.
pub(crate) fn small_capital(character: char) -> Option<char> {
    if character.is_ascii_digit() {
        return small(character, Small::Lowered);
    }
    let capital = character.to_ascii_uppercase();
    SMALL_CAPITALS
        .iter()
        .find(|(full, _)| *full == capital)
        .map(|&(_, small)| small)
}

/// The small form of a character for that place, if it has one.
pub(crate) fn small(character: char, place: Small) -> Option<char> {
    let table = match place {
        Small::Raised => RAISED,
        Small::Lowered => LOWERED,
    };
    table
        .iter()
        .find(|(full, _)| *full == character)
        .map(|&(_, small)| small)
}

/// The character a small one is the small form of, and where it goes.
/// This is for who has to draw a small character without a font that has
/// it: the full one, smaller, a little up or down.
pub fn small_of(character: char) -> Option<(char, Small)> {
    // The ring of degrees and the prime are characters of their own.
    let find = |table: &[(char, char)], place| {
        table
            .iter()
            .find(|(full, small)| *small == character && small != full && *small != '°')
            .map(|&(full, _)| (full, place))
    };
    find(RAISED, Small::Raised)
        .or_else(|| find(LOWERED, Small::Lowered))
        .or_else(|| find(SMALL_CAPITALS, Small::Lowered))
}
