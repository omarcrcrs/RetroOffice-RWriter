# Retro Office: manual completo

> Este es el manual largo y el diario del desarrollo, paso por paso. La página de entrada, con la instalación y la lista de comandos, es el [README](../README.md).

Suite de oficina para la terminal. La primera pieza es **Retro Writer**: un procesador de texto al estilo de Writer o Word que corre en la consola, con un teclado híbrido entre Word y vim, y ratón.

## Estado

**Hito 1 ("hola, hoja") terminado.** Se escribe sobre una hoja Carta con regla, el texto se ajusta a los márgenes y continúa en hojas nuevas, y se guarda en un archivo `.fodt` que LibreOffice abre con los mismos saltos de línea y de página.

**Hito 2 en curso: lo básico de un procesador de texto.** Ya abre archivos `.fodt`, los propios y los que LibreOffice vuelve a guardar; tiene deshacer y rehacer; se puede seleccionar con el teclado o el ratón, copiar, cortar y pegar; hay negritas, cursiva y subrayado; los párrafos se alinean a la izquierda, al centro, a la derecha o justificados; y hay listas con viñetas y numeradas. Tiene los comandos de vim para párrafos enteros (`V`, `dd`, `yy`) y los operadores con movimiento (`dw`, `c$`, `yj`), y copia y pega con el portapapeles del sistema en los dos sentidos. Revisa la ortografía en español y en inglés a la vez: subraya en rojo lo que no conoce y propone correcciones. Guarda y abre `.odt`, el formato de LibreOffice que también abren Word y Google Docs, y exporta a PDF. LibreOffice ve todo eso igual. Arriba está la cinta de herramientas, con las pestañas File y Home: se usa con el ratón, o con `Space` desde el teclado, y muestra la tecla de cada botón.

**Hito 3 empezado: insertar.** Lo primero son las **tablas**: se insertan con `:table 3x4` o desde la pestaña Insert, se llenan pasando de celda en celda con Tab, y se guardan en el `.odt` como tablas de verdad, que LibreOffice dibuja en el mismo lugar. Las columnas y las filas se agregan y se quitan con `:col` y `:row`, o con los botones de la pestaña Insert. Después, las **imágenes**: `:image foto.png` pone una fotografía o un dibujo en la hoja, con su pie, y se ve en la terminal: en kitty, en Ghostty y en Konsole con todos sus píxeles, entregada a la terminal con su protocolo gráfico, y en las demás (GNOME Terminal entre ellas) dibujada con medios bloques de color, como hace `catimg`. El `.odt` y el PDF llevan la imagen con todos sus píxeles, en el mismo lugar donde LibreOffice la dibuja. Lo último son las **fórmulas**: `:math` seguido de la fórmula, escrita como en LaTeX, la dibuja en la hoja con caracteres, en cualquier terminal. El `.odt` la guarda como una fórmula de verdad, que LibreOffice compone con su tipografía y que vuelve tal cual aunque el archivo se haya guardado allí; el PDF la lleva dibujada como en la hoja. Y en la línea de comandos, **Tab completa el nombre del archivo** que se está escribiendo.

![Las mismas fórmulas en la terminal, en LibreOffice y en el PDF](paso-3-8.png)

*Las mismas fórmulas tres veces: en Retro Writer (un kitty de verdad), en LibreOffice al abrir el `.odt`, y en el PDF de `:pdf`.*

![La misma hoja dibujada con medios bloques y con el protocolo gráfico de kitty](paso-3-6.png)

*Las dos maneras de dibujar una imagen, en un kitty de verdad: a la izquierda con medios bloques, a la derecha con sus píxeles.*

![Una imagen con su pie en la hoja](paso-3-4.png)

![Una tabla en la hoja](paso-3-1.png)

El mismo archivo abierto por LibreOffice:

![La tabla en LibreOffice](paso-3-1-libreoffice.png)

![La cinta de herramientas sobre la hoja](paso-2-7.png)

Con `Space`, cada botón muestra la letra que lo pulsa:

![La cinta después de pulsar Space](paso-2-8.png)

El mismo documento exportado a PDF con `:pdf`:

![El PDF exportado](paso-2-10-pdf.png)

El corrector ortográfico, con la lista de correcciones que abre F7:

![Palabras marcadas y la lista de correcciones](paso-2-14.png)

Un archivo con listas guardado por Retro Writer, tal como lo dibuja LibreOffice:

![Listas en LibreOffice](paso-2-6-libreoffice.png)

Un archivo guardado por Retro Writer, abierto por LibreOffice:

![El archivo en LibreOffice](hito-1-libreoffice.png)

*Imágenes generadas durante las pruebas, en un terminal simulado y con LibreOffice 24.2. Las fórmulas y la comparación de arriba son capturas de kitty 0.32.*

![Las mismas fórmulas antes y después del paso 3.10](paso-3-10.png)

*Fórmulas escritas con `:math`, de cerca: como salían en el paso 3.7 y como salen ahora.*

## Cómo correrlo

Hace falta Rust. Si `cargo --version` responde, ya está instalado. Si no:

```
sudo pacman -S --needed rustup
rustup default stable
```

Desde esta carpeta:

```
cargo run                    # compila y abre Retro Writer con un documento vacío
cargo run -- carta.odt       # lo abre con un archivo
cargo test                   # corre las pruebas
```

**Instalar el comando `rwriter`**, para abrir un documento desde cualquier carpeta:

```
cargo install --path crates/retro-writer --locked
```

Después basta:

```
rwriter carta.odt            # abre carta.odt; si no existe, lo crea al guardar
rwriter                      # empieza un documento vacío
```

- El programa queda en `~/.cargo/bin`, que debe estar en el PATH. Si la consola dice que no conoce `rwriter`, en fish se agrega una vez con `fish_add_path ~/.cargo/bin`.
- Después de cambiar el código (o de recibir un paso nuevo), el mismo `cargo install` lo actualiza.
- `rwriter --help` dice cómo se usa, y `rwriter --version`, la versión.
- Hasta el paso 3.12 el comando se llamaba `retrowriter`. Si lo habías instalado, ese programa viejo sigue en su lugar: se borra con `rm ~/.cargo/bin/retrowriter`.

**Un solo programa para todas las terminales.** No hay una versión para cada una: al arrancar, `rwriter` mira en qué terminal está y dibuja las imágenes de la mejor manera que esa terminal tiene. Todo lo demás (teclado, ratón, colores, fórmulas) es igual en todas.

| Terminal | Las imágenes | Probado |
|---|---|---|
| kitty (0.28 o posterior) | Con todos sus píxeles | En kitty de verdad, por mí y por Omar |
| Ghostty | Con todos sus píxeles, igual que kitty | Lo probó Omar en su Ghostty |
| Konsole (22.04 o posterior) | Con todos sus píxeles, entregados de otra manera | En Konsole 23.08 de verdad |
| GNOME Terminal | Con medios bloques | En GNOME Terminal 3.52 de verdad |
| Cualquier otra | Con medios bloques | Hace falta color de 24 bits |

![Una imagen en Konsole: entera, al mover la hoja y con un menú encima](paso-3-14.png)

