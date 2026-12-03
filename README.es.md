# Retro Writer

[English](README.md) · **Español**

Un procesador de texto que vive en la terminal. Se maneja con el teclado de vim, con los atajos de Word o con el ratón, escribe sobre una hoja como la de una máquina de escribir y guarda documentos `.odt` que LibreOffice, Word y Google Docs abren.

![Un recorrido: escribir, dar formato, una fórmula, una imagen, guardar y exportar](docs/demo.gif)

- **Teclado híbrido.** Ctrl+S, Ctrl+B y Ctrl+Z funcionan como en Word; `hjkl`, `dw`, `:w` y `:q` funcionan como en vim. No hay que elegir.
- **Ratón y cinta.** Una cinta de botones como la de Word, que también se maneja con la tecla `Space`.
- **Hoja de verdad.** Tamaño carta, letra de ancho fijo, 65 columnas por 54 renglones. Lo que se ve es lo que sale en el PDF.
- **Documentos estándar.** Lee y escribe `.odt` y `.fodt`, y exporta a PDF.
- **Tablas, imágenes y fórmulas.** Las fórmulas se escriben como en LaTeX y se dibujan en la hoja.
- **Ortografía** en español e inglés a la vez.
- **Un solo programa** para kitty, Ghostty, Konsole y GNOME Terminal: reconoce dónde está y dibuja las imágenes de la mejor manera que esa terminal tiene.

Retro Writer es la primera pieza de Retro Office. Está escrito en Rust.

## Instalar

Hace falta Rust 1.85 o posterior. Si `cargo --version` responde, ya está. Si no, en Arch o CachyOS:

```
sudo pacman -S --needed rustup
rustup default stable
```

Con el código descargado:

```
git clone https://github.com/omarcrcrs/RetroOffice-RWriter
cd RetroOffice-RWriter
cargo install --path crates/retro-writer --locked
```

O sin descargarlo a mano:

```
cargo install --git https://github.com/omarcrcrs/RetroOffice-RWriter retro-writer --locked
```

El programa queda en `~/.cargo/bin/rwriter`. Si la consola dice que no conoce `rwriter`, esa carpeta falta en el PATH:

| Consola | Una vez |
|---|---|
| fish | `fish_add_path ~/.cargo/bin` |
| bash o zsh | agregar `export PATH="$HOME/.cargo/bin:$PATH"` a `~/.bashrc` o `~/.zshrc` |

