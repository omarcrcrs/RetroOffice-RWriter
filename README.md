# Retro Writer

**English** · [Español](README.es.md)

A word processor that lives in the terminal. Drive it with the keys of vim, the shortcuts of Word, or the mouse. It writes on a page like a typewriter's and saves `.odt` documents that LibreOffice, Word and Google Docs open.

![A tour: write, format, a formula, an image, save and export](docs/en/demo.gif)

- **Hybrid keyboard.** Ctrl+S, Ctrl+B and Ctrl+Z work as in Word; `hjkl`, `dw`, `:w` and `:q` work as in vim. You do not have to choose.
- **Mouse and ribbon.** A ribbon of buttons like Word's, which the `Space` key also drives.
- **A real page.** Letter size, fixed-width type, 65 columns by 54 lines. What you see is what the PDF gets.
- **Standard documents.** Reads and writes `.odt` and `.fodt`, and exports PDF.
- **Tables, images and formulas.** Formulas are typed as in LaTeX and drawn on the page.
- **Spelling** in Spanish and English at once.
- **One program** for kitty, Ghostty, Konsole and GNOME Terminal: it finds out where it runs and draws images the best way that terminal has.

Retro Writer is the first piece of Retro Office. It is written in Rust.

## Install

### Debian and Ubuntu

