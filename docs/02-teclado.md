# Retro Writer — Mapa de teclado y ratón (propuesta v0.1)

**Proyecto Retro Office · Documento 02 · 1 de diciembre de 2026**

Propuesta para discutir y, sobre todo, para probar con las manos. Nada queda cableado: cada tecla es una fila en una tabla, así que cambiar el mapa no toca el resto del programa.

## 1. Qué enseña cada uno

| | Word | vim |
|---|---|---|
| Orden de trabajo | Primero seleccionas, luego actúas | Primero el verbo, luego sobre qué (`d` + `w`) |
| Teclas | Ctrl + letra mnemónica (B, I, U, S) | Letras solas en modo Normal; manos en la fila central |
| Descubrimiento | Todo está a la vista en la cinta; Alt enciende una letra sobre cada botón | Nada está a la vista; se memoriza |
| Escribir | Siempre escribes; no hay modos | Solo en modo Insertar |
| Ratón | Arrastrar para seleccionar, doble y triple clic, botones | Opcional |
| Comandos con nombre | No tiene | Línea `:` (`:w`, `:q`) |
| Su mejor idea | Lo que ves es lo que puedes hacer | Las teclas se combinan como un lenguaje, y `.` repite |
| Su costo | Las manos viajan a Ctrl, flechas y ratón | Curva de entrada; los modos desorientan |

El puente entre ambos ya existe: los editores Kakoune y Helix invirtieron el orden de vim a "selección primero, acción después", que es exactamente el orden de Word. Ese es el orden que adopta Retro Writer para el formato.

## 2. Reglas del mapa