En Debian y Ubuntu también se puede instalar el paquete `.deb` de la página de [versiones](https://github.com/omarcrcrs/RetroOffice-RWriter/releases) con `sudo apt install ./rwriter_0.1.0-1_amd64.deb`, y en Arch y CachyOS, con el `PKGBUILD` de `packaging/aur` (`makepkg -si`). Los detalles están en [`packaging/LEEME.md`](packaging/LEEME.md).

Para que revise la ortografía hacen falta los diccionarios del sistema, los mismos de LibreOffice:

```
sudo pacman -S hunspell-es_mx hunspell-en_us      # Arch, CachyOS
sudo apt install hunspell-es hunspell-en-us       # Debian, Ubuntu
```

## Empezar

```
rwriter carta.odt     # abre carta.odt; si no existe, se crea al guardar
rwriter               # documento vacío
rwriter --help        # cómo se usa
rwriter --version     # la versión
```

El programa tiene tres modos, y la barra de abajo dice siempre en cuál está y qué teclas sirven:

| Modo | Para qué | Se entra con | Se sale con |
|---|---|---|---|
| **NORMAL** | Moverse y dar órdenes, como en vim | Esc | |
| **INSERT** | Escribir. Todos los atajos con Ctrl siguen sirviendo | `i`, `a`, `o` | Esc |
| **VISUAL** | Seleccionar | `v`, `V`, o arrastrar el ratón | Esc |

`:help` abre la ayuda dentro del programa, como en vim: `j` y `k` la recorren, `:help tables` va a una parte, y `q` o `:q` la cierran.

Lo mínimo para escribir una carta: `i` para escribir, Esc al terminar, `:w` para guardar, `:pdf` para el PDF y `:q` para salir. Quien viene de Word puede quedarse en modo INSERT y usar solo Ctrl y el ratón.

## En cada terminal

No hay una versión para cada terminal: el mismo `rwriter` reconoce dónde corre. Todo es igual en todas, salvo cómo se ve una imagen.

![El mismo documento en kitty, Konsole y GNOME Terminal](docs/terminales.gif)

| Terminal | Las imágenes |
|---|---|
| kitty (0.28 o posterior) | Con todos sus píxeles |
| Ghostty | Con todos sus píxeles |
| Konsole (22.04 o posterior) | Con todos sus píxeles |
| GNOME Terminal | Con medios bloques de color |
| Cualquier otra con color de 24 bits | Con medios bloques de color |

De cerca, la diferencia entre píxeles y medios bloques:

![Las tres terminales lado a lado, con un acercamiento a la imagen](docs/terminales.png)

- En el `.odt` y en el PDF la imagen va siempre completa. Los bloques son solo la vista en pantalla.
- `:graphics` dice qué terminal reconoció el programa y cómo está dibujando.
- `:graphics blocks`, `:graphics kitty`, `:graphics konsole` y `:graphics auto` lo cambian a mano.
- Para dejarlo fijo: `RWRITER_GRAPHICS=blocks` en el entorno (en fish, `set -Ux RWRITER_GRAPHICS blocks`).
- Dentro de tmux se usan medios bloques.
- GNOME Terminal no tiene manera de recibir una imagen, así que los bloques son lo más que se puede.
- En una pantalla con escala, Konsole muestra las imágenes algo más suaves que kitty y Ghostty. Es cosa de Konsole.
- Si en Konsole las letras salen muy separadas, su perfil usa una fuente que no es de ancho fijo. Con Noto Sans Mono o JetBrains Mono se arregla.

## Teclas

Cada acción tiene cuatro puertas que hacen lo mismo: un atajo con Ctrl, una letra tras `Space`, un comando con `:` y un botón de la cinta. La negrita es Ctrl+B, `Space b`, `:bold` o un clic en **B**.

### Atajos de Word, en cualquier modo

| Tecla | Hace | Tecla | Hace |
|---|---|---|---|
| Ctrl+S | Guardar | Ctrl+B | Negrita |
| Ctrl+O | Abrir | Ctrl+I | Cursiva |
| Ctrl+P | Exportar a PDF | Ctrl+U | Subrayado |
| Ctrl+Q | Salir | Ctrl+L | Alinear a la izquierda |
| Ctrl+Z | Deshacer | Ctrl+E | Centrar |
| Ctrl+Y | Rehacer | Ctrl+R | Alinear a la derecha |
| Ctrl+A | Seleccionar todo | Ctrl+J | Justificar |
| Ctrl+C / X / V | Copiar / Cortar / Pegar | F7 | Ortografía: corregir la palabra marcada |
| Esc | Volver a modo Normal | Tab / Shift+Tab | En una tabla: celda siguiente / anterior |

Para moverse, también en cualquier modo: flechas, Inicio y Fin, RePág y AvPág, Ctrl+← y Ctrl+→ por palabra, Ctrl+↑ y Ctrl+↓ por párrafo. Shift más cualquier movimiento selecciona.

El formato se aplica a lo seleccionado. Sin selección, a la palabra bajo el cursor. Al escribir, cambia el estilo de lo que sigue.

### Modo Normal, como vim

| Grupo | Teclas |
|---|---|
| Moverse | `h j k l` · `w b e` por palabra · `0` y `$` en la línea · `gg` y `G` en el documento · `{` y `}` por párrafo |
| Empezar a escribir | `i a` · `I A` · `o O` |
| Seleccionar | `v` por caracteres · `V` por párrafos |
| Editar | `x` · `d`, `c`, `y` más un movimiento (`dw`, `d}`; `dd` borra el párrafo) · `p P` · `u` deshace, `U` rehace · `.` repite |
| Fórmulas | Enter, con el cursor en una fórmula, abre su texto para cambiarlo |
| Ortografía | `]s` y `[s` saltan entre palabras marcadas · `z=` propone correcciones · `zg` agrega la palabra a las propias |
| Cinta | `Space` y la letra del botón |
| Comandos | `:` |

`j` y `k` se mueven por los renglones de la hoja, no por párrafos.

### `Space`: la cinta desde el teclado

`Space` en modo Normal enciende una letra bajo cada botón de la cinta; teclearla lo ejecuta.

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

### Ratón

| Gesto | Hace |
|---|---|
| Clic | Mueve el cursor |
| Arrastrar | Selecciona |
| Doble clic · triple clic | Selecciona la palabra · el párrafo |
| Shift + clic | Extiende la selección hasta ahí |
| Clic derecho en una palabra marcada | Abre sus correcciones |
| Dos clics en el dibujo de una fórmula | Abre su texto para cambiarlo |
| Clic en un botón de la cinta | Ejecuta ese comando |
| Rueda | Mueve la hoja |

## Comandos

Se escriben en modo Normal, empezando con `:`. Al teclear el nombre de un archivo, Tab lo completa; si hay varios los muestra y los recorre.

### Archivos

| Comando | Hace |
|---|---|
| `:w` · `:w carta.odt` | Guardar · guardar con otro nombre |
| `:w!` | Guardar aunque se pierda contenido que el programa no entiende (ver [Archivos](#archivos-1)) |
| `:e carta.odt` · `:e!` | Abrir otro documento · abrirlo descartando los cambios |
| `:pdf` · `:pdf informe.pdf` · `:pdf!` | Exportar a PDF junto al documento · con otro nombre · reemplazando uno que ya existe |
| `:q` · `:q!` · `:wq` | Salir · salir sin guardar · guardar y salir |

`:save`, `:open`, `:quit` y `:x` son otros nombres de `:w`, `:e`, `:q` y `:wq`.

### Formato

| Comando | Hace |
|---|---|
| `:bold` · `:italic` · `:underline` | Negrita · cursiva · subrayado |
| `:left` · `:center` · `:right` · `:justify` | Alineación del párrafo |
| `:bullets` · `:numbers` | Lista con viñetas · con números |

### Tablas

| Comando | Hace |
|---|---|
| `:table 3x4` | Tabla de 3 columnas y 4 filas |
| `:row` · `:row above` · `:row del` | Fila nueva debajo de la del cursor · encima · quitar la del cursor |
| `:col` · `:col before` · `:col del` | Columna nueva después de la del cursor · antes · quitar la del cursor |

Dentro de una tabla, Tab y Shift+Tab pasan de celda en celda.

### Imágenes

| Comando | Hace |
|---|---|
| `:image foto.png` | Pone la imagen a su tamaño natural. Lee PNG y JPEG |
| `:image foto.png 40` | La pone de 40 columnas de ancho |
| `:image 30` | Con el cursor en el pie de una imagen: le da 30 columnas de ancho |
| `:image` · `:image del` | En el pie de una imagen: dice qué es · la quita |
| `:graphics` y sus palabras | Cómo se dibujan en pantalla (ver [En cada terminal](#en-cada-terminal)) |

Debajo de cada imagen se escribe su pie.

### Fórmulas

| Comando o tecla | Hace |
|---|---|
| `:math x = \frac{a}{b}` | Pone la fórmula, escrita como en LaTeX |
| Enter en modo Normal, o dos clics en su dibujo | Abre la línea de la fórmula con su texto. Enter la cambia, Esc la deja |
| `:math! x^3` | Escribe esta fórmula en lugar de la del cursor |
| `:math del` | Quita la fórmula del cursor |

![Cambiar una fórmula: Enter la abre, un error se dice al lado, y Enter la aplica](docs/formula.gif)

Con el cursor en una fórmula, la barra de abajo muestra su texto. Si la fórmula tiene un error, la línea no se cierra: dice al lado qué está mal. Algunas para probar:

```
:math x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
:math \int_0^\infty e^{-x^2} dx = \frac{\sqrt{\pi}}{2}
:math \sum_{k=1}^{n} k = \frac{n(n+1)}{2}
:math A = \begin{pmatrix} a & b \\ c & d \end{pmatrix}
:math |x| = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}
:math \vec{F} = m \ddot{x}
:math u(t) = K_p e(t) + K_i \int_0^t e(\tau) d\tau + K_d \frac{de(t)}{dt}
```

En la hoja se dibujan con caracteres, así:

```
           ▁▁▁▁▁▁▁▁
    -b ± ╲╱b² - 4ac
x = ───────────────
          2a

                   ╭t            de(t)
u(t) = Kₚe(t) + Kᵢ │ e(τ)dτ + Kᴅ ─────
                   ╯0             dt
```

En el `.odt` van como fórmulas de verdad, que LibreOffice muestra, y en el PDF van dibujadas.

### Ortografía

| Comando o tecla | Hace |
|---|---|
| F7 | Correcciones de la palabra marcada, y con la lista abierta pasa a la siguiente |
| `1` a `9`, con la lista abierta | Pone esa corrección |
| `a`, con la lista abierta | Agrega la palabra a las propias |
| `]s` · `[s` · `z=` · `zg` | Siguiente marcada · anterior · correcciones · agregar a las propias |
| `:spell` | Apaga las marcas, o las vuelve a encender |
| `:spell es` · `:spell en` · `:spell es en` | Elige los idiomas |
| `:spell off` · `:nospell` | Apaga las marcas |

Una palabra está bien si cualquiera de los dos idiomas la tiene, así que un texto que mezcla español e inglés no se llena de marcas.

## Archivos

| Formato | Qué es |
|---|---|
| `.odt` | El de LibreOffice. Es el que se usa si no se teclea extensión |
| `.fodt` | El mismo documento en un solo archivo de texto, cómodo para git |
| `.pdf` | Solo se exporta. Sale la hoja tal como se ve, con letra Courier |

Retro Writer conserva el texto con sus negritas, cursivas y subrayados, la alineación, las listas de un nivel, las tablas de cuadrícula simple, las imágenes PNG y JPEG y sus propias fórmulas. Si un documento hecho en otro programa trae algo más (colores, tamaños de letra, celdas combinadas), el título lo marca con `[partial]` y `:w` no guarda encima, para no perderlo: `:w otro-nombre` guarda una copia y `:w!` acepta la pérdida.

## Lo que todavía no hace

- Un solo tamaño de hoja (carta) y una sola letra, de ancho fijo. No hay colores ni tamaños de letra.
- Listas de un solo nivel.
- Las fórmulas escritas en otro programa todavía no se leen: el documento que las trae se marca `[partial]`.
- Ctrl+I es lo mismo que Tab en las terminales sin el protocolo de teclado de kitty. Ahí la cursiva se da con `:italic` o `Space i`.
- El texto no rodea a las imágenes: cada una va en su propio párrafo.

## El proyecto

```
crates/
  retro-core      el documento y sus cambios, sin nada de pantalla
  retro-math      las fórmulas: de LaTeX a dibujo, MathML y StarMath
  retro-odf       leer y escribir .odt y .fodt
  retro-pdf       escribir PDF
  retro-picture   leer imágenes y reducirlas a celdas
  retro-spell     ortografía
  retro-writer    el programa: teclado, ratón y pantalla (el comando rwriter)
```

Para trabajar en el código:

```
cargo run -- carta.odt                        # compilar y abrir
cargo test                                    # las pruebas
cargo clippy --all-targets -- -D warnings     # el revisor
cargo fmt                                     # el formato
```

Más documentación, en español:

- [Manual completo](docs/manual.md): todo lo anterior con más detalle, y la historia del desarrollo paso por paso.
- [Decisiones](docs/01-decisiones.md): qué se decidió en cada paso y por qué.
- [El teclado](docs/02-teclado.md): cómo se pensó el mapa de teclas.

## Licencia

[MIT](LICENSE).