Download `rwriter_0.1.0-1_amd64.deb` from the [releases page](https://github.com/omarcrcrs/RetroOffice-RWriter/releases), then:

```
sudo apt install ./rwriter_0.1.0-1_amd64.deb
```

The package was built on Ubuntu 24.04, and needs that or newer (Debian 13 or newer).

### Arch and CachyOS

With the `PKGBUILD` of this repository:

```
git clone https://github.com/omarcrcrs/RetroOffice-RWriter
cd RetroOffice-RWriter/packaging/aur
makepkg -si
```

### Any system, with Rust

Rust 1.85 or newer is needed. If `cargo --version` answers, you have it.

```
cargo install --git https://github.com/omarcrcrs/RetroOffice-RWriter retro-writer --locked
```

Or from a copy of the code:

```
git clone https://github.com/omarcrcrs/RetroOffice-RWriter
cd RetroOffice-RWriter
cargo install --path crates/retro-writer --locked
```

The program lands in `~/.cargo/bin/rwriter`. If the shell says it does not know `rwriter`, that folder is missing from the PATH:

| Shell | Once |
|---|---|
| fish | `fish_add_path ~/.cargo/bin` |
| bash or zsh | add `export PATH="$HOME/.cargo/bin:$PATH"` to `~/.bashrc` or `~/.zshrc` |

### Dictionaries

Spelling uses the dictionaries of the system, the same ones LibreOffice uses:

```
sudo pacman -S hunspell-es_mx hunspell-en_us      # Arch, CachyOS
sudo apt install hunspell-es hunspell-en-us       # Debian, Ubuntu
```

## Start

```
rwriter letter.odt    # opens letter.odt; if it does not exist, saving creates it
rwriter               # an empty document
rwriter --help        # how it is used
rwriter --version     # the version
```

The program has three modes, and the bar at the bottom always says which one it is in and which keys work:

| Mode | For | Enter with | Leave with |
|---|---|---|---|
| **NORMAL** | Moving and giving commands, as in vim | Esc | |
| **INSERT** | Writing. Every Ctrl shortcut still works | `i`, `a`, `o` | Esc |
| **VISUAL** | Selecting | `v`, `V`, or dragging the mouse | Esc |

The least you need to write a letter: `i` to write, Esc when done, `:w` to save, `:pdf` for the PDF and `:q` to quit. If you come from Word you can stay in INSERT mode and use only Ctrl and the mouse.

### Help

`:help` opens the help inside the program, as in vim. `j` and `k` move through it, `:help tables` goes to one part of it, and `q` or `:q` closes it.

![The help, opened with :help](docs/en/help.png)

## In each terminal

There is not a version for each terminal: the same `rwriter` finds out where it runs. Everything is the same in all of them, except how an image looks.

![The same document in kitty, Konsole and GNOME Terminal](docs/en/terminals.gif)

| Terminal | Images |
|---|---|
| kitty (0.28 or newer) | Every pixel |
| Ghostty | Every pixel |
| Konsole (22.04 or newer) | Every pixel |
| GNOME Terminal | Half blocks of color |
| Any other with 24-bit color | Half blocks of color |

Up close, the difference between pixels and half blocks:

![The three terminals side by side, with a close-up of the image](docs/en/terminals.png)

- In the `.odt` and in the PDF the image is always whole. The blocks are only the view on screen.
- `:graphics` says which terminal the program found and how it is drawing.
- `:graphics blocks`, `:graphics kitty`, `:graphics konsole` and `:graphics auto` change it by hand.
- To make it stick: `RWRITER_GRAPHICS=blocks` in the environment (in fish, `set -Ux RWRITER_GRAPHICS blocks`).
- Inside tmux, half blocks are used.
- GNOME Terminal has no way to be handed an image, so blocks are the most it can show.
- On a scaled (HiDPI) screen, Konsole shows images a little softer than kitty and Ghostty do. That is Konsole's doing.
- If letters look spread apart in Konsole, its profile is using a font that is not fixed-width. Noto Sans Mono or JetBrains Mono fixes it.

## Keys

Every action has four doors that do the same thing: a Ctrl shortcut, a letter after `Space`, a `:` command and a button on the ribbon. Bold is Ctrl+B, `Space b`, `:bold` or a click on **B**.

### Word shortcuts, in every mode

| Key | Does | Key | Does |
|---|---|---|---|
| Ctrl+S | Save | Ctrl+B | Bold |
| Ctrl+O | Open | Ctrl+I | Italic |
| Ctrl+P | Export to PDF | Ctrl+U | Underline |
| Ctrl+Q | Quit | Ctrl+L | Align left |
| Ctrl+Z | Undo | Ctrl+E | Center |
| Ctrl+Y | Redo | Ctrl+R | Align right |
| Ctrl+A | Select all | Ctrl+J | Justify |
| Ctrl+C / X / V | Copy / Cut / Paste | F7 | Spelling: correct the marked word |
| Esc | Back to Normal mode | Tab / Shift+Tab | In a table: next / previous cell |

To move, also in every mode: arrows, Home and End, PageUp and PageDown, Ctrl+← and Ctrl+→ by word, Ctrl+↑ and Ctrl+↓ by paragraph. Shift plus any movement selects.

Format applies to what is selected. With nothing selected, to the word under the cursor. While writing, it changes the style of what comes next.

### Normal mode, as in vim

| Group | Keys |
|---|---|
| Move | `h j k l` · `w b e` by word · `0` and `$` in the line · `gg` and `G` in the document · `{` and `}` by paragraph |
| Start writing | `i a` · `I A` · `o O` |
| Select | `v` by characters · `V` by paragraphs |
| Edit | `x` · `d`, `c`, `y` plus a movement (`dw`, `d}`; `dd` deletes the paragraph) · `p P` · `u` undoes, `U` redoes · `.` repeats |
| Formulas | Enter, with the cursor on a formula, opens its text to change it |
| Spelling | `]s` and `[s` jump between marked words · `z=` offers corrections · `zg` adds the word to your own |
| Ribbon | `Space` and the letter of the button |
| Commands | `:` |

`j` and `k` move by the lines of the page, not by paragraphs.

### `Space`: the ribbon from the keyboard

`Space` in Normal mode lights a letter under each button of the ribbon; typing it runs the button.

```
Space ─┬─ z  y        Undo · Redo
       ├─ x  c  v     Cut · Copy · Paste
       ├─ b  i  u     Bold · Italic · Underline
       ├─ l  e  r  j  Left · Center · Right · Justify
       ├─ -  1        Bullets · Numbers
       ├─ f   File ─┬─ o   Open
       │            ├─ s   Save
       │            ├─ a   Save as
       │            ├─ p   To PDF
       │            └─ q   Quit
       └─ n   Insert ─┬─ t   Table
                      ├─ i   Image
                      ├─ m   Math
                      ├─ r   Row
                      ├─ c   Column
                      ├─ d   Del row
                      └─ x   Del column
```

### Mouse

| Gesture | Does |
|---|---|
| Click | Moves the cursor |
| Drag | Selects |
| Double click · triple click | Selects the word · the paragraph |
| Shift + click | Extends the selection to there |
| Right click on a marked word | Opens its corrections |
| Two clicks on the drawing of a formula | Opens its text to change it |
| Click on a button of the ribbon | Runs that command |
| Wheel | Moves the page |

## Commands

They are typed in Normal mode, starting with `:`. When typing the name of a file, Tab completes it; if there are several it shows them and goes through them.

### Files

| Command | Does |
|---|---|
| `:w` · `:w letter.odt` | Save · save under another name |
| `:w!` | Save even if content the program does not understand is lost (see [Files](#files-1)) |
| `:e letter.odt` · `:e!` | Open another document · open it discarding the changes |
| `:pdf` · `:pdf report.pdf` · `:pdf!` | Export to PDF next to the document · under another name · replacing one that exists |
| `:q` · `:q!` · `:wq` | Quit · quit without saving · save and quit |
| `:help` · `:help tables` | Open the help · at the part about tables |

`:save`, `:open`, `:quit`, `:x` and `:h` are other names for `:w`, `:e`, `:q`, `:wq` and `:help`.

### Format

| Command | Does |
|---|---|
| `:bold` · `:italic` · `:underline` | Bold · italic · underline |
| `:left` · `:center` · `:right` · `:justify` | Alignment of the paragraph |
| `:bullets` · `:numbers` | List with bullets · with numbers |

### Tables

| Command | Does |
|---|---|
| `:table 3x4` | A table of 3 columns and 4 rows |
| `:row` · `:row above` · `:row del` | New row below the cursor's · above it · remove the cursor's |
| `:col` · `:col before` · `:col del` | New column after the cursor's · before it · remove the cursor's |

Inside a table, Tab and Shift+Tab go from cell to cell.

### Images

| Command | Does |
|---|---|
| `:image photo.png` | Puts the image in at its natural size. Reads PNG and JPEG |
| `:image photo.png 40` | Puts it in 40 columns wide |
| `:image 30` | With the cursor on the caption of an image: makes it 30 columns wide |
| `:image` · `:image del` | On the caption of an image: says what it is · removes it |
| `:graphics` and its words | How they are drawn on screen (see [In each terminal](#in-each-terminal)) |

The caption of each image is written under it.

### Formulas

| Command or key | Does |
|---|---|
| `:math x = \frac{a}{b}` | Puts the formula in, written as in LaTeX |
| Enter in Normal mode, or two clicks on its drawing | Opens the formula's line with its text. Enter changes it, Esc leaves it |
| `:math! x^3` | Writes this formula in place of the cursor's |
| `:math del` | Removes the cursor's formula |

![Changing a formula: Enter opens it, a mistake is said beside it, and Enter applies it](docs/en/formula.gif)

With the cursor on a formula, the bar at the bottom shows its text. If the formula has a mistake, the line does not close: it says beside it what is wrong. Some to try:

```
:math x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
:math \int_0^\infty e^{-x^2} dx = \frac{\sqrt{\pi}}{2}
:math \sum_{k=1}^{n} k = \frac{n(n+1)}{2}
:math A = \begin{pmatrix} a & b \\ c & d \end{pmatrix}
:math |x| = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}
:math \vec{F} = m \ddot{x}
:math u(t) = K_p e(t) + K_i \int_0^t e(\tau) d\tau + K_d \frac{de(t)}{dt}
```

On the page they are drawn with characters, like this:

```
           ▁▁▁▁▁▁▁▁
    -b ± ╲╱b² - 4ac
x = ───────────────
          2a

                   ╭t            de(t)
u(t) = Kₚe(t) + Kᵢ │ e(τ)dτ + Kᴅ ─────
                   ╯0             dt
```

In the `.odt` they are real formulas, which LibreOffice shows, and in the PDF they are drawn.

### Spelling

| Command or key | Does |
|---|---|
| F7 | Corrections for the marked word; with the list open, goes on to the next |
| `1` to `9`, with the list open | Puts that correction in |
| `a`, with the list open | Adds the word to your own |
| `]s` · `[s` · `z=` · `zg` | Next marked word · previous · corrections · add to your own |
| `:spell` | Turns the marks off, or back on |
| `:spell es` · `:spell en` · `:spell es en` | Chooses the languages |
| `:spell off` · `:nospell` | Turns the marks off |

A word is right if either language has it, so a text that mixes Spanish and English does not fill up with marks.

## Files

| Format | What it is |
|---|---|
| `.odt` | LibreOffice's. It is the one used if no extension is typed |
| `.fodt` | The same document in a single text file, handy for git |
| `.pdf` | Export only. The page as it looks, in Courier |

Retro Writer keeps the text with its bold, italic and underline, the alignment, one-level lists, simple grid tables, PNG and JPEG images and its own formulas. If a document made in another program brings more than that (colors, type sizes, merged cells), the title marks it `[partial]` and `:w` does not save over it, so that nothing is lost: `:w other-name` saves a copy and `:w!` accepts the loss.

## What it does not do yet

- One page size (Letter) and one typeface, fixed-width. No colors or type sizes.
- One-level lists.
- Formulas written in another program are not read yet: a document that has them is marked `[partial]`.
- Ctrl+I is the same as Tab in terminals without kitty's keyboard protocol. There, italic is `:italic` or `Space i`.
- Text does not flow around images: each one sits in a paragraph of its own.

## The project

```
crates/
  retro-core      the document and its changes, with nothing of the screen
  retro-math      formulas: from LaTeX to a drawing, MathML and StarMath
  retro-odf       reading and writing .odt and .fodt
  retro-pdf       writing PDF
  retro-picture   reading images and reducing them to cells
  retro-spell     spelling
  retro-writer    the program: keyboard, mouse and screen (the rwriter command)
packaging/        the PKGBUILD for Arch and how the .deb is made
```

To work on the code:

```
cargo run -- letter.odt                       # build and open
cargo test                                    # the tests
cargo clippy --all-targets -- -D warnings     # the linter
cargo fmt                                     # the formatter
```

More documentation, in Spanish:

- [Full manual](docs/manual.md): all of the above in more detail, and the story of the development step by step.
- [Decisions](docs/01-decisiones.md): what was decided at each step and why.
- [The keyboard](docs/02-teclado.md): how the key map was thought out.

## License

[MIT](LICENSE).