1. **Una acción, un comando con nombre, cuatro puertas.** La negrita es el comando `format.bold`, y se dispara con Ctrl+B, con `Space b`, con `:bold` o con un clic en la cinta. Cambia la puerta, nunca el comportamiento.
2. **Ctrl es Word; las letras solas son vim.** Ctrl + letra hace lo mismo que en Word, en cualquier modo. Las letras solas mandan en modo Normal. Donde chocan, Word se queda con Ctrl y vim conserva sus letras (sección 5).
3. **Selección primero.** El formato se aplica a lo seleccionado y no suelta la selección, para poder encadenar (negrita y luego centrar). Sin selección actúa sobre la palabra bajo el cursor, como en Word. En modo Insertar cambia el estilo de lo que se va a escribir.
4. **La cinta es el menú del teclado.** `Space` en modo Normal enciende una letra sobre cada botón de la cinta, y teclear la letra lo ejecuta. Es el Alt de Word unido a la tecla líder de vim: lo que se hace con el ratón es lo mismo que se teclea.
5. **La misma letra en todas las puertas.** Negrita es la B de Ctrl+B, de `Space b` y de `:bold`. Se aprende una vez.
6. **Sin teclas muertas en lo frecuente.** Con tu distribución US International, `'`, `"`, `` ` ``, `^` y `~` piden una pulsación extra, así que ningún comando frecuente las usa.

## 3. El mapa

Los nombres de comandos y botones van en inglés, como la interfaz.

### 3.1 Capa Word: activa en cualquier modo

| Tecla | Comando | Tecla | Comando |
|---|---|---|---|
| Ctrl+S | Save | Ctrl+B | Bold |
| Ctrl+O | Open | Ctrl+I | Italic |
| Ctrl+P | Export PDF | Ctrl+U | Underline |
| Ctrl+Q | Quit | Ctrl+L | Align left |
| Ctrl+Z | Undo | Ctrl+E | Center |
| Ctrl+Y | Redo | Ctrl+R | Align right |
| Ctrl+A | Select all | Ctrl+J | Justify |
| Ctrl+C / X / V | Copy / Cut / Paste | Esc | Volver a modo Normal |
| F7 | Spelling: correcciones de la palabra marcada, y la siguiente | Tab / Shift+Tab | En una tabla: celda siguiente / anterior |

Movimiento, también en cualquier modo: flechas, Home y End, PageUp y PageDown, Ctrl+← y Ctrl+→ por palabra, Ctrl+↑ y Ctrl+↓ por párrafo. Shift más cualquier movimiento selecciona.

### 3.2 Modo Normal: capa vim

| Grupo | Teclas |
|---|---|
| Moverse | `h j k l` · `w b e` por palabra · `0` y `$` en la línea · `gg` y `G` en el documento · `{` y `}` por párrafo |
| Empezar a escribir | `i a` · `I A` · `o O` |
| Seleccionar | `v` por caracteres · `V` por párrafos completos |
| Editar | `x` · `d`, `c`, `y` más un movimiento (`dw`, `d}`; `dd` borra el párrafo) · `p P` · `u` deshace, `U` rehace · `.` repite |
| Fórmulas | Enter, con el cursor en una fórmula, abre su texto para cambiarlo |
| Ortografía | `]s` y `[s` saltan entre palabras marcadas · `z=` propone correcciones · `zg` agrega la palabra a las propias |
| Cinta | `Space` (3.3) |
| Comandos | `:` (3.4) |

`j` y `k` se mueven por líneas visibles en la hoja, no por párrafos: en un procesador de texto el párrafo ocupa varias líneas.

### 3.3 `Space`: la cinta desde el teclado

```
Space ─┬─ z  y        Undo · Redo                        ┐
       ├─ x  c  v     Cut · Copy · Paste                 │
       ├─ b  i  u     Bold · Italic · Underline          │  pestaña Home
       ├─ l  e  r  j  Left · Center · Right · Justify    │
       ├─ -  1        Bullets · Numbers                  ┘
       ├─ f   File ─┬─ o   Open
       │            ├─ s   Save
       │            ├─ a   Save as
       │            ├─ p   To PDF
       │            ├─ q   Quit
       │            └─ h   volver a la pestaña Home
       └─ n   Insert ─┬─ t   Table
                      ├─ i   Image
                      ├─ m   Math
                      ├─ r   Row (fila nueva)
                      ├─ c   Column (columna nueva)
                      ├─ d   Del row
                      ├─ x   Del column
                      └─ h   volver a la pestaña Home
```

Al pulsar `Space` la cinta muestra una letra debajo de cada botón y espera la siguiente tecla. Así quedó en el paso 2.8:

- La letra es la del atajo con Ctrl cuando lo hay. Las listas usan `-` y `1`, las marcas con que se empiezan al escribir.
- `Space` arranca siempre en la pestaña Home, y al terminar la cinta vuelve a ella: `Space b` y `Space f s` significan siempre lo mismo.
- Esc, otro `Space` o cualquier tecla que no sea una letra de la cinta cancelan, sin hacer nada más. Mayúsculas y minúsculas valen igual.
- No cambia de modo: desde modo Visual la selección se conserva, para encadenar `Space b` y `Space e`.
- Las letras viven en la tabla de la cinta (`ribbon.rs`), junto a cada botón.

### 3.4 Línea de comandos `:`

| Comando | Hace |
|---|---|
| `:w [archivo]` · `:save [archivo]` | Guardar, o guardar con otro nombre |
| `:e archivo` · `:open archivo` | Cargar |
| `:q` · `:q!` · `:wq` | Salir · salir sin guardar · guardar y salir |
| `:export [archivo.pdf]` | Exportar a PDF |
| `:bold` · `:italic` · `:underline` | Formato de carácter |
| `:left` · `:center` · `:right` · `:justify` | Alineación del párrafo |
| `:spell` · `:spell es en` · `:spell off` | Ortografía: encender o apagar · elegir idiomas · apagar |
| `:table 3x4` | Insertar una tabla de 3 columnas y 4 filas |
| `:col` · `:col before` · `:col del` | En una tabla: columna nueva después de la del cursor · antes · quitar la del cursor |
| `:row` · `:row above` · `:row del` | En una tabla: fila nueva debajo de la del cursor · encima · quitar la del cursor |
| `:image foto.png` · `:image foto.png 40` | Insertar una imagen a su tamaño natural · de 40 columnas de ancho |
| `:image 30` · `:image` · `:image del` | En el pie de una imagen: darle 30 columnas de ancho · decir qué es · quitarla |
| `:math x^2` · `:math` · `:math! x^3` · `:math del` | Insertar una fórmula escrita como en LaTeX · en una fórmula: abrir su línea para corregirla, como Enter · escribir otra en su lugar · quitarla |
| `:graphics` · `:graphics blocks` · `:graphics kitty` · `:graphics konsole` · `:graphics auto` | Cómo se dibujan las imágenes en pantalla: decirlo · con medios bloques · con los píxeles, a la manera de kitty y Ghostty · con los píxeles, a la manera de Konsole · según la terminal |
| `:help` · `:help tables` | Abre la ayuda en lugar de la hoja, como en vim · en la parte de las tablas. `j` `k` la recorren; `q`, Esc o `:q` la cierran |

Al escribir un archivo (`:e`, `:w`, `:image`, `:pdf`), Tab completa su nombre: si hay varios escribe hasta donde coinciden y los muestra en la barra de estado, y los Tab siguientes los recorren (Shift+Tab hacia atrás). Los clásicos de vim (`:w`, `:q`) conviven con los nombres completos.

### 3.5 Ratón

| Gesto | Hace |
|---|---|
| Clic | Mueve el cursor; no cambia de modo |
| Arrastrar | Selecciona. Desde modo Normal entra a modo Visual; mientras se escribe, se queda en modo Insertar |
| Doble clic · triple clic | Selecciona la palabra · el párrafo |
| Shift + clic | Extiende la selección hasta ese punto |
| Clic derecho sobre una palabra marcada | Abre sus correcciones; un clic en una la pone |
| Clic en un botón de la cinta | Ejecuta ese comando sobre la selección o el cursor |
| Rueda | Desplaza la vista sin mover el cursor |
| Clic en la regla | Reservado para mover márgenes |

### 3.6 Modos Insertar y Visual

- **Insertar:** todo lo que se teclea es texto. Enter abre un párrafo nuevo. Sigue activa la capa Word completa, de modo que quien viene de Word puede quedarse a vivir en este modo. Shift más un movimiento selecciona sin salir del modo, y lo que se teclea reemplaza la selección.
- **Visual:** los movimientos extienden la selección. `d`, `c` y `y` actúan sobre ella; `Space` y Ctrl dan formato. Esc la suelta.

Hay entonces dos formas de selección, y cada una sigue a su cursor. El cursor de bloque (Normal y Visual) está **sobre** un carácter, así que la selección de modo Visual incluye el carácter bajo el cursor, como en vim. El cursor de barra (Insertar) está **entre** dos caracteres, así que la selección llega hasta la barra, como en Word.

## 4. El mismo trabajo por cuatro caminos

Poner un título en negrita y centrado:

| Camino | Pasos |
|---|---|
| Ratón | Triple clic en el título · clic en **B** · clic en **Center** |
| Estilo Word | Home · Shift+End · Ctrl+B · Ctrl+E |
| Estilo vim | `V` · `Space b` · `Space e` |
| Comandos | `V` · `:bold` · `:center` |

## 5. Choques resueltos

Estas combinaciones significan algo en vim y se entregan a Word, según la regla 2.

| Tecla | En vim | En Retro Writer | Cómo se hace lo de vim |
|---|---|---|---|
| Ctrl+B | Página atrás | Bold | PageUp |
| Ctrl+U | Media página atrás | Underline | PageUp, `{` |
| Ctrl+E · Ctrl+Y | Desplazar una línea | Center · Redo | Rueda del ratón |
| Ctrl+R | Rehacer | Align right | `U` o Ctrl+Y |
| Ctrl+O | Salto anterior | Open | No aplica todavía |
| Ctrl+I | Salto siguiente | Italic | No aplica todavía |
| Ctrl+L | Redibujar | Align left | No hace falta |
| Ctrl+J | Bajar una línea | Justify | `j` |
| Ctrl+V | Selección en bloque | Paste | Fuera del alcance |
| Ctrl+A | Incrementar número | Select all | Fuera del alcance |

## 6. Límites de la terminal

- **Ctrl+I es Tab** en terminales sin el protocolo de teclado de kitty. `Space i` y `:italic` funcionan en todas. Desde el paso 2.4 Retro Writer pregunta al arrancar si la terminal entiende ese protocolo y lo enciende solo en ese caso; con él también se distingue Ctrl+[ de Esc, así que Ctrl+[ quedó asignado a "volver a modo Normal", como en vim.
- **Ctrl+Shift+letra** lo usa kitty para sus propios atajos (copiar, pegar, pestañas). Retro Writer no asigna nada ahí.
- **Portapapeles:** copiar y pegar dentro del programa es directo. Hacia fuera, lo copiado se entrega al portapapeles del sistema por dos vías: la terminal (secuencia OSC 52, que kitty acepta con su configuración de fábrica) y, si están instalados, los programas del escritorio (`wl-copy`, `xclip` o `xsel`). Hacia dentro, una terminal no deja leer el portapapeles sin pedir permiso cada vez; desde el paso 2.12 lo leen esos mismos programas (`wl-paste`, `xclip`, `xsel`), y `p`, `P` y Ctrl+V pegan lo último copiado en cualquier programa. Sin ellos, el texto de fuera sigue entrando con el pegado de la propia terminal: Ctrl+Shift+V en kitty.
- **Selección de la terminal:** como Retro Writer recibe el ratón, la selección propia de kitty se hace con Shift + arrastrar.

## 7. Qué entra en cada paso

| Paso | Teclas y ratón |
|---|---|
| 1.1 (hecho) | `h j k l` y flechas, `0` y `$`, PageUp y PageDown, clic, rueda. `q` sale: es temporal y se retira cuando exista `:q` |
| 1.2 (hecho) | Modo Insertar mínimo: `i`, `a` y Esc. Escribir, Enter, Retroceso y Suprimir. Flechas, Home, End, PageUp y PageDown en ambos modos. El clic coloca el cursor sobre el texto |
| 1.3 (hecho) | La tabla de teclas real (`keymap.rs`). `o O`, `w b e`, `gg G`, `x`. Línea de comandos: `:w [nombre]`, `:w!`, `:q`, `:q!`, `:wq`, con `:save` y `:quit` como nombres largos. Ctrl+S, Ctrl+Q, Ctrl+← y Ctrl+→ por palabra, Ctrl+Home y Ctrl+End. `q` ya no sale |
| 2.1 y 2.2 (hecho) | Abrir: `rwriter archivo`, `:e nombre`, `:e!`, Ctrl+O. Deshacer y rehacer: `u` y `U` en modo Normal, Ctrl+Z y Ctrl+Y en cualquier modo |
| 2.3 (hecho) | Seleccionar: `v`, Shift más cualquier movimiento, Ctrl+A, `o` salta al otro extremo, arrastrar, Shift+clic, doble clic. Portapapeles: `y` `d` `x` `c` `p` `P` y Ctrl+C, Ctrl+X, Ctrl+V. Pegado de la terminal |
| 2.4 (hecho) | Formato: Ctrl+B, Ctrl+I, Ctrl+U y `:bold`, `:italic`, `:underline`. La línea de comandos abierta desde modo Visual conserva la selección. Ctrl+[ vuelve a modo Normal |
| 2.5 (hecho) | Alineación: Ctrl+L, Ctrl+E, Ctrl+R, Ctrl+J y `:left`, `:center`, `:right`, `:justify` |
| 2.6 (hecho) | Listas: `- ` o `* ` y `1. ` o `1) ` al inicio de un párrafo las empiezan mientras se escribe; `:bullets` y `:numbers`. Enter en un punto vacío termina la lista y Retroceso al inicio de un punto le quita la viñeta |
| 2.7 (hecho) | La cinta: un clic en FILE o HOME abre la pestaña, y un clic en un botón corre el mismo comando que su tecla, que va dibujada debajo. Bullets y Numbers son la puerta de ratón de las listas, y Save as la de `:w nombre` |
| 2.8 (hecho) | `Space` en modo Normal y Visual: la cinta desde el teclado. `Space` y la letra del botón (`b i u`, `l e r j`, `- 1`, `z y`, `x c v`); `Space f` abre File (`o s a p q`) y `h` regresa. Con eso las listas tienen teclas: `Space -` y `Space 1` |
| 2.9 y 2.10 (hecho) | Archivos: `:w` y `:e` leen y escriben `.odt` (sin extensión) y `.fodt`. `:pdf [nombre]` y `:pdf!` exportan a PDF, igual que el botón To PDF y `Space f p` |
| 2.11 (hecho) | Párrafos enteros: `V` (y `v` para volver a caracteres), `yy`, `dd`, y `p` · `P` que los pegan debajo · encima. Triple clic |
| 2.12 (hecho) | `p`, `P` y Ctrl+V leen el portapapeles del sistema; copiar y cortar escriben en él |
| 2.13 (hecho) | Operadores: `d`, `c` e `y` más un movimiento (`dw`, `de`, `db`, `d$`, `d0`, `dj`, `dk`, `dG`, `dgg`; también con flechas, Home y End). La misma tecla otra vez es el párrafo: `dd`, `cc`, `yy`. `D` y `C` llegan al fin del renglón; `Y` copia el párrafo |
| 2.14 (hecho) | Ortografía: F7 en cualquier modo abre las correcciones de la palabra marcada y recorre las siguientes; en la lista, `1` a `9` corrigen, `a` agrega la palabra y Esc cierra. En modo Normal y Visual, `]s` y `[s` saltan entre palabras marcadas, `z=` abre la lista y `zg` agrega la palabra. Clic derecho sobre una palabra marcada abre su lista, y un clic en un renglón lo elige. `:spell`, `:spell es en`, `:spell off` |
| 3.1 y 3.2 (hecho) | Tablas: `:table COLUMNAS FILAS`, el botón Table de la pestaña Insert y `Space n t`. Tab y Shift+Tab pasan a la celda siguiente y a la anterior; Tab en la última agrega una fila. Enter baja a la celda de abajo y, desde la última fila, sale de la tabla. En una tabla, `o`, `O`, `dd`, `yy`, `p`, `P`, `V` y `cc` actúan sobre filas |
| 3.3 (hecho) | Columnas y filas de una tabla: `:col`, `:col before` y `:col del`; `:row`, `:row above` y `:row del`. Sus botones en la pestaña Insert: `Space n c`, `Space n x`, `Space n r` y `Space n d`. Los nombres largos `:column`, `:col delete`, `:col after`, `:col left` y `:col right` valen igual |
| 3.4 (hecho) | Imágenes: `:image ARCHIVO [COLUMNAS]`, con `:img` como nombre corto; el botón Image de la pestaña Insert y `Space n i`. En el pie de una imagen, `:image N` cambia su ancho, `:image` dice qué es y `:image del` la quita. Retroceso al inicio del pie y Suprimir al final del renglón de arriba quitan la imagen sin unir los párrafos |
| 3.6 (hecho) | `:graphics` dice cómo se dibujan las imágenes; `:graphics kitty`, `:graphics blocks` y `:graphics auto` lo cambian. No tiene tecla ni botón: se elige una vez |
| 3.7 (hecho) | Fórmulas: `:math FÓRMULA`, el botón Math de la pestaña Insert y `Space n m`. En el pie de una fórmula, `:math` la abre en la línea de comandos como `:math! FÓRMULA` para corregirla, y `:math del` la quita. La línea de comandos tiene cursor: ← → Inicio Fin lo mueven, Suprimir borra, y ↑ trae la última línea ejecutada |
| 3.8 (hecho) | Sin teclas nuevas: `:w`, `:e` y `:pdf` llevan las fórmulas |
| 3.9 (hecho) | Tab y Shift+Tab en la línea de comandos completan el nombre del archivo de `:e`, `:w`, `:image` y `:pdf` |
| 3.10 (hecho) | Sin teclas nuevas: cambia cómo se dibujan las fórmulas en la hoja |
| 3.11 (hecho) | Sin teclas nuevas: los subíndices sin letra pequeña van en versalitas |
| 3.12 (hecho) | Enter en modo Normal, con el cursor en una fórmula, y dos clics sobre su dibujo abren la línea de la fórmula con su texto. Ahí, Enter la cambia y Esc la deja. El botón Math y `Space n m` abren esa línea vacía |
| 3.13 (hecho) | Sin teclas nuevas: el comando es `rwriter archivo.odt`, y el mismo programa corre en kitty, Ghostty, Konsole y GNOME Terminal |
| 3.14 (hecho) | Sin teclas nuevas: las imágenes se ven con todos sus píxeles en Konsole. `:graphics konsole` pide esa manera en otra terminal |
| 3.16 (hecho) | `:help` (o `:h`) abre la ayuda; dentro de ella `j` `k` un renglón, Space y `b` una página, `g` y `G` los extremos, y `q`, Esc o `:q` la cierran |
| Después | Cuentas (`3dd`, `d2w`), repetir con `.`, buscar con `/` |

## 8. Preguntas que se contestan probando

1. ¿`Space` o Alt para encender la cinta, o los dos? **Paso 2.8:** `Space`, elegido por Omar. Alt sola no llega a un programa de terminal.
2. Sin selección, ¿la negrita cae sobre la palabra bajo el cursor (Word) o se exige seleccionar antes (más predecible)? **Paso 2.4:** quedó como en Word. En modo Normal cae sobre la palabra bajo el cursor; mientras se escribe, sobre lo que se va a escribir. Falta confirmarlo con el uso. **Paso 2.8:** decide el carácter bajo el cursor (sobre una letra en negrita, se le quita a toda la palabra), para que el botón encendido de la cinta y la tecla digan lo mismo.
3. ¿`V` selecciona el párrafo (propuesta) o la línea visible? **Paso 2.11:** el párrafo, igual que `dd` y `yy`.
4. Cuando la interfaz se traduzca: Word en español usa Ctrl+N, Ctrl+K y Ctrl+S para negrita, cursiva y subrayado, y Ctrl+G para guardar. Al ser una tabla, un perfil en español es solo otra tabla.