Los detalles, y cómo cambiar la elección a mano, están en [Imágenes](#imágenes), en la parte "En pantalla".

Para que revise la ortografía hacen falta los diccionarios del sistema, uno por idioma:

```
sudo pacman -S hunspell-es_mx hunspell-en_us
```

Sin ellos el programa funciona igual, sin marcar nada. Los detalles están en [Ortografía](#ortografía).

La primera compilación descarga las librerías que usa el programa, así que necesita internet, y tarda alrededor de un minuto. Las que leen los diccionarios y las imágenes se compilan optimizadas, para que abrir el programa y poner una foto sea inmediato también con `cargo run`. Si `cargo` avisa de que hace falta una versión más nueva de Rust (1.89 o posterior), se actualiza con `rustup update`.

## Cómo se usa

El programa abre en modo **Normal**, donde las teclas son comandos. Para escribir se pasa a modo **Insert**. Al seleccionar desde modo Normal se entra a modo **Visual**.

### La cinta

Arriba de la regla está la cinta: los botones de la pestaña abierta y, debajo de cada uno, la tecla que hace lo mismo (`^B` es Ctrl+B). Todo lo que hay en la cinta se puede hacer también con el teclado.

| Pestaña | Botones |
|---|---|
| **HOME** | Undo, Redo · Cut, Copy, Paste · Bold, Italic, Underline · Left, Center, Right, Justify · Bullets, Numbers |
| **FILE** | Open, Save, Save as · To PDF · Quit |
| **INSERT** | Table, Image, Math · Row, Column · Del row, Del column |

- Un clic en el nombre de una pestaña la abre. Un clic en un botón, o en la tecla dibujada debajo, hace lo mismo que la tecla.
- Un botón **encendido** (en azul vivo) dice que eso está activo donde está el cursor: la negrita de la palabra, la alineación del párrafo, la lista. Sobre una selección se enciende solo si toda la selección lo tiene. Un clic en un botón encendido lo apaga.
- Un botón **atenuado** no tiene sobre qué actuar en ese momento: Undo sin nada que deshacer, Cut y Copy sin selección, Row y Column fuera de una tabla. Si se le da clic, la barra de estado dice por qué.
- Save as y Open abren la línea de comandos con `:w ` o `:e ` ya escrito, para teclear el nombre. Table la abre con `:table `, para teclear el tamaño; Image con `:image `, para teclear el archivo; y Math abre la línea de la fórmula, para teclearla.
- En una ventana de menos de 108 columnas los rótulos se acortan (B, I, U, Ctr, Just, •, 1.); en 80 columnas cabe todo. Con menos de 16 renglones la cinta se oculta para dejarle el espacio a la hoja, y las teclas siguen funcionando igual.

**Desde el teclado: `Space`.** En modo Normal o Visual, `Space` enciende una letra debajo de cada botón, y teclear la letra lo pulsa.

| Teclas | Hace |
|---|---|
| `Space` y `b` · `i` · `u` | Negrita · cursiva · subrayado |
| `Space` y `l` · `e` · `r` · `j` | Izquierda · centro · derecha · justificado |
| `Space` y `-` · `1` | Lista con viñetas · numerada |
| `Space` y `z` · `y` | Deshacer · rehacer |
| `Space` y `x` · `c` · `v` | Cortar · copiar · pegar |
| `Space`, `f` y `o` · `s` · `a` · `p` · `q` | Pestaña File: abrir · guardar · guardar como · exportar a PDF · salir |
| `Space`, `n` y `t` · `i` · `m` · `r` · `c` · `d` · `x` | Pestaña Insert: tabla · imagen · fórmula · fila nueva · columna nueva · quitar fila · quitar columna |

- Donde hay atajo con Ctrl, la letra es la misma: Ctrl+B y `Space b`. Las listas usan las marcas con que se empiezan al escribir.
- `Space` arranca siempre en la pestaña Home. `f` abre File y `n` abre Insert, cuyas letras aparecen subrayadas, y `h` regresa. La de Insert es la `n`, como en Word, porque la `i` ya es la de Italic. Al pulsar un botón o cancelar, la cinta vuelve a Home.
- Esc, otro `Space` o cualquier tecla que no sea una letra de la cinta cierran el menú sin hacer nada más. En modo Visual la selección se conserva.
- Mayúsculas y minúsculas valen igual, así que Bloq Mayús no estorba.
- Mientras se escribe (modo Insert), `Space` es un espacio; ahí siguen los atajos con Ctrl.
- En una ventana sin cinta las letras funcionan igual, aunque no se vean.

Los colores están al inicio de `crates/retro-writer/src/view.rs`, y los botones en las tablas de `crates/retro-writer/src/ribbon.rs`.

### Abrir, guardar y salir

| Tecla | Hace |
|---|---|
| `rwriter nombre` | Arranca con `nombre.odt` abierto. Si no existe, empieza un documento vacío que se guardará con ese nombre |
| `:e nombre` | Abre `nombre.odt`. Se niega si hay cambios sin guardar. También `:open` |
| `:e! nombre` | Abre descartando los cambios sin guardar |
| Ctrl+O | Abre la línea de comandos con `:e ` ya escrito |
| `:w nombre` | Guarda como `nombre.odt` en la carpeta desde donde se abrió el programa. Acepta rutas y `~/` |
| `:w` | Guarda en el mismo archivo |
| Ctrl+S | Guarda; si aún no hay nombre, abre la línea de comandos para escribirlo. Funciona también mientras se escribe |
| `:w! nombre` | Guarda aunque el archivo ya exista |
| `:pdf` | Exporta a PDF junto al documento, con su mismo nombre. `:pdf nombre` lo pone donde se diga |
| `:q` o Ctrl+Q | Sale. Se niega si hay cambios sin guardar |
| `:wq` | Guarda y sale |
| `:q!` | Sale sin guardar |
| Tab · Shift+Tab | Al escribir el archivo de `:e`, `:w`, `:image` o `:pdf`: completa el nombre · vuelve al anterior de la lista |

#### Tab completa el nombre del archivo

Al escribir el archivo de `:e`, `:w`, `:image` o `:pdf`, Tab busca en la carpeta lo que empieza con lo tecleado, como en la consola.

![La barra de estado mientras Tab completa un nombre](paso-3-9.png)

- **Si hay uno solo**, escribe el resto. Una carpeta queda con su `/`, lista para que otro Tab mire dentro.
- **Si hay varios**, escribe hasta donde todos coinciden y los muestra en la barra de estado. Cada Tab siguiente escribe uno, en orden y dando la vuelta, y lo resalta en la lista; Shift+Tab va hacia atrás. Cualquier otra tecla deja en la línea lo que hay y cierra la lista.
- **Si no hay ninguno**, lo dice: `no file starts with that`.
- Solo ofrece lo que el comando puede usar: documentos `.odt` y `.fodt` para `:e` y `:w`, imágenes PNG y JPEG para `:image`, y PDF para `:pdf`. Las carpetas las ofrece siempre.
- `~/` es la carpeta personal. Los archivos ocultos solo salen si se teclea su punto.
- Las mayúsculas cuentan, salvo cuando así no hay nada: `INF` y Tab encuentra `informe.odt` y corrige lo tecleado.
- Completa donde está el cursor: en `:image fo 40`, con el cursor después de `fo`, queda `:image foto.png 40`.
- Mientras la línea tiene un comando que lleva archivo, la barra lo recuerda: `Tab files`.

#### Los dos formatos: `.odt` y `.fodt`

Son el mismo documento guardado de dos maneras, y Retro Writer lee y escribe las dos. La extensión que se teclea elige cuál.

| Formato | Qué es | Para qué |
|---|---|---|
| `.odt` | Un archivo comprimido con varios XML dentro. Es el que se usa si no se teclea extensión | El de siempre: lo abren LibreOffice, Word y Google Docs, y ocupa menos |
| `.fodt` | Un solo archivo XML, legible como texto | Para ver qué se guardó, comparar versiones o llevar el documento en git |

- Un nombre sin extensión, al **guardar**, es `.odt`.
- Un nombre sin extensión, al **abrir**, es el archivo que exista: primero `nombre.odt`, y si no hay, `nombre.fodt`. Los `.fodt` que ya tenías se siguen abriendo igual, y `:w` los guarda en su mismo archivo.
- Para pasar un documento de un formato al otro: `:w nombre.odt` o `:w nombre.fodt`.

#### Exportar a PDF

`:pdf`, el botón **To PDF** de la pestaña File o `Space f p` escriben un PDF con la hoja, el texto, las tablas y las imágenes, sin nada de la interfaz.

- Sale lo que hay en pantalla, esté guardado o no. El documento sigue siendo el `.odt`: exportar no lo guarda ni le cambia el nombre.
- Sin nombre, el PDF va junto al documento y se llama igual: `carta.odt` da `carta.pdf`. Si el documento aún no tiene nombre, se pide uno.
- Un PDF que ya existía solo se reemplaza con `:pdf!`. Después, volver a exportar el mismo documento lo actualiza sin preguntar.
- El texto cae en el mismo lugar que en el PDF que haría LibreOffice del mismo archivo: mismas líneas, mismas páginas.
- Las imágenes van completas, cada una una sola vez aunque se muestre varias: lo que pesa el PDF es lo que pesan ellas.
- La letra es Courier, que todo visor de PDF trae; por eso un PDF de solo texto pesa un par de kilobytes. Tiene las letras del español y de Europa occidental y los signos comunes (€, •, —, «»). Un carácter que no tiene, como una letra griega, sale como `?`, y el aviso dice cuántos fueron.

#### Documentos de otros programas: la marca `[partial]`

Retro Writer por ahora conserva el texto en párrafos con sus negritas, cursivas y subrayados, la alineación de cada párrafo, las listas de un nivel con viñetas o con números, las tablas que son una cuadrícula simple, y las imágenes PNG y JPEG, cada una en un párrafo. Si un archivo trae algo más (colores, tamaños, celdas combinadas, dibujos, imágenes en medio de un renglón, listas de varios niveles o con letras, notas al pie, otra fuente), lo abre sin eso o lo acomoda como puede, pone `[partial]` junto al nombre y dice qué dejó fuera o cambió.

![Un documento abierto en parte](paso-2-1-parcial.png)

Con un documento así, `:w` y Ctrl+S **no guardan**, porque el archivo perdería ese contenido. Hay dos salidas:

- `:w otro-nombre` guarda el texto en un archivo nuevo y deja el original como estaba.
- `:w!` reemplaza el original, aceptando la pérdida.

### Deshacer y rehacer

| Tecla | Hace |
|---|---|
| `u` (modo Normal) o Ctrl+Z | Deshace el último paso |
| `U` (modo Normal) o Ctrl+Y | Rehace lo deshecho |

Un paso es una racha de escritura: termina al mover el cursor, hacer clic, cambiar de modo, guardar o pulsar Enter. Cada comando de modo Normal (`x`, `o`) es un paso. La marca `[+]` del título se apaga si al deshacer se vuelve al texto guardado. El historial vive mientras el documento está abierto: no se guarda en el archivo.

### Seleccionar

| Tecla o gesto | Hace |
|---|---|
| `v` (modo Normal) | Entra a modo Visual: cada movimiento extiende la selección. `v` o Esc la sueltan |
| `V` (modo Normal) | Selecciona párrafos enteros: el del cursor, y los que se alcancen al moverse. `V` o Esc la sueltan |
| Shift + un movimiento | Selecciona al moverse: Shift+flechas, Shift+Home, Ctrl+Shift+→… |
| Ctrl+A | Selecciona todo |
| `o` (modo Visual) | Salta al otro extremo de la selección, para estirarla desde ahí |
| Arrastrar con el ratón | Selecciona; al llegar al borde de la ventana, desplaza la vista |
| Shift + clic | Extiende la selección hasta el clic |
| Doble clic | Selecciona la palabra |
| Triple clic | Selecciona el párrafo |

Hay dos formas de selección y cada una sigue a su cursor:

- Desde modo **Normal** se entra a modo **Visual**. El cursor de bloque está sobre un carácter y ese carácter queda seleccionado, como en vim. Las letras son comandos.
- Mientras se **escribe** (modo Insert), Shift y el ratón seleccionan sin cambiar de modo, como en Word. La selección llega hasta la barra del cursor, y lo que se teclea la reemplaza.

La barra de estado dice cuántos caracteres hay seleccionados.

**Párrafos enteros (`V`).** Lo que vim llama línea aquí es un párrafo, ocupe los renglones que ocupe en la hoja. Con `V` la insignia de la barra de estado dice `V-LINE`, y la barra cuenta párrafos en vez de caracteres.

- `v` y `V` cambian de una forma de selección a la otra sin soltarla.
- Negritas, alineación y listas actúan sobre todos los párrafos seleccionados, y la selección se conserva.
- El triple clic, en modo Normal, hace lo mismo que `V`. Mientras se escribe selecciona el texto del párrafo, como en Word.

### Negritas, cursiva y subrayado

| Tecla | Hace |
|---|---|
| Ctrl+B, `Space b` o `:bold` | Negrita |
| Ctrl+I, `Space i` o `:italic` | Cursiva |
| Ctrl+U, `Space u` o `:underline` | Subrayado |

Cada una enciende o apaga su formato, y sobre qué actúa depende de dónde estés:

- **Con algo seleccionado:** sobre la selección, que se queda seleccionada para dar otro formato enseguida. Si toda la selección ya lo tiene, se lo quita; si lo tiene solo una parte, se lo da a toda. Así funciona en Word.
- **En modo Normal, sin selección:** sobre la palabra bajo el cursor, y decide el carácter donde está el cursor: sobre una letra en negrita se la quita a toda la palabra; sobre una letra normal se la da. Así, una palabra en negrita seguida de una coma se apaga a la primera.
- **Mientras escribes, sin selección:** sobre lo que vas a escribir a continuación. Ctrl+B, la palabra, Ctrl+B otra vez.

Lo que se escribe toma el formato del carácter anterior, así que continuar una frase en negrita sigue en negrita. Retroceso y Enter no cambian el formato con el que estás escribiendo, y teclear sobre una selección toma el formato de lo que reemplaza. La barra de estado muestra los formatos del cursor (**B**, *I*, U).

Lo copiado dentro de Retro Writer se pega con sus formatos. Al portapapeles del sistema va solo el texto, y lo que llega de otros programas toma el formato del lugar donde cae.

**Ctrl+I y la tecla Tab.** Las terminales antiguas envían lo mismo para Ctrl+I y para Tab. kitty sabe distinguirlas si un programa se lo pide (el "protocolo de teclado de kitty"), y Retro Writer se lo pide al arrancar a toda terminal que lo entienda. En las que no, Ctrl+I no hace nada y la cursiva se da con `:italic`.

### Alinear párrafos

| Tecla | Hace |
|---|---|
| Ctrl+L o `:left` | A la izquierda |
| Ctrl+E o `:center` | Al centro |
| Ctrl+R o `:right` | A la derecha |
| Ctrl+J o `:justify` | Justificado |

Son las letras de Word: **L**eft, c**E**nter, **R**ight, **J**ustify.

- Actúan sobre el párrafo del cursor o, si hay selección, sobre todos los párrafos que toca. La selección se conserva.
- Pedir la alineación que el párrafo ya tiene lo devuelve a la izquierda, como en Word.
- Al pulsar Enter, el párrafo nuevo sigue con la alineación del anterior.
- La barra de estado nombra la alineación del párrafo del cursor cuando no es la izquierda.

**Lo que cambia por ser una máquina de escribir.** Todo se mueve por celdas enteras:

- Un párrafo justificado se llena repartiendo celdas en blanco entre las palabras, de forma pareja a lo largo de la línea. La última línea del párrafo no se estira. LibreOffice, que no está atado a las celdas, reparte el mismo espacio en fracciones: los saltos de línea son los mismos, y el inicio y el final de cada línea coinciden a media celda como mucho.
- Una línea centrada puede quedar media celda fuera del centro exacto.

**Al copiar y borrar.** Un párrafo copiado entero, con su salto, conserva su alineación al pegarlo. Borrar una línea vacía o un párrafo completo no cambia la alineación del párrafo que queda debajo; al unir dos párrafos con Retroceso, manda el de arriba. Es lo que hace LibreOffice.

### Listas

Una lista se empieza escribiendo, al inicio de un párrafo, lo que uno teclearía de todos modos:

| Se escribe | Empieza |
|---|---|
| `- ` o `* ` (guion o asterisco, y un espacio) | Una lista con viñetas |
| `1. ` o `1) ` (un uno, punto o paréntesis, y un espacio) | Una lista numerada |

Las marcas desaparecen y en su lugar queda la viñeta o el número. Si no era una lista lo que querías, **deshacer una vez** (Ctrl+Z) devuelve las marcas tal como las tecleaste.

| Tecla | Hace |
|---|---|
| Enter | Empieza el punto siguiente |
| Enter en un punto vacío | Termina la lista: ese punto pasa a ser un párrafo normal |
| Retroceso al inicio de un punto | Le quita la viñeta o el número; el texto se queda |
| `:bullets` · `:numbers`, o los botones Bullets y Numbers de la cinta | Convierte en lista el párrafo del cursor o los párrafos de la selección. Pedido otra vez, la quita |

- Los números no se guardan: salen del orden. Los puntos numerados seguidos cuentan 1, 2, 3…, y cualquier párrafo que no sea un punto numerado hace que la cuenta empiece de nuevo.
- El texto de un punto empieza cinco celdas adentro (media pulgada), y sus líneas siguientes empiezan debajo del texto, no de la viñeta. Los números se alinean por la derecha para que los puntos queden en columna.
- Un punto conserva su formato y su alineación, y al copiarlo entero, con su salto, sigue siendo un punto de lista al pegarlo.
- Por ahora hay un solo nivel, y los números son siempre 1, 2, 3. Las listas de otros programas con más niveles, con letras o con numeración que no empieza en 1 se abren como listas simples y se avisa como `list details`.
- Hay cuatro formas de pedir una lista: las marcas al escribir, `Space -` y `Space 1` en modo Normal o Visual, los botones de la cinta, y `:bullets` y `:numbers`.

### Tablas

| Tecla | Hace |
|---|---|
| `:table 3x4` | Inserta una tabla de 3 columnas y 4 filas donde está el cursor. También `:table 3 4`; `:table 4` son 4 columnas y 2 filas; `:table` sola, 3 columnas y 2 filas |
| Botón **Table** de la pestaña Insert, o `Space n t` | Abre la línea de comandos con `:table ` ya escrito |
| Tab · Shift+Tab | Celda siguiente · anterior. En la última celda, Tab agrega una fila |
| Enter | Baja a la celda de abajo. Desde la última fila, sale al párrafo que sigue a la tabla |
| Flechas, `h j k l`, clic | Se mueven por la tabla como por el resto del texto; arriba y abajo siguen la columna |
| `o` · `O` (Normal) | Fila nueva debajo · encima, lista para escribir |
| `dd` · `yy` (Normal) | Corta · copia la fila del cursor |
| `p` · `P` (Normal) | Pega las filas copiadas debajo · encima de la fila del cursor |
| `V` (Normal) | Selecciona filas enteras |
| `cc` (Normal) | Vacía la fila y deja el cursor en su primera celda |
| `:col` · `:col before` | Columna nueva después · antes de la columna del cursor. Botón **Column**, o `Space n c` |
| `:col del` | Quita la columna del cursor, con su texto. Botón **Del column**, o `Space n x` |
| `:row` · `:row above` | Fila nueva debajo · encima de la fila del cursor. Botón **Row**, o `Space n r` |
| `:row del` | Quita la fila del cursor. Botón **Del row**, o `Space n d` |

- **Cada celda es un párrafo.** Dentro de una celda todo funciona como fuera: negritas, cursiva y subrayado, alinear (Ctrl+R para una columna de números), deshacer, la ortografía, seleccionar con el teclado o el ratón.
- El texto se ajusta al ancho de la celda, y la fila crece lo que pida su celda más alta.
- La tabla nace ocupando todo el ancho de la hoja, con columnas iguales. En una hoja Carta caben hasta 16 columnas.
- **Las columnas se reparten solas la hoja.** Al agregar o quitar una, las que quedan vuelven a medir lo mismo (un carácter de diferencia a lo más, cuando la cuenta no sale exacta) y a llenar el ancho; el texto de cada celda se acomoda a su nuevo ancho. No hay anchos que ajustar a mano.
- La columna nueva nace vacía, con la alineación de la columna donde estaba el cursor, y el cursor pasa a ella. Quitar la única columna de una tabla quita la tabla. Cada cambio es un solo paso de deshacer.
- `:row` y `:row del` hacen con comandos lo que `o` y `dd` hacen con teclas, con dos diferencias: `:row` no pasa a modo Insert, y `:row del` no toca el portapapeles. Son también los botones Row y Del row, para quien usa el ratón.
- El párrafo donde está el cursor se parte en dos: lo que había antes queda arriba de la tabla y lo de después, abajo. Así siempre queda un párrafo debajo de la tabla para seguir escribiendo.
- **En una tabla, la línea de vim es la fila.** Lo que `dd`, `yy`, `V`, `p`, `o` y `cc` hacen con un párrafo, aquí lo hacen con una fila. Para mover una fila: `dd`, ir a otra, y `p`.
- **Borrar no rompe la tabla.** Retroceso al inicio de una celda y Suprimir al final no unen celdas. Borrar una selección que empieza y termina dentro de la tabla vacía las celdas y deja las filas. Para quitar filas: `dd`, o `V` y `d`. Para quitar la tabla entera: seleccionar desde el texto de arriba hasta el de abajo y borrar, o `V` sobre todas sus filas y `d`.
- **Pegar.** Filas copiadas enteras llegan como filas; pegadas junto a otra tabla con las mismas columnas, son más filas de esa tabla. Media fila llega como párrafos sueltos. Lo que se pega dentro de una celda se queda en esa celda: sus saltos de línea se vuelven espacios.
- La barra de estado dice en qué celda está el cursor: `Row 2/3 Col 1/3`.
- Los botones Bullets y Numbers se atenúan dentro de una tabla: una celda no puede ser un punto de una lista. Tampoco cabe una tabla dentro de otra.

**En el papel.** Como todo lo demás, la tabla vive en la cuadrícula de la máquina de escribir, y sus reglas ocupan celdas:

- A lo ancho: una regla, y por cada columna un espacio, el texto, otro espacio y una regla.
- A lo alto: cada fila es un renglón para su regla de arriba y los renglones de su texto; un renglón más cierra la tabla.
- Una fila nunca se parte entre dos páginas: si no cabe entera, con la regla de abajo, pasa a la siguiente.

**En el archivo.** En el `.odt` y el `.fodt` es una tabla de verdad, con reglas que son líneas finas, medida para que LibreOffice ponga cada letra en la misma celda de la cuadrícula y cada regla por el centro de las celdas donde aquí se dibuja. El PDF sale igual.

Las tablas de otros programas se abren como tablas si son una cuadrícula simple. Si sus columnas no miden celdas enteras, se reparten el ancho de la hoja y se avisa como `table measures`. Varios párrafos en una celda se juntan en uno (`table cell contents`). Con celdas combinadas, o una tabla dentro de otra, se conserva el texto en párrafos y se avisa como `tables`.

La pestaña Insert con el cursor en una tabla, después de `:col`:

![La pestaña Insert y una tabla con una columna nueva](paso-3-3.png)

**Lo que no hay:** anchos de columna distintos (por decisión: las columnas siempre se reparten la hoja), celdas combinadas, y más de un párrafo por celda.

### Imágenes

| Tecla | Hace |
|---|---|
| `:image foto.png` | Pone la imagen donde está el cursor, a su tamaño natural (96 píxeles por pulgada) o al ancho de la hoja si es más grande. Archivos PNG y JPEG |
| `:image foto.png 40` | La pone de 40 columnas de ancho. El alto sale de su proporción |
| Botón **Image** de la pestaña Insert, o `Space n i` | Abre la línea de comandos con `:image ` ya escrito |
| `:image 30` | Con el cursor en el pie de una imagen: le da 30 columnas de ancho |
| `:image` | Con el cursor en el pie de una imagen: dice su tamaño y qué archivo es |
| `:image del` | Quita la imagen y deja su pie como texto |
| Ctrl+L · Ctrl+E · Ctrl+R | Alinean la imagen, con su pie, a la izquierda · al centro · a la derecha |
| Retroceso al inicio del pie · Suprimir al final del renglón de arriba | Quitan la imagen y nada más. Otra vez, y unen los párrafos |
| `dd` · `yy` · `p` (Normal) | Cortan · copian · pegan la imagen con su pie |
| `:graphics` | Dice cómo se dibujan las imágenes en pantalla. Con `blocks`, `kitty` o `auto` lo cambia: ver *En pantalla*, más abajo |

- **Una imagen es un párrafo.** La imagen va arriba y el texto del párrafo es su pie de foto, que empieza vacío: se escribe, se le da formato y se alinea como cualquier otro texto. Enter abre debajo un párrafo normal; `o` y `O` también.
- El nombre del archivo se escribe como en `:e`: relativo a la carpeta desde donde se abrió el programa, o con `~/` para la carpeta personal. Puede llevar espacios. Si el nombre mismo termina en un número suelto, va entre comillas: `:image "foto 2"`.
- Con el cursor en medio de un párrafo, el texto de antes queda arriba de la imagen y el de después, debajo.
- **La imagen ocupa celdas enteras de la hoja**, como todo lo demás: tantas columnas de ancho y los renglones que pida su proporción. Nunca es más ancha que el texto (65 columnas en Carta) ni más alta que una página; una demasiado alta se hace más angosta.
- No se parte entre dos páginas, y su pie va con ella: si imagen y pie no caben en lo que queda de una página, pasan juntos a la siguiente. La vista los sigue.
- **En el texto, la imagen está justo antes de la primera letra de su pie.** De ahí sale todo lo demás: una selección que pasa por ese punto (desde el párrafo de arriba hasta dentro del pie) la lleva consigo al copiar, cortar o borrar, y se dibuja teñida del color de la selección; una selección dentro del pie no la toca. `V` y `dd`, que trabajan con párrafos enteros, la incluyen siempre.
- Las flechas pasan por encima de la imagen, del renglón de arriba al pie. Un clic sobre ella lleva el cursor al pie.
- Con el cursor en el pie, la barra de estado dice su tamaño en celdas: `Image 46x17`.
- Una imagen no puede ser un punto de una lista ni ir dentro de una tabla.
- Una imagen copiada se puede pegar en otro documento abierto después con `:e`.

**En pantalla.** Hay dos maneras de dibujar una imagen, y el programa elige según la terminal.

*En kitty y en Ghostty, con todos sus píxeles.* kitty deja que un programa le entregue una imagen y le diga en qué celdas va: es su "protocolo gráfico", y Ghostty lo entiende entero. Retro Writer prepara la imagen al tamaño exacto que tienen sus celdas en la pantalla (65 celdas de 9 píxeles son 585 píxeles de ancho), se la entrega una sola vez, cuando aparece en la vista, y en cada celda escribe un carácter especial que dice "aquí va tal parte de tal imagen". kitty pone los píxeles en su lugar. Como esas celdas siguen siendo texto, la imagen se desplaza con la hoja, se corta en los bordes de la ventana y queda debajo de los menús igual que cualquier renglón.

- Lo que llega a la pantalla es píxel por píxel lo que el programa preparó: la terminal no tiene nada que estirar.
- Cambiar el tamaño de la letra de kitty (Ctrl+Shift+`+` y Ctrl+Shift+`-`) cambia el de las celdas. El programa lo nota y vuelve a preparar las imágenes a la medida nueva, así que se ven nítidas a cualquier tamaño.
- Una imagen seleccionada se ve teñida del color de la selección, igual que con bloques.
- Una foto de muchos megapíxeles tarda un momento la primera vez que aparece: una de 10 megapíxeles, alrededor de un cuarto de segundo con `cargo run`. Después ya no, porque la terminal la guarda.
- La terminal guarda las imágenes que recibe. El programa lleva la cuenta: si pasan de 96 MB retira las que hace más que no se ven, y al salir las retira todas.

*En Konsole, también con todos sus píxeles, de otra manera.* Konsole recibe las imágenes igual, pero no conoce el carácter especial que marca las celdas. Tiene lo que el protocolo tuvo primero: después de recibir la imagen, un segundo mensaje le dice "ponla donde está el cursor", con qué trozo de la imagen y en cuántas celdas. Lo que pone se queda ahí, encima de lo que haya, hasta que se le dice que lo quite. Así que con Konsole el programa lleva la cuenta de dónde está cada imagen:

- Dibuja la pantalla como para kitty y, antes de escribirla, lee de ella dónde quedaron las celdas de cada imagen y las deja en blanco.
- Una imagen entera es un rectángulo. Si asoma a medias por arriba o por abajo de la hoja, es el trozo que se ve. Si tiene un menú encima (la lista de correcciones de una palabra), son los dos, tres o cuatro trozos de alrededor.
- A Konsole solo se le dice algo cuando esos rectángulos cambian: al mover la hoja, al abrir o cerrar un menú, al cambiar el tamaño de la ventana. Cada trozo nuevo ocupa el lugar del anterior, sin borrar primero, para que no parpadee.
- Al salir, o al pasar a medios bloques, se retira todo: en la consola no queda ninguna imagen pegada.

*En GNOME Terminal y las demás, con medios bloques.* Una terminal dibuja letras, no píxeles. Pero una letra, el medio bloque `▄`, parte su celda en dos: la mitad de arriba toma el color de fondo y la de abajo el color de la letra. Con eso cada celda son dos puntos de color, uno sobre otro. Es la técnica de `catimg`, escrita aquí dentro del programa, así que no hace falta instalarlo. Una imagen de 46 columnas se ve como 46 × 34 puntos: es una vista previa. Hace falta una terminal con color de 24 bits.

De cualquiera de las dos maneras, **el documento guarda el archivo original entero**, y eso es lo que llevan el `.odt` y el PDF.

`:graphics` dice cuál de las dos se está usando, y la cambia:

| Comando | Hace |
|---|---|
| `:graphics` | Dice cómo se están dibujando las imágenes, y en qué terminal |
| `:graphics blocks` | Medios bloques, aunque la terminal sepa dibujar las imágenes |
| `:graphics kitty` | Píxeles, entregados a la manera de kitty y Ghostty, aunque el programa no reconozca la terminal |
| `:graphics konsole` | Píxeles, entregados a la manera de Konsole |
| `:graphics auto` | Lo decide el programa según la terminal. Así arranca |

- El programa reconoce la terminal por lo que ella dice de sí misma en el entorno: kitty y Ghostty ponen su nombre en `TERM` (`xterm-kitty`, `xterm-ghostty`); Konsole y GNOME Terminal se llaman las dos `xterm-256color`, y se distinguen por una variable propia (`KONSOLE_VERSION`, `GNOME_TERMINAL_SCREEN`). `TERM` se mira primero: una terminal abierta desde la consola de otra hereda las variables de la otra, pero el nombre lo pone ella.
- De kitty hace falta la versión 0.28 o posterior. Ghostty lo entiende desde su versión 1.0.
- **Konsole** entiende el protocolo de kitty desde su versión 22.04, sin los caracteres que marcan las celdas. Una Konsole más vieja recibe medios bloques.
- En una pantalla con escala (un portátil de 2560×1600 al 200 %, por ejemplo), Konsole muestra las imágenes algo más suaves que kitty y Ghostty. No depende de este programa: Konsole ajusta cada imagen a sus píxeles de antes de la escala y después la agranda, mientras que kitty y Ghostty usan los píxeles reales de la pantalla. Enviarle más píxeles no sirve, porque los descarta al ajustarla. Sin escala se ve igual de nítida.
- Si en Konsole las letras salen muy separadas, es la fuente de su perfil, que no es de ancho fijo; pasa también fuera de este programa. Se elige otra (Noto Sans Mono, JetBrains Mono) en el perfil de Konsole, en la parte de apariencia.
- Si el entorno trae a la vez las variables de Konsole y de GNOME Terminal (una se abrió desde la consola de la otra), no hay manera de saber cuál es, y el programa usa medios bloques, que funcionan en las dos. `:graphics konsole` lo arregla si es Konsole.
- **GNOME Terminal** no tiene manera de recibir una imagen. La librería con que está hecha (VTE) sabe dibujarlas a la manera antigua (sixel), pero esa parte viene apagada de fábrica porque sus autores no la dan por terminada, y Arch decidió en 2023 no encenderla. Medios bloques es lo más que se puede.
- Dentro de tmux usa medios bloques: tmux no deja pasar las imágenes a la terminal.
- En una terminal que el programa no conoce, `:graphics kitty` y `:graphics konsole` lo intentan, cada uno a su manera. Si con `kitty` aparecen cuadritos en lugar de la imagen, o con `konsole` el hueco queda vacío, esa terminal no lo entiende, y `:graphics blocks` vuelve a los bloques.
- Para dejar una elección fija, sin escribir el comando cada vez, está la variable de entorno `RWRITER_GRAPHICS`. En fish: `set -Ux RWRITER_GRAPHICS blocks`.

Arriba y abajo de la imagen se ve una franja un poco más oscura que el papel. Las celdas de la terminal no tienen la forma de las del papel: en la hoja una celda mide 1/10 por 1/6 de pulgada, y en pantalla es más alta. Una imagen con su forma correcta en el papel se vería estirada si llenara las mismas celdas en pantalla. Por eso se dibuja con su forma verdadera dentro del hueco que ocupa, y la franja muestra el resto del hueco. En el papel la imagen lo llena todo.

**En el archivo.** El `.odt` lleva cada imagen tal como era, byte por byte, en su carpeta `Pictures/`; el `.fodt`, que es un solo archivo de texto, la lleva dentro. La misma imagen puesta varias veces se guarda una sola. En la hoja es un marco colgado de su párrafo, medido para que LibreOffice lo dibuje sobre las mismas celdas: tantas décimas de pulgada de ancho, tantos sextos de alto, y el pie justo debajo. LibreOffice la reconoce como una imagen de las suyas, y si guarda el archivo, Retro Writer lo vuelve a abrir igual.

![El PDF de Retro Writer junto al mismo documento abierto por LibreOffice](paso-3-5.png)

En el PDF, un JPEG entra tal cual, porque PDF lee JPEG. Un PNG se abre y sus píxeles se vuelven a empacar sin pérdida; si tiene partes transparentes, se respetan.

**Fotos del teléfono.** Una cámara de lado no gira los píxeles: los guarda como los vio el sensor y anota "girar al mostrar". LibreOffice y los visores de PDF dibujarían la foto acostada. Por eso, una imagen con esa nota se endereza al ponerla, y el aviso lo dice (`turned upright`). Es el único caso en que lo guardado no es el archivo original: es la misma foto ya girada, en JPEG de calidad 95.

**De otros programas.** Una imagen PNG o JPEG al inicio de un párrafo se abre como aquí. Lo demás se acomoda y se avisa:

| Aviso | Qué pasó |
|---|---|
| `image placement` | Estaba en medio de un renglón o fija a la página: ahora es un párrafo propio en ese punto |
| `image sizes` | No medía celdas enteras, o no cabía en la hoja: se ajustó a celdas conservando su forma |
| `text boxes` | Estaba en un cuadro de texto, por ejemplo con su leyenda: se conservan los párrafos del cuadro |
| `images and drawings` | No es PNG ni JPEG, es un dibujo, o estaba en una celda de tabla: no se conserva |

**Lo que todavía no hay:**

- Texto al lado de una imagen, imágenes dentro de tablas y GIF.

### Fórmulas

| Tecla | Hace |
|---|---|
| `:math x = \frac{a}{b}` | Pone la fórmula donde está el cursor. Se escribe como en LaTeX |
| Botón **Math** de la pestaña Insert, o `Space n m` | Abre abajo la línea de la fórmula, vacía, para escribir una nueva. Enter la pone en la hoja |
| Enter (en modo Normal), o dos clics sobre su dibujo | Con el cursor en una fórmula: abre la línea de la fórmula con su texto tal como se escribió. Enter la cambia; Esc la deja como estaba |
| `:math` | Con el cursor en una fórmula: lo mismo que Enter |
| `:math! x = \frac{a}{c}` | Escribe esta fórmula en lugar de la del cursor, de una vez |
| `:math del` | Quita la fórmula y deja su pie como texto |
| Ctrl+L · Ctrl+E · Ctrl+R | Alinean la fórmula, con su pie, a la izquierda · al centro · a la derecha |
| `dd` · `yy` · `p` (Normal) | Cortan · copian · pegan la fórmula con su pie |

**Una fórmula se dibuja con caracteres**, uno por celda, como todo lo demás en la hoja. `:math x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}` sale así:

```
           ▁▁▁▁▁▁▁▁
    -b ± ╲╱b² - 4ac
x = ───────────────
          2a
```

Un renglón de la hoja es alto, el doble de lo que una celda es ancha. Por eso todo lo que puede quedarse en su renglón se queda, y solo lo que no cabe de otra manera ocupa un renglón más:

![Las mismas fórmulas antes y después del paso 3.10](paso-3-10.png)

- **Fracciones:** un renglón de `─` con el numerador arriba y el denominador abajo.
- **Exponentes y subíndices:** con los caracteres pequeños que Unicode tiene para eso, en el mismo renglón: `x²`, `ωₙ²`, `e⁻ˢᵗ`, `aᵢⱼ`. Los hay para los dígitos, para `+ - = ( )`, para casi todas las minúsculas como exponente, y como subíndice solo para `a e h i j k l m n o p r s t u v x`.
- **Un exponente con algo que no tiene carácter pequeño** (`π`, `/`, una fracción) va entero en el renglón de arriba, a tamaño normal: en `e^{-t/RC}` el `-t/RC` queda arriba de la `e`.
- **Un subíndice que es un nombre sin letras pequeñas** va en versalitas, que son mayúsculas del alto de una minúscula: `K_d` sale `Kᴅ`, junto a `Kₚ` y `Kᵢ`, y `V_{CC}` sale `Vᴄᴄ`. Unicode no tiene `d` pequeña de subíndice ni mayúsculas, y la versalita es la letra pequeña que sí existe para todas. Lo que se pierde a la vista es la diferencia entre `K_d` y `K_D`: en la hoja y en el PDF salen iguales. El archivo guarda la que se tecleó, y LibreOffice la muestra tal cual.
- **Un subíndice con una letra griega sin forma pequeña** se escribe como se teclea, con su guion bajo: `x_α`.
- **Marcas sobre una letra** (punto, dos puntos, sombrero, tilde, barra, flecha): comparten la celda de la letra, `ẋ ẍ x̂ x̃ x̄`. Sobre varias letras (`\overline{AB}`) van en un renglón propio.
- **Raíces:** un trazo `╲╱` tan alto como lo que cubre y una línea encima, que la terminal une.
- **Integrales:** un trazo de tres renglones con un gancho en cada extremo y los límites junto a ellos. Dos y tres integrales son otros tantos trazos, y la de camino cerrado lleva una `Φ` en medio.
- **Sumas y productos:** las letras `Σ` y `Π`, con sus límites arriba y abajo.
- **Paréntesis altos, corchetes de matriz y llaves:** líneas y esquinas. Los dos casos de una función llevan un renglón entre ellos, que es donde va la punta de la llave.

**Depende de la fuente de la terminal.** Las líneas y esquinas las dibuja la terminal misma, pero las letras, los caracteres pequeños y las marcas los pone la fuente, y cada terminal usa la suya:

![Las mismas fórmulas en kitty con dos fuentes](paso-3-11.png)

- **Por eso se ve distinto en kitty y en Ghostty.** Ghostty trae su propia fuente, JetBrains Mono, y la usa si no se le configura otra; kitty usa la que diga su configuración. JetBrains Mono es de trazo más grueso. Para tener ese aspecto en kitty basta `font_family JetBrains Mono` en `kitty.conf` (en Arch, el paquete `ttf-jetbrains-mono`).
- **Lo que una fuente no tiene, la terminal lo toma de otra.** Noto Sans Mono tiene todos los caracteres pequeños y las versalitas; JetBrains Mono, solo los dígitos pequeños, y lo demás sale de otra fuente del sistema. Suele notarse poco.
- **La flecha de vector (`\vec`) no está en ninguna de las fuentes monoespaciadas que se probaron.** kitty toma de otra fuente la celda entera, letra y flecha, y esa letra se ve más delgada que las demás. Ghostty conserva la letra de la fuente principal.

- **Una fórmula es un párrafo, igual que una imagen.** El dibujo va arriba y el texto del párrafo es su pie, que empieza vacío: sirve para el número de la ecuación, `(1)`, o para una explicación. Enter abre debajo un párrafo normal. Todo lo que vale para una imagen vale aquí: no se parte entre dos páginas, su pie va con ella, una selección que pasa por su inicio la lleva consigo, y Retroceso al inicio del pie la quita.
- Ocupa las celdas que su dibujo necesita, ni más ni menos, y con el cursor en su pie la barra de estado lo dice: `Formula 19x4`. No cabe una más ancha que el texto de la hoja (65 columnas en Carta): se parte en dos, o en varias líneas con `\\`.
- Los blancos los pone el programa, como LaTeX: `a+b=c` sale `a + b = c`, `-b` sale pegado, y `\sin x` lleva su espacio. Los que se teclean no cuentan.
- No puede ir dentro de una tabla ni ser un punto de una lista.

**Lo que entiende.** Es la parte de LaTeX con la que se escriben fórmulas:

| Se escribe | Para |
|---|---|
| `x^2` · `x_i` · `x_i^2` · `e^{-st}` | Exponentes y subíndices. Las llaves dicen hasta dónde llegan |
| `\frac{a}{b}` | Fracciones, también unas dentro de otras |
| `\sqrt{x}` · `\sqrt[3]{x}` | Raíces. Sobre varios renglones, el signo crece |
| `\sum_{k=1}^{n}` · `\prod` · `\int_a^b` · `\oint` · `\lim_{x \to 0}` · `\max_i` | Sumas y límites, con lo suyo arriba y abajo; integrales, con sus límites junto a sus extremos |
| `\left( \frac{a}{b} \right)` · `\left[ \right]` · `\left\{ \right\}` · `\left| \right|` · `\left\langle \right\rangle` | Paréntesis que crecen hasta la altura de lo que encierran. `\left.` no pone nada de ese lado |
| `\begin{bmatrix} a & b \\ c & d \end{bmatrix}` | Matrices. También `matrix`, `pmatrix`, `vmatrix`, `Bmatrix` y `Vmatrix`; y `\binom{n}{k}` |
| `\begin{cases} x & x \geq 0 \\ -x & x < 0 \end{cases}` | Funciones por partes |
| `a &= b + c \\ &= d` | Varias líneas, alineadas donde va el `&`. También dentro de `aligned` |
| `\dot{x}` · `\ddot{x}` · `\hat{x}` · `\bar{x}` · `\vec{F}` · `\tilde{x}` · `\overline{AB}` · `\underline{x}` | Marcas: sobre una letra, en su misma celda; sobre varias, en un renglón propio |
| `\alpha` … `\omega` · `\Gamma` … `\Omega` | Letras griegas |
| `\cdot` `\times` `\pm` `\leq` `\geq` `\neq` `\approx` `\infty` `\partial` `\nabla` `\to` `\Rightarrow` `\in` `\forall` `\mathbb{R}` … | Signos, flechas y conjuntos |
| `\sin` `\cos` `\tan` `\log` `\ln` `\exp` … · `\text{si }` · `\operatorname{sinc}` | Funciones y texto normal |
| `\,` · `\quad` · `\qquad` | Uno · dos · cuatro espacios |

- Lo que LaTeX hace con tipos de letra (`\mathbf`, `\mathcal`) o con tamaños (`\big`, `\displaystyle`) se acepta y no cambia nada: la cuadrícula tiene una sola letra.
- Los signos `$` alrededor de una fórmula copiada de un documento se ignoran.
- Un error se dice en palabras (`a { is never closed`, `\foo is not known`) y la hoja no cambia. En la línea de la fórmula sale al lado de lo escrito, que se queda ahí para corregirlo. Con `:math` tecleado como comando sale en la barra de estado, y `:` y después ↑ traen de vuelta lo que se escribió.

**Cambiar una fórmula.** Con el cursor en una fórmula (en su pie, que es donde el cursor puede estar), la barra de estado muestra su texto, tal como se escribió, y recuerda la tecla: `Enter edit formula`.

![La barra de estado al cambiar una fórmula](paso-3-12.png)

- **Enter** abre la línea de la fórmula, al pie de la pantalla, con ese texto y el cursor al final. Dos clics sobre el dibujo hacen lo mismo.
- Ahí se corrige con las teclas de siempre (← → Inicio Fin, Retroceso, Suprimir, pegar). Lo que se teclea es la fórmula y nada más: no hay `:math` que cuidar.
- **Enter** la escribe en lugar de la anterior, en un solo paso para deshacer. **Esc** la deja como estaba.
- Si tiene un error, Enter no cierra la línea: dice al lado qué está mal, en rojo, y se sigue corrigiendo.
- Fuera de una fórmula, Enter en modo Normal no hace nada; al escribir (modo Insert) es el Enter de siempre.
- En el pie, `i` escribe el pie; la fórmula solo se cambia desde su línea.

**La línea de comandos tiene cursor.** Una fórmula larga hay que poder corregirla por en medio: ← y → mueven el cursor de la línea, Inicio y Fin lo llevan a los extremos, Retroceso y Suprimir borran, y lo que se pega entra donde está. Si la línea no cabe en la barra, se ve la parte alrededor del cursor. Vale para todos los comandos, no solo para `:math`.

Para agregar un nombre que falte, por ejemplo otro signo, basta una línea en las tablas de `crates/retro-math/src/symbols.rs`.

**En los archivos.** `:w` guarda las fórmulas y `:e` las trae de vuelta tal como se escribieron.

- **En el `.odt`, una fórmula es un objeto de fórmula**, el mismo que hace LibreOffice Math. Al abrir el archivo allí, LibreOffice la compone con su tipografía: letras cursivas, fracciones, raíces, matrices, marcas sobre las letras. Con doble clic se puede ver y editar.
- **Ocupa el mismo lugar que en la hoja.** Un marco vacío del tamaño de sus celdas le guarda el sitio, y la fórmula va centrada encima: los renglones que siguen caen donde Retro Writer los tiene. La excepción son las fórmulas que LibreOffice compone más altas que su dibujo aquí: una matriz (unos 3 puntos por fila) y el signo de una suma solo en su renglón. Para que no pisen el renglón siguiente, esas empujan lo que sigue: en LibreOffice queda unos 6 puntos más abajo. Si una fórmula necesita más ancho, crece hacia la derecha y no mueve nada.
- **Lleva la fórmula escrita de tres maneras**, porque cada programa lee la suya: en MathML, que es el estándar; en la notación de LibreOffice (`x = {a} over {b}`), que es la que LibreOffice lee; y en el LaTeX que se tecleó, que es lo que lee Retro Writer.
- **Vuelve aunque el archivo se guarde en LibreOffice.** LibreOffice conserva al pie de la letra el texto de la fórmula en su notación, y ese texto termina con una nota que allí no se dibuja: el LaTeX original. Si la fórmula se cambió en LibreOffice, la nota ya no corresponde a lo que hay y Retro Writer no la cree: la fórmula cuenta como perdida y queda su pie.
- **En el PDF** va dibujada como en la hoja, carácter por carácter en su celda: las letras con Courier, las griegas y los signos matemáticos con Symbol, la otra fuente que todo visor de PDF trae, y las líneas de fracciones, raíces y corchetes como trazos finos. Los caracteres pequeños son los normales, reducidos y subidos o bajados; las marcas, trazos sobre su letra.

| Aviso | Qué pasó |
|---|---|
| `formulas written in other programs` | Una fórmula escrita o cambiada en LibreOffice u otro programa: no trae el LaTeX con que dibujarla. Se conserva su pie |

- **En el `.fodt`** la fórmula tiene que decir su tamaño y Retro Writer solo puede estimarlo, así que LibreOffice la muestra algo estirada o encogida. Para abrir en LibreOffice un documento con fórmulas conviene el `.odt`. Para Retro Writer los dos formatos son iguales.
- LibreOffice necesita su parte de fórmulas, Math. En Arch viene con `libreoffice-fresh` y `libreoffice-still`; en Debian y Ubuntu es el paquete `libreoffice-math`. Sin ella, el lugar de cada fórmula sale vacío.

**Lo que todavía no hay:**

- Leer fórmulas escritas en LibreOffice o en otro programa: habría que traducir su notación a LaTeX.
- En el `.fodt`, el tamaño exacto de cada fórmula.
- Fórmulas en medio de un renglón de texto: una fórmula es siempre un párrafo propio.
- En kitty, la fórmula compuesta con tipografía de imprenta, como imagen. Ahora es la misma en todas las terminales.

### Copiar, cortar y pegar

| Tecla | Hace |
|---|---|
| `y` (Visual) o Ctrl+C | Copia la selección |
| `d` o `x` (Visual), o Ctrl+X | Corta la selección |
| `c` (Visual) | Corta la selección y pasa a escribir en su lugar |
| Suprimir o Retroceso | Borra la selección sin copiarla |
| `yy` (Normal) | Copia el párrafo del cursor, entero |
| `dd` (Normal) | Corta el párrafo del cursor, entero |
| `d` · `c` · `y` y un movimiento (Normal) | Corta · corta y pasa a escribir · copia lo que el movimiento recorre: `dw`, `c$`, `yj` |
| `p` (Normal) | Pega después del carácter bajo el cursor |
| `P` (Normal) o Ctrl+V | Pega en el cursor |
| `p`, `P` o Ctrl+V con algo seleccionado | Reemplaza la selección |

Cada cortar, pegar o reemplazar es un solo paso de deshacer.

**Párrafos enteros.** Lo copiado con `yy`, `dd` o desde una selección `V` se pega como párrafos, con su alineación, su lista y sus formatos, sin tocar los párrafos de alrededor:

- `p` los pone debajo del párrafo del cursor; `P` y Ctrl+V, encima. El cursor queda al inicio de lo pegado.
- Sobre una selección `V`, ocupan su lugar. Sobre una selección de caracteres, van debajo de lo que quede de ella.
- Mientras se escribe, Ctrl+V los pone donde está el cursor, cada uno con su salto de párrafo, como hace Word.
- `dd` en el único párrafo del documento lo deja vacío; `dd` sobre un párrafo vacío lo quita. Para mover un párrafo: `dd`, ir a donde va, y `p`.
- Con `c` sobre una selección `V` queda un párrafo vacío para escribir.

**Operadores con movimiento.** En modo Normal, `d`, `c` e `y` esperan un movimiento y actúan sobre lo que ese movimiento recorre. Es el mecanismo de vim: una tecla dice qué hacer y la siguiente hasta dónde.

| Teclas | Alcanza |
|---|---|
| `dw` | Hasta el inicio de la palabra siguiente, con su espacio |
| `de` | Hasta el fin de la palabra, incluida su última letra |
| `db` | Hacia atrás, hasta el inicio de la palabra |
| `d$` o `D` · `d0` | Hasta el fin · el inicio del renglón |
| `dl` · `dh` | El carácter bajo el cursor · el anterior |
| `dd` | El párrafo del cursor, entero |
| `dj` · `dk` | Ese párrafo y el siguiente · el anterior |
| `dG` · `dgg` | Los párrafos hasta el fin · el inicio del documento |

- Lo mismo vale para `c` y para `y`: `cw` cambia una palabra, `c$` o `C` el resto del renglón y `cc` el párrafo; `yw` copia una palabra, y `yy` o `Y` el párrafo.
- `cw` sobre una palabra no se lleva el espacio que le sigue, como en vim. Lo que se escribe después toma el formato de lo que había.
- `dw` en la última palabra de un párrafo llega hasta su final: no une ese párrafo con el siguiente.
- El renglón de `0` y `$` es el que se ve en la hoja, no el párrafo completo.
- Las flechas, Home, End y Ctrl+flechas también sirven de movimiento: `d` y End es `d$`.
- Mientras el operador espera, su letra se ve a la derecha de la barra de estado. Esc, o cualquier tecla que no sea un movimiento, lo cancela sin hacer nada.
- Lo cortado o copiado va al portapapeles, también al del sistema, y cada operación es un solo paso de deshacer.
- Con algo seleccionado, `d`, `c` e `y` actúan de inmediato sobre la selección, como antes.
- Todavía no hay cuentas: `3dd` o `d2w`.

**Con otros programas.** Retro Writer usa el portapapeles del sistema en los dos sentidos:

- **Hacia fuera:** lo que se copia o corta aquí se puede pegar en el navegador o en LibreOffice. Sale como texto sin formato; un párrafo entero sale terminado en salto de línea, que es como vim reconoce una línea completa.
- **Hacia dentro:** `p`, `P`, Ctrl+V y el botón Paste pegan lo último que se copió en cualquier programa. El texto de fuera toma el formato del lugar donde cae. Si terminan en salto de línea (por ejemplo, líneas copiadas con `yy` en vim), en modo Normal entran como párrafos enteros, iguales al párrafo del cursor.
- **Lo propio conserva su formato:** mientras lo último copiado sea de Retro Writer, se pega con negritas, alineación y listas. En cuanto otro programa copia algo, eso es lo que se pega.
- **Qué hace falta para leer:** el paquete `wl-clipboard` en Wayland (`sudo pacman -S wl-clipboard`), o `xclip` o `xsel` en X11. Sin ellos todo sigue funcionando como antes: lo copiado sale por la terminal, y el texto de otros programas entra con el pegado de la terminal, **Ctrl+Shift+V** en kitty.
- Al pegar, los tabuladores se vuelven espacios, y los caracteres que no ocupan una celda (emoji, chino, japonés) se dejan fuera con un aviso.
- Como Retro Writer recibe el ratón, la selección propia de kitty se hace con Shift + arrastrar.

### Ortografía

Las palabras que ningún diccionario conoce se subrayan en rojo. Se revisan dos idiomas a la vez, **español e inglés**: una palabra está bien si cualquiera de los dos la tiene, así que un texto que los mezcla no se llena de marcas.

| Tecla o gesto | Hace |
|---|---|
| F7 | Abre la lista de correcciones de la palabra marcada bajo el cursor o, si no está sobre una, de la siguiente. Con la lista abierta, F7 deja esa palabra como está y pasa a la siguiente |
| `1` a `9`, con la lista abierta | Pone esa corrección en lugar de la palabra |
| `a`, con la lista abierta | Agrega la palabra a tus palabras: deja de marcarse |
| Esc, o cualquier otra tecla | Cierra la lista sin cambiar nada |
| Clic derecho sobre una palabra marcada | Abre su lista. Un clic en un renglón de la lista lo elige |
| `]s` · `[s` (Normal) | Va a la palabra marcada siguiente · anterior |
| `z=` (Normal) | Abre la lista de la palabra bajo el cursor |
| `zg` (Normal) | Agrega la palabra bajo el cursor a tus palabras |
| `:spell` | Apaga las marcas, o las vuelve a encender |
| `:spell es` · `:spell en` · `:spell es en` | Elige los idiomas. También acepta un diccionario por su nombre: `:spell es_AR` |
| `:spell off` o `:nospell` | Apaga las marcas |

- **Para revisar un documento entero:** `gg` y F7. En cada parada, un número corrige, `a` acepta la palabra, F7 la salta y Esc termina. Después de la última palabra, F7 sigue desde arriba; cuando no queda ninguna, lo dice.
- F7 funciona en cualquier modo. Mientras se escribe, da por terminada la palabra y pasa a modo Normal.
- La palabra que se está escribiendo no se marca hasta terminarla: con un espacio, un signo, o al salir de modo Insert.
- No se marcan las siglas en mayúsculas (PDF), lo que lleva números (3D) ni las letras sueltas. Una palabra con guion se revisa por partes.
- La lista se abre debajo de la palabra, o encima si abajo no hay lugar, con las correcciones alineadas con ella. La corrección conserva el formato de la palabra y es un solo paso de deshacer.
- Las correcciones van ordenadas por cercanía a lo tecleado: primero las que están a un solo desliz (una letra de más, de menos o cambiada, o dos vecinas invertidas) y, entre esas, las que conservan la mayúscula o minúscula inicial. La misma palabra recibe siempre la misma lista.
- Tus palabras se guardan en `~/.config/retro-office/words.txt`, una por renglón y en minúsculas, y valen para todos los documentos. Para quitar una se borra su renglón.
- Las marcas son solo de pantalla: no se guardan en el archivo ni salen en el PDF.

**Diccionarios.** Retro Writer usa los diccionarios de hunspell instalados en el sistema, los mismos de LibreOffice:

```
sudo pacman -S hunspell-es_mx hunspell-en_us
```

- Para español toma `es_MX`; si no está, `es_ES`, `es_ANY` o cualquier otro `es_*` (hay un paquete por país). Para inglés, `en_US`, `en_GB` o cualquier otro `en_*`.
- Los busca en `/usr/share/hunspell` y `/usr/share/myspell`, y antes que ahí en las carpetas de la variable `DICPATH`, si existe.
- Con los dos idiomas instalados, el corrector arranca encendido. Si falta uno, arranca apagado y la barra de estado dice qué paquete instalar: con un solo idioma, todo lo escrito en el otro saldría marcado. `:spell` lo enciende de todos modos con el que haya.
- Sin ningún diccionario el programa funciona igual, sin marcas, y al arrancar dice qué instalar.

### Modo Normal

| Tecla | Hace |
|---|---|
| `i` · `a` | Escribir antes del cursor · después del carácter bajo el cursor |
| `o` · `O` | Abrir un párrafo nuevo abajo · arriba, y escribir en él. En una tabla, una fila |
| `h j k l` | Mover el cursor |
| `w` · `b` · `e` | Palabra siguiente · anterior · fin de palabra |
| `0` · `$` | Inicio · fin de la línea |
| `gg` · `G` | Inicio · fin del documento |
| `x` | Borrar el carácter bajo el cursor |
| `v` · `V` | Seleccionar caracteres · párrafos enteros (modo Visual) |
| `yy` · `dd` · `cc` | Copiar · cortar · cambiar el párrafo del cursor |
| `d` · `c` · `y` y un movimiento | Cortar · cambiar · copiar lo que el movimiento recorre: `dw`, `c$`, `yj` |
| `D` · `C` · `Y` | Cortar · cambiar hasta el fin del renglón · copiar el párrafo |
| `]s` · `[s` | Palabra marcada por el corrector: siguiente · anterior |
| `z=` · `zg` | Correcciones para la palabra bajo el cursor · agregarla a tus palabras |
| `Space` | Encender las letras de la cinta y pulsar un botón con su letra |
| `p` · `P` | Pegar después del cursor · en el cursor. Párrafos enteros: debajo · encima |
| `u` · `U` | Deshacer · rehacer |
| `:` | Abrir la línea de comandos. Dentro: ← → Inicio Fin mueven su cursor, Retroceso y Suprimir borran, y ↑ trae la última línea que se ejecutó |

### Modo Insert

| Tecla | Hace |
|---|---|
| Esc | Volver a modo Normal |
| Enter | Párrafo nuevo. En una tabla, bajar a la celda de abajo |
| Retroceso | Borrar antes del cursor |

### Modo Visual

| Tecla | Hace |
|---|---|
| Los movimientos de modo Normal | Extienden la selección |
| `y` · `d` o `x` · `c` | Copiar · cortar · cortar y escribir |
| `p` o `P` | Reemplazar la selección por lo copiado |
| `o` | Saltar al otro extremo |
| `Space` | Las letras de la cinta: `Space b` pone en negrita la selección, que se conserva |
| `v` · `V` | Pasar a seleccionar caracteres · párrafos enteros; la tecla de la forma actual suelta la selección |
| Esc | Soltar la selección |

### En todos los modos

| Tecla | Hace |
|---|---|
| Flechas, Home, End, PageUp, PageDown | Mover el cursor |
| Ctrl+← · Ctrl+→ | Palabra anterior · siguiente |
| Ctrl+Home · Ctrl+End | Inicio · fin del documento |
| Suprimir | Borrar después del cursor |
| Ctrl+Z · Ctrl+Y | Deshacer · rehacer |
| Ctrl+A · Ctrl+C · Ctrl+X · Ctrl+V | Seleccionar todo · copiar · cortar · pegar |
| Ctrl+B · Ctrl+I · Ctrl+U | Negrita · cursiva · subrayado |
| Ctrl+L · Ctrl+E · Ctrl+R · Ctrl+J | Izquierda · centro · derecha · justificado |
| Ctrl+S · Ctrl+O · Ctrl+Q | Guardar · abrir · salir |
| F7 | Ortografía: correcciones para la palabra marcada bajo el cursor, o para la siguiente |
| Tab · Shift+Tab | En una tabla: celda siguiente · anterior |
| Tab · Shift+Tab | En la línea de comandos, al escribir un archivo: completa su nombre · vuelve al anterior de la lista |
| Clic | Colocar el cursor sobre el texto y soltar la selección |
| Clic derecho | Sobre una palabra marcada, abrir sus correcciones |
| Clic en la cinta | Abrir una pestaña, o hacer lo que dice el botón |
| Rueda | Desplazar la vista |

Para cambiar qué hace una tecla, se edita su fila en `crates/retro-writer/src/keymap.rs`.

## Estructura

```
RetroOffice/
├── Cargo.toml                workspace: lista de crates y dependencias
├── crates/
│   ├── retro-core/           documento y maquetación; no sabe de terminales
│   │   └── src/
│   │       ├── page.rs       geometría de la hoja: pulgadas a celdas
│   │       ├── document.rs   párrafos, formatos, tablas, imágenes, posiciones, rangos y cambios reversibles
│   │       ├── picture.rs    lo que se guarda de una imagen (su archivo) o de una fórmula (su texto), y cuánto papel ocupa
│   │       ├── history.rs    historial de cambios: deshacer y rehacer
│   │       ├── layout.rs     ajuste de palabra, alineación, tablas, imágenes, páginas, y el mapa texto ↔ papel
│   │       └── files.rs      escribir archivos sin dejar nunca uno a medias
│   ├── retro-math/           fórmulas: de LaTeX a un dibujo de caracteres; no sabe de terminales ni de documentos
│   │   └── src/
│   │       ├── lib.rs        lo único que usan los demás: `draw`, y el dibujo que devuelve
│   │       ├── parse.rs      lee lo que se tecleó a un árbol de partes
│   │       ├── layout.rs     convierte el árbol en renglones de caracteres
│   │       └── symbols.rs    las tablas de nombres: `\alpha` es α
│   ├── retro-odf/            archivos OpenDocument: .odt y .fodt
│   │   └── src/
│   │       ├── lib.rs        elige el formato por la extensión
│   │       ├── fodt.rs       el XML del documento, para los dos formatos
│   │       ├── fodt/read.rs  lee ese XML y anota lo que no pudo conservar
│   │       ├── odt.rs        empaqueta y desempaqueta el ZIP de un .odt, con sus imágenes
│   │       └── base64.rs     las imágenes como texto, para el .fodt
│   ├── retro-pdf/            exportar a PDF
│   │   └── src/
│   │       └── lib.rs        coloca cada carácter en su celda y cada imagen en su hueco, y escribe el archivo
│   ├── retro-picture/        imágenes como colores; no sabe de terminales
│   │   └── src/
│   │       └── lib.rs        lee PNG y JPEG, endereza las fotos giradas, y da los píxeles: todos para el PDF, y para la pantalla dos por celda o los de verdad
│   ├── retro-spell/          ortografía; no sabe de terminales ni de documentos
│   │   └── src/
│   │       └── lib.rs        encuentra los diccionarios, revisa palabras, propone correcciones y guarda las palabras propias
│   └── retro-writer/         el programa `rwriter`
│       └── src/
│           ├── main.rs       prepara la terminal y corre el bucle de eventos
│           ├── keymap.rs     la tabla de teclas: qué tecla corre qué comando
│           ├── ribbon.rs     las tablas de la cinta: pestañas, botones y dónde cae cada uno
│           ├── app.rs        el estado y lo que hace cada comando
│           ├── view.rs       cómo se dibuja el estado en pantalla
│           ├── graphics.rs   el protocolo gráfico de kitty: entregar las imágenes a la terminal y marcar sus celdas
│           └── clipboard.rs  el portapapeles del sistema: cómo sale lo copiado y cómo entra lo de fuera
└── docs/
```

## Documentos

| Archivo | Contenido |
|---|---|
| `docs/00-estado-del-arte.md` | Antecedentes, proyectos de código abierto, lenguajes y librerías, arquitectura de un editor de terminal, riesgos y recomendación preliminar |
| `docs/01-decisiones.md` | Decisiones tomadas, lo que implica cada una, forma de trabajo, pasos de cada hito con su verificación, y candidatos para lo que sigue |
| `docs/02-teclado.md` | Propuesta del mapa de teclado y ratón, híbrido de Word y vim |

## Alcance de la primera versión de Retro Writer

- Vista de la hoja con regla.
- Cinta de herramientas:
  - **File:** Save, Open (compatibles con `.odt`) y Export PDF. Hechos en los pasos 2.9 y 2.10.
  - **Home:** Bold, Italic y Underline; alineación de párrafo izquierda, derecha, centrada y justificada.
  - **Insert** (segundo proyecto, pedido por Omar al terminar la escritura): tablas, hechas en los pasos 3.1 a 3.3; imágenes, en la hoja desde el paso 3.4, en los archivos desde el 3.5 y con todos sus píxeles en kitty desde el 3.6; fórmulas matemáticas, en la hoja desde el paso 3.7, en los archivos desde el 3.8, más compactas desde el 3.10 y el 3.11, y con su línea para cambiarlas desde el 3.12; el comando `rwriter` y las cuatro terminales (kitty, Ghostty, Konsole y GNOME Terminal) desde el 3.13, y las imágenes con todos sus píxeles también en Konsole desde el 3.14; y Tab completa los nombres de archivo desde el 3.9.
- Ergonomía híbrida: comandos de teclado y ratón.
- Arch Linux primero; se ejecuta escribiendo `rwriter` en la consola.
