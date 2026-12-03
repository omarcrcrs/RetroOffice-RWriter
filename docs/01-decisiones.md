# Retro Writer — Decisiones del paso 0

**Proyecto Retro Office · Documento 01 · 1 de diciembre de 2026**

Decisiones tomadas por Omar después de revisar el estado del arte (`00-estado-del-arte.md`). Cambiar cualquiera obliga a revisar las consecuencias anotadas aquí.

## Decisiones

| # | Tema | Decisión | Consecuencia directa |
|---|---|---|---|
| 1 | Lenguaje | Rust con ratatui y crossterm | Un solo binario; ODT y PDF se escriben a mano |
| 2 | Modelo de hoja | Máquina de escribir, con fuente monoespaciada. Confirmado por Omar "por el momento" tras probar los pasos 1.1 y 1.2 | Documento monoespaciado: la celda en pantalla es el carácter en el papel |
| 3 | Teclado | Mapa nuevo, híbrido de Word y vim, con el ratón siempre activo | Un registro único de comandos; diseño en `02-teclado.md` |
| 4 | Formato | ODT nativo con alcance acotado | Ida y vuelta garantizada para documentos creados en Retro Writer; aviso al abrir documentos ajenos |
| 5 | Idioma de la interfaz | Inglés al inicio | Nombres de comandos, botones y mensajes en inglés; la documentación del proyecto sigue en español |
| 6 | Hoja | Carta con márgenes básicos de una pulgada; editables en una versión posterior | Los márgenes son datos del documento (`PageSetup`), no constantes |
| 7 | PDF | Hoja en blanco solo con el texto, como si se hubiera escrito en LibreOffice | El PDF y el `.odt` abierto en LibreOffice deben verse igual |

## Qué implica cada una

### 1. Rust con ratatui y crossterm

Un *workspace* de Cargo con tres módulos (crates):

| Crate | Contenido | Depende de la terminal |
|---|---|---|
| `retro-core` | Modelo del documento, maquetador, comandos, deshacer | No. Se prueba con tests unitarios |
| `retro-odf` | Lectura y escritura de ODT y FODT; exportación a PDF | No |
| `retro-writer` | El binario: interfaz, bucle de eventos, modos | Sí |

`retro-core` y `retro-odf` quedan disponibles para futuras piezas de Retro Office.

Dependencias: `ratatui` (que ya incluye crossterm) y `unicode-width`. Previstas más adelante: `zip` y `quick-xml`.

### 2. Máquina de escribir

- Paso fijo de 10 caracteres por pulgada y 6 líneas por pulgada.
- Hoja Carta: 85 × 66 celdas. Con márgenes de una pulgada: 65 columnas × 54 líneas de texto.
- Regla en pulgadas, porque una pulgada son exactamente 10 columnas.
- En el ODT el texto se guarda con Liberation Mono de 12 puntos, que tiene las mismas medidas que Courier New, con interlineado fijo de 12 puntos, para que LibreOffice parta líneas y páginas donde lo hace Retro Writer.
- El justificado se calcula al maquetar y no se guarda como espacios; en el ODT viaja como `fo:text-align="justify"`.

### 3. Teclado híbrido con ratón

- Diseño completo en `02-teclado.md`. Regla central: Ctrl + letra hace lo mismo que en Word en cualquier modo; las letras solas son de vim en modo Normal.
- Modos Normal, Insertar y Visual, más línea de comandos con dos puntos.
- Atajo de teclado, botón de la cinta, clic y línea de comandos invocan el mismo comando con nombre.
- Se activa el protocolo de teclado de kitty para distinguir Ctrl+I de Tab.

### 4. ODT nativo con alcance acotado

- Subconjunto soportado: párrafos; tramos con negrita, cursiva y subrayado; alineación de párrafo; tamaño de hoja y márgenes.
- Al abrir un `.odt` con contenido fuera del subconjunto (tablas, imágenes, estilos con nombre), se muestra lo que se entiende y se avisa. Guardar encima pide confirmación y ofrece "Guardar como".
- Durante el desarrollo se trabaja con ODT plano (`.fodt`), legible y comparable con `diff`. El ZIP de `.odt` se añade después.
- Estado: Retro Writer **guarda** `.fodt` (paso 1.4) y los **abre** (paso 2.1), incluidos los que LibreOffice vuelve a guardar. Al abrir un archivo con contenido que no puede conservar, lo avisa, marca el documento como `[partial]` y se niega a guardar encima sin `:w!`.
- Paso 2.9: Retro Writer guarda y abre también el `.odt` comprimido, que pasa a ser el formato cuando no se teclea extensión. El `.fodt` sigue disponible con solo escribirla.

### 7. PDF

- Generador propio con la fuente Courier estándar: cada carácter se coloca a 7.2 puntos por columna y 12 puntos por fila.
- Sin nada de la interfaz: ni regla, ni marcas de esquina, ni sombra. Solo la hoja y el texto.
- En el modelo máquina de escribir, "como en LibreOffice" significa como un documento de Writer en fuente monoespaciada. Desde el paso 1.4 esto ya se puede ver: el `.fodt` que guarda Retro Writer, abierto en LibreOffice, es esa hoja en blanco con el texto. El PDF propio deberá verse igual.

## Decisiones tomadas al construir

Detalles que no estaban en las decisiones iniciales y que el código ya asume.

| Paso | Decisión | Motivo |
|---|---|---|
| 1.2 | Un párrafo es una fila de caracteres, uno por celda. No hay "tramos" guardados: cuando llegue el formato, cada carácter llevará su estilo, y los tramos de ODT se calcularán al guardar agrupando vecinos con el mismo estilo | En el modelo máquina de escribir editar se reduce a insertar y quitar de una lista; con tramos habría que partirlos y unirlos en cada tecla |
| 1.2 | Solo se aceptan caracteres que ocupan exactamente una celda. Letras acentuadas y eñes entran; tabuladores, emoji, caracteres asiáticos y acentos combinados se ignoran por ahora | Mantiene cierta la regla "un carácter, una celda" mientras no exista manejo de anchos |
| 1.2 | Los espacios al final de una línea partida se quedan en esa línea aunque rebasen el margen, sin dibujarse | Es lo que hace Word, y evita que una línea empiece con espacios |
| 1.2 | Una posición que cae justo en un salto de línea pertenece al inicio de la línea de abajo | Hace única la relación entre posición en el texto y celda en el papel |
| 1.2 | El maquetado se recalcula completo después de cada edición | Simple y suficiente para documentos normales; se hará incremental cuando se note |
| 1.2 | En modo Normal el cursor es un bloque que dibuja el programa; en Insertar es la barra de la terminal, con el color de la tinta fijado por el programa | En el video de la prueba, el cursor de kitty casi no se distinguía sobre el papel |
| 1.2 | Entró un modo Insertar mínimo (`i`, `a`, Esc), adelantado del paso 1.3 | Sin él no se podía escribir |
| 1.3 | Las teclas viven en una tabla (`keymap.rs`): cada fila dice modo, teclas y comando. El resto del programa no conoce teclas concretas | Es la regla "una acción, un comando" del mapa de teclado; cambiar una tecla es cambiar una fila |
| 1.3 | `q` ya no sale. Se sale con `:q` o Ctrl+Q, y ambos se niegan si hay cambios sin guardar (`:q!` los descarta) | Evita perder texto por una tecla |
| 1.3 | Ctrl+S sin nombre de archivo abre la línea de comandos con `:w ` ya escrito | Une el atajo de Word con la sensación de escribir comandos |
| 1.3 | Una "palabra" para `w`, `b`, `e` y Ctrl+flechas es un tramo sin espacios. `G` va al final del texto | Lo más simple que se comporta bien en prosa; la puntuación pegada a la palabra viaja con ella |
| 1.4 | Guardar nunca reemplaza un archivo que esta sesión no escribió, salvo con `:w!` | Como todavía no se abren archivos, cualquier archivo existente es ajeno |
| 1.4 | Se guarda en un archivo temporal que luego se renombra | Un fallo a medio guardado no deja un documento dañado |
| 1.4 | En el archivo, los márgenes derecho e inferior llevan 0.01 pulgadas menos que los del documento | Medido con LibreOffice 24.2: 65 caracteres de Liberation Mono miden 6.501 pulgadas, y en una línea de 6.5 exactas LibreOffice solo acomoda 64. Esa holgura es un décimo de celda: no cambia cuántas celdas caben |
| 1.4 | Interlineado fijo de 12 puntos y control de viudas y huérfanas apagado | Medido: con el interlineado normal de la fuente caben 47 líneas por hoja en lugar de 54. Las viudas y huérfanas moverían líneas entre páginas por su cuenta |
| 1.4 | Los espacios dobles, iniciales y finales se escriben como elementos `<text:s/>` | OpenDocument, como HTML, junta varios espacios en uno y descarta los iniciales |
| 2.1 | Al leer un archivo, todo lo que el lector no reconoce como inofensivo cuenta como pérdida: formato, tablas, imágenes, listas, encabezados, notas, campos, fuentes distintas a la de máquina de escribir | Es la defensa contra el riesgo principal del proyecto: destruir un documento ajeno al guardarlo |
| 2.1 | Los estilos que LibreOffice añade solo para llevar sus números de revisión no cuentan como formato | Sin esto, cualquier archivo que pase por LibreOffice quedaría marcado como parcial aunque no haya perdido nada |
| 2.1 | Un documento abierto con pérdidas no se guarda encima con `:w` ni con Ctrl+S: hace falta `:w!`. Guardarlo con otro nombre siempre se puede | El original queda intacto salvo decisión explícita |
| 2.1 | Los márgenes del archivo se escriben a partir de la rejilla de celdas, y al leer se deduce cuántos caracteres y líneas acomoda LibreOffice en el área de texto | Abrir y guardar muchas veces no mueve los márgenes; sin esto la holgura de 0.01 pulgadas se iría acumulando. Consecuencia visible: una hoja Carta de otro programa con márgenes de exactamente 1 pulgada se lee con 64 columnas y no 65, porque eso es lo que LibreOffice acomoda en ella con esta fuente |
| 2.1 | Las reglas de espacios al leer son las de LibreOffice, comprobadas caso por caso con LibreOffice 24.2 | La especificación deja dudas (por ejemplo, un espacio después de `<text:s/>` se conserva) |
| 2.1 | Abrir un nombre que no existe crea un documento vacío con ese nombre, como en vim | Permite `rwriter carta` para empezar un archivo nuevo |
| 2.2 | Deshacer guarda cambios, no copias del documento: cada edición es uno de cuatro cambios (insertar, quitar, partir párrafo, unir párrafos) y cada uno tiene su inverso | El historial de un documento largo ocupa poco, y deshacer es exacto por construcción |
| 2.2 | Un paso de deshacer es una racha de escritura. La racha termina al mover el cursor, hacer clic, cambiar de modo, guardar o terminar un párrafo con Enter. Las correcciones con Retroceso forman parte de la racha | Un `u` deshace una cantidad razonable, ni una letra ni toda la sesión |
| 2.2 | La marca `[+]` se apaga si al deshacer o rehacer se vuelve exactamente al texto guardado | La marca dice si el documento difiere del archivo, no si "se tocó" |
| 2.3 | Dos formas de selección, según el cursor: en modo Visual (cursor de bloque) incluye el carácter bajo el cursor; en modo Insert (cursor de barra) llega hasta la barra | Cada una es la que su público espera: `ve` toma la palabra entera como en vim, y Shift+flecha selecciona entre dos puntos como en Word |
| 2.3 | Seleccionar con Shift o arrastrar mientras se escribe no saca de modo Insert, y lo que se teclea reemplaza la selección | La promesa del mapa de teclado: quien viene de Word puede vivir en modo Insert. En modo Visual las letras son comandos |
| 2.3 | Al final de un párrafo el cursor está sobre el salto de párrafo, y seleccionarlo lo incluye: cortarlo une los párrafos | Es lo que hace `v$` en vim y lo que hace Word al seleccionar la marca ¶ |
| 2.3 | Cortar, pegar y reemplazar una selección son un solo paso de deshacer cada uno | Un `u` devuelve el texto entero, no letra por letra |
| 2.3 | Borrar una selección y pegar se construyen con los mismos cuatro cambios reversibles del paso 2.2, sin tipos nuevos | Deshacer sigue siendo exacto por construcción. Medido en un documento de 112 páginas, con la compilación de depuración: cortar todo tarda 39 ms y pegarlo 37 ms |
| 2.3 | El portapapeles del sistema se escribe por la terminal (OSC 52) y se lee con el pegado de la terminal. Ctrl+V pega lo último copiado dentro de Retro Writer | Sin dependencias ni programas externos, y funciona también por SSH. La lectura directa del portapapeles exigiría `wl-paste` o una librería gráfica: queda como candidato |
| 2.3 | Antes de escribir el portapapeles se envía una orden de vaciarlo | En kitty, según la versión y la opción `clipboard_control`, las órdenes sucesivas pueden unirse en vez de reemplazarse; la orden de vaciar es estándar y las demás terminales la entienden igual |
| 2.3 | Al pegar, un tabulador se vuelve un espacio y los caracteres que no ocupan una celda (emoji, chino, japonés) se dejan fuera, con un aviso que dice cuántos | El modelo de máquina de escribir no puede guardarlos todavía; avisar evita perderlos en silencio |
| 2.3 | `p` pega después del carácter bajo el cursor y `P` o Ctrl+V pegan en el cursor. Todo lo copiado se pega como texto corrido, también cuando son párrafos enteros | El pegado "por líneas" de vim llega junto con `V`, `dd` y `yy` |
| 2.4 | Cada carácter lleva su formato (negrita, cursiva, subrayado) en una lista paralela al texto | En la fuente de máquina de escribir las letras negritas y cursivas miden lo mismo que las normales: dar formato nunca mueve el texto ni los saltos de línea |
| 2.4 | Dar formato es un quinto cambio reversible ("cambiar el formato de un carácter"), y los cambios de insertar y quitar recuerdan el formato del carácter | Deshacer devuelve el texto con el aspecto que tenía, y sigue siendo exacto por construcción |
| 2.4 | Cada comando enciende o apaga: si toda la selección ya tiene el formato se lo quita, y si lo tiene solo una parte se lo da a toda. La selección se conserva | Es la regla de Word, y permite encadenar negrita y subrayado sin volver a seleccionar |
| 2.4 | Sin selección: en modo Normal actúa sobre la palabra bajo el cursor; en modo Insert, sobre lo que se va a escribir | Cada modo actúa sobre lo que su cursor señala: el bloque está sobre una palabra, la barra está donde irá el texto nuevo |
| 2.4 | El texto nuevo toma el formato del carácter anterior. Retroceso y Enter conservan el formato con el que se venía escribiendo, y teclear sobre una selección toma el de su primer carácter | Corregir una letra o empezar otro párrafo no debe obligar a pulsar Ctrl+B de nuevo |
| 2.4 | El portapapeles propio guarda los formatos; al del sistema va solo el texto, y el texto que llega de fuera toma el formato del lugar donde cae | Una terminal solo transporta texto plano |
| 2.4 | En el archivo, cada combinación de formatos usada es un estilo de texto (`RwBold`, `RwBoldItalic`…) y el texto con formato va en `<text:span>` | Es la forma estándar de OpenDocument y la que LibreOffice conserva al volver a guardar |
| 2.4 | Al leer, un estilo vale por lo que dice él más lo que dicen los estilos en que se basa, y un estilo de párrafo puede dar formato a todo el párrafo | LibreOffice guarda un párrafo entero en negrita como estilo de párrafo, y pandoc marca la negrita con un estilo con nombre ("Strong Emphasis"). Lo que un estilo diga además de los tres formatos (color, tamaño) se avisa como "other character formatting" |
| 2.4 | La holgura a lo ancho del área de texto pasa de 0.01 a 0.05 pulgadas (margen derecho de 0.95 en el archivo) | Medido con LibreOffice 24.2: una línea llena que termina en cursiva necesita cerca de un punto más, por la inclinación de la última letra. Las líneas de 65 caracteres caben con cualquier holgura entre 0.02 y 0.09, y con 0.10 empieza a caber un carácter 66 |
| 2.4 | Al arrancar se pregunta a la terminal si entiende el protocolo de teclado de kitty, y solo entonces se enciende | Es lo que permite distinguir Ctrl+I de Tab. En las demás terminales nada cambia y la cursiva se da con `:italic` |
| 2.4 | La línea de comandos abierta desde modo Visual conserva la selección, y al terminar vuelve a modo Visual | Para que `:bold` actúe sobre lo seleccionado, como promete el mapa de teclado |
| 2.5 | Cada párrafo lleva su alineación, y alinear es un sexto cambio reversible | Como el formato de carácter: deshacer es exacto por construcción |
| 2.5 | La alineación no cambia dónde se cortan las líneas, solo dónde se coloca cada una | Los saltos de línea y de página siguen siendo los mismos que en LibreOffice con cualquier alineación |
| 2.5 | Justificado por celdas: las celdas sobrantes se reparten entre los huecos de la línea, de forma pareja y empezando por un extremo distinto en líneas alternas. La última línea no se estira | Es la justificación de máquina de escribir. Alternar el extremo evita que los huecos anchos de líneas seguidas formen "ríos" blancos |
| 2.5 | En una línea centrada con espacio impar, la celda sobrante va a la izquierda | Medido: es lo que queda más cerca de donde la pone LibreOffice (a 0.26 celdas como máximo) |
| 2.5 | Los espacios al final de una línea cortada cuelgan en el margen y no cuentan para alinear; los del final del párrafo sí cuentan | Medido con LibreOffice 24.2, que hace exactamente eso |
| 2.5 | Las teclas piden una alineación y, si todos los párrafos ya la tienen, los devuelven a la izquierda | Es lo que hace Word, y es la misma regla que la de negritas |
| 2.5 | Enter da al párrafo nuevo la alineación del que se parte | Como en Word y LibreOffice |
| 2.5 | Al unir dos párrafos queda la alineación del primero. Si lo borrado empieza justo al inicio de un párrafo (una línea vacía, un título entero), queda la del último | Es la regla de LibreOffice: borrar una línea no debe cambiar cómo se ve el texto de abajo |
| 2.5 | Al pegar, un párrafo conserva su alineación solo si llega entero: copiado con su salto y sin quedar unido a texto que ya estaba. El texto de otros programas toma la del lugar donde cae | El texto de alrededor nunca cambia de alineación por pegar en medio de él |
| 2.5 | En el archivo, cada alineación usada es un estilo de párrafo (`RwCenter`, `RwRight`, `RwJustified`) con `fo:text-align` | Es la forma estándar de OpenDocument; LibreOffice la conserva y escribe los mismos valores |
| 2.5 | En LibreOffice el borde derecho de las líneas alineadas a la derecha o justificadas queda media celda más allá del de Retro Writer | Es la holgura de 0.05 pulgadas del paso 2.4, que LibreOffice cuenta como parte del renglón. Quitarla haría que las líneas llenas volvieran a cortarse distinto |
| 2.6 | Ser punto de una lista es parte del estilo del párrafo, junto con la alineación. El cambio reversible de alinear pasa a ser "cambiar el estilo de un párrafo" | Todo lo que ya valía para la alineación (Enter, unir, borrar, pegar, deshacer) vale igual para las listas sin escribirlo dos veces |
| 2.6 | Los números no se guardan: se calculan al disponer el texto. Los puntos numerados seguidos cuentan desde 1 y cualquier otro párrafo reinicia la cuenta | No hay números que mantener al insertar, borrar o mover puntos |
| 2.6 | El texto de un punto empieza 5 celdas adentro (media pulgada). La viñeta o el número termina una celda antes del texto, alineado por la derecha | Los puntos de los números quedan en columna (` 9.` y `10.`), y caben hasta 999 puntos |
| 2.6 | En un punto centrado o a la derecha, la viñeta va pegada al texto y no al margen | Medido: es donde la pone LibreOffice |
| 2.6 | Las listas se empiezan escribiendo `- `, `* `, `1. ` o `1) ` al inicio de un párrafo. Es un paso propio de deshacer, que devuelve las marcas tal como se teclearon | Es la forma más natural con teclado y es la que usan Word y LibreOffice; deshacer es la salida cuando las marcas eran texto |
| 2.6 | Enter en un punto vacío termina la lista, y Retroceso al inicio de un punto le quita la viñeta antes de unir párrafos | Como en Word y LibreOffice |
| 2.6 | En el archivo, cada racha de puntos es un `<text:list>` con estilo `RwBullets` o `RwNumbers`, y la viñeta se pide en la fuente de máquina de escribir | Medido con LibreOffice 24.2: viñetas, números y texto caen en las mismas celdas que en Retro Writer, y caben los mismos 60 caracteres por línea |
| 2.6 | Al leer, una lista se conserva sin pérdida si es de un nivel y tiene viñetas o números 1, 2, 3 desde 1. Lo demás (niveles, letras, otra numeración, puntos con varios párrafos, dos listas numeradas pegadas) se avisa como `list details` | Se conserva lo que el modelo puede representar y se avisa del resto, como con el formato |
| 2.7 | La cinta ocupa tres renglones: los nombres de las pestañas en la barra de título, y dos renglones con los botones y, debajo de cada uno, la tecla que hace lo mismo | Es el diseño "Neo-retro" que eligió Omar entre tres. La cinta enseña el teclado, como las plantillas de teclas de WordPerfect y los menús de teclas de los editores modernos |
| 2.7 | Paleta azul marino con un solo color vivo, el azul de lo que está encendido. Las teclas van en un azul suave, un tono por debajo de los rótulos. El ámbar queda solo en la insignia del modo Normal | Pedidos de Omar: base azul, y en lugar de letras naranjas algo más sobrio y menos contrastante. Todos los textos se midieron con un contraste de 4.5 a 1 o más |
| 2.7 | Las pestañas y los botones son tablas en `ribbon.rs`. Cada botón nombra el comando que corre, que es el mismo de su tecla | Un clic y una tecla no pueden hacer cosas distintas, y añadir un botón es añadir una fila |
| 2.7 | Un botón está encendido cuando un clic lo apagaría: toda la selección (o la palabra del cursor) tiene el formato; todos los párrafos tocados tienen esa alineación o son de esa lista | El botón dice qué va a pasar al pulsarlo, no solo qué hay bajo el cursor |
| 2.7 | Un botón sin sobre qué actuar se dibuja atenuado, pero el clic se atiende y la barra de estado dice por qué. "To PDF" está a la vista, atenuado, hasta que exista | Un botón que no responde parece un programa colgado; uno que explica, enseña |
| 2.7 | Un clic en un botón con la línea de comandos abierta la cancela y hace lo del botón. Cambiar de pestaña no la toca | Equivale a pulsar Esc y después la tecla |
| 2.7 | Con menos de 108 columnas los rótulos se acortan, y lo que aun así no cabe no se dibuja: nunca medio botón. Con menos de 16 renglones la cinta se oculta | En 80 columnas cabe todo. En una ventana baja los renglones valen más como hoja |
| 2.7 | Las listas y "guardar como" pasan a ser comandos como los demás; antes solo tenían nombre para la línea de comandos | La cinta los necesita, y quedan listos para recibir una tecla |
| 2.8 | `Space`, en modo Normal y Visual, convierte la cinta en menú: cada botón muestra una letra debajo y teclearla lo pulsa. No es un modo nuevo: al terminar se sigue en el modo en que se estaba, con la selección intacta | Es lo que Omar eligió para usar la cinta desde el teclado: el Alt de Word unido a la tecla líder de vim. Lo que se ve es lo que se teclea |
| 2.8 | La letra de cada botón está en la tabla de la cinta, junto al botón. Donde hay atajo con Ctrl es la misma letra (`b` de Ctrl+B); las listas usan `-` y `1`, las marcas con que se empiezan al escribir | Regla 5 del mapa de teclado: la misma letra en todas las puertas. Una prueba vigila que ninguna letra se repita ni choque con las de las pestañas |
| 2.8 | `Space` arranca siempre en la pestaña Home; `f` abre File y `h` regresa, sin cerrar el menú. Al pulsar un botón o cancelar, la cinta vuelve a Home | `Space b` y `Space f s` significan siempre lo mismo, sin importar qué pestaña se dejó abierta con el ratón. Home es la pestaña útil mientras se escribe |
| 2.8 | Cualquier tecla que no sea una letra de la cinta cierra el menú y no hace nada más. Mayúsculas y minúsculas valen igual | Una regla sola, fácil de recordar. Lo segundo, porque en el video de prueba Omar escribe las mayúsculas con Bloq Mayús |
| 2.8 | Sin selección, en modo Normal, el formato lo decide el carácter bajo el cursor y se aplica a toda su palabra. Antes se miraba la palabra entera, y si solo una parte tenía el formato se le daba a toda | Lo descubrió el botón Bold: sobre "**Negritas**," no se encendía, porque la coma forma parte de la palabra y no es negrita; y Ctrl+B había que pulsarlo dos veces para apagarla. Ahora el botón encendido, la letra de la barra de estado y lo que hace la tecla dicen lo mismo. Con selección sigue la regla de Word del paso 2.4 |
| 2.9 | Un `.odt` es el mismo XML del `.fodt` repartido en archivos dentro de un ZIP: `content.xml` (el texto y sus estilos), `styles.xml` (la hoja y los estilos generales), `meta.xml` y la lista de archivos. El escritor y el lector son los mismos para los dos formatos | Lo que ya estaba medido contra LibreOffice (saltos de línea, márgenes, listas, pérdidas) vale igual para el `.odt` sin volver a escribirlo |
| 2.9 | El archivo `mimetype` va primero y sin comprimir, y todas las entradas llevan una fecha fija | Lo primero lo exige el formato: así cualquier programa reconoce el archivo por sus primeros bytes. Lo segundo hace que guardar dos veces el mismo documento dé exactamente los mismos bytes |
| 2.9 | Para el ZIP se usa la librería `zip`, solo con compresión "deflate" | Es la librería habitual en Rust y lee los ZIP de cualquier programa. Pide Rust 1.89 o posterior |
| 2.9 | Sin extensión se guarda `.odt`. Al abrir sin extensión se busca primero `nombre.odt` y después `nombre.fodt` | El `.odt` es lo que el resto del mundo espera de un procesador de texto. Los `.fodt` que Omar ya tenía se siguen abriendo con el mismo nombre de siempre |
| 2.9 | Al leer un `.odt`, un estilo del texto gana sobre uno de la hoja con el mismo nombre | LibreOffice numera sus estilos automáticos (P1, P2…) por separado en cada archivo del paquete: el P1 de `styles.xml` es de un encabezado, no del texto |
| 2.9 | Un `.odt` con macros o firmas digitales se abre avisando de ellas como contenido que no se conserva; uno con contraseña no se abre | Es la misma regla de siempre: no destruir en silencio lo que otro programa guardó |
| 2.10 | El PDF lo escribe un generador propio (crate `retro-pdf`) con las cuatro fuentes Courier que todo visor trae. Cada carácter va en su celda: 7.2 puntos de ancho por 12 de alto | Era la decisión 7. Courier mide exactamente una celda por carácter, así que no hay nada que medir ni fuente que incrustar: un documento de una página pesa 2 kB |
| 2.10 | La línea base de cada renglón va a 9.6 puntos de su borde superior, y el subrayado a 1.9 puntos bajo ella con 0.8 de grosor | Medido en los PDF que hace LibreOffice 24.2 de nuestros archivos, para que los dos PDF de un documento tengan el texto en el mismo sitio |
| 2.10 | Un carácter que Courier no tiene (letras griegas, flechas) sale como `?` y el aviso dice cuántos fueron | Las fuentes incorporadas solo cubren Europa occidental. Avisar es mejor que perderlos en silencio; incrustar una fuente completa queda como candidato |
| 2.10 | Exportar no guarda ni cambia el nombre del documento, y exporta lo que hay en pantalla aunque no esté guardado | El PDF es una copia para enviar o imprimir; el documento sigue siendo el `.odt` |
| 2.10 | Un PDF que ya existía solo se reemplaza con `:pdf!`, salvo que sea el que este mismo documento exportó en la sesión. Un PDF no puede llamarse `.odt` ni `.fodt` | La misma prudencia que con `:w`: no pisar un archivo ajeno por accidente, y que exportar nunca pueda destruir el documento |
| 2.11 | Lo que vim hace con una línea (`V`, `dd`, `yy`) aquí se hace con un párrafo | En vim una línea llega hasta el salto de línea, aunque se vea partida en varios renglones; el párrafo es exactamente eso. Y es la unidad que tiene estilo propio: alineación y lista |
| 2.11 | Un párrafo copiado entero viaja con su alineación, su lista y sus formatos, y al pegarlo no cambia los párrafos vecinos. `dd` y `p` mueven un título centrado o un punto de una lista sin deshacerlos | Es para lo que sirve cortar por párrafos. El núcleo tiene funciones propias para quitar, copiar e insertar párrafos enteros, porque las de rangos de caracteres deciden los estilos con otra regla |
| 2.11 | El portapapeles recuerda si lo copiado fue por párrafos. `p` los pone debajo y `P` encima; mientras se escribe, Ctrl+V los pone en el cursor con su salto, como Word | Cada mitad del teclado se comporta como su modelo: vim en modo Normal, Word al escribir |
| 2.11 | `V` no es un modo nuevo sino una forma de la selección de modo Visual; `v` y `V` cambian de una a otra, y la insignia dice `V-LINE` | Todo lo que ya actuaba sobre una selección (formatos, alineación, listas, la cinta, `Space`) sirve sin tocarlo |
| 2.11 | `dd` en el único párrafo deja uno vacío y sin estilo; sobre un párrafo vacío, lo quita | Un documento siempre tiene al menos un párrafo |
| 2.11 | Triple clic selecciona el párrafo: como `V` en modo Normal, y su texto mientras se escribe | El gesto de ratón de la misma idea, pendiente desde el paso 2.3 |
| 2.11 | No hay todavía operadores con movimiento (`dw`, `d$`) ni cuentas (`3dd`) | Omar pidió `V`, `dd` y `yy`. Lo otro necesita un mecanismo distinto en la tabla de teclas y queda como candidato |
| 2.12 | El portapapeles del sistema se lee con los programas del escritorio: `wl-paste` en Wayland, `xclip` o `xsel` en X11. Para escribir se usan esos mismos programas y, además, la terminal (OSC 52) | Leer por la terminal no sirve: kitty pide permiso cada vez. Es lo que hace Neovim. Escribir por las dos vías cubre también las terminales sin OSC 52 y las sesiones por SSH |
| 2.12 | `p`, `P`, Ctrl+V y el botón Paste pegan lo del portapapeles del sistema, salvo que sea justo lo último que copió Retro Writer: entonces se pega la copia propia, que tiene formatos y estilos | Así lo más reciente gana siempre, venga de donde venga, y lo propio no pierde el formato por dar la vuelta por el sistema |
| 2.12 | El texto de fuera que termina en salto de línea entra, en modo Normal, como párrafos enteros con el estilo del párrafo del cursor | Es como vim marca las líneas completas. Pegadas dentro de una lista, salen como puntos de la lista |
| 2.12 | Un programa de portapapeles que tarde más de medio segundo se corta, y si no hay ninguno instalado todo sigue como antes | El editor no puede quedarse colgado por un programa ajeno, y no debe exigir instalar nada |
| 2.13 | `d`, `c` e `y` son operadores: en modo Normal esperan un movimiento. El operador queda en espera y el movimiento es cualquier comando de movimiento de la tabla de teclas, que no cambió de forma | Todo movimiento, presente o futuro, sirve a los tres operadores sin escribir una fila por combinación: `dw`, `d` y End, `y` y Ctrl+→. `dd`, `yy` y `cc` dejaron de ser filas: son la regla "la misma tecla otra vez es el párrafo" |
| 2.13 | Las reglas son las de vim, con párrafo donde vim dice línea: `j`, `k`, `gg` y `G` toman párrafos enteros; `w` se detiene al final del párrafo y nunca une dos; `cw` sobre una palabra equivale a `ce`; `e` y `$` incluyen el carácter al que llegan | Es lo que la mano de quien usa vim espera. Unir párrafos por accidente con `dw` cambiaría alineaciones y listas |
| 2.13 | `0` y `$` con un operador llegan al borde del renglón que se ve en la hoja, no del párrafo | Es lo que esas teclas ya hacían al moverse. Para el párrafo entero están `dd` y `cc` |
| 2.13 | Esc, un clic, un pegado o cualquier tecla que no sea un movimiento cancelan el operador sin hacer nada, y mientras espera su letra se ve en la barra de estado | Un operador a medias no debe quedarse esperando a escondidas ni tragarse la tecla siguiente como si fuera texto |
| 2.13 | Sin cuentas todavía (`3dd`, `d2w`) | Necesitan que los dígitos se acumulen antes del comando, y `0` ya es un movimiento. Queda como candidato |
| 2.14 | La ortografía se revisa con la librería `spellbook` y los diccionarios de hunspell instalados en el sistema | `spellbook` es hunspell reescrito en Rust: no hay que compilar ni enlazar código en C, y el programa sigue siendo un solo binario. Los diccionarios son los mismos de LibreOffice, se instalan con `pacman` y no se incrustan: pesan megabytes y cada uno tiene su licencia |
| 2.14 | Un crate nuevo, `retro-spell`, que no sabe de terminales ni de documentos: recibe palabras y contesta | Como `retro-odf` y `retro-pdf`. Lo podrá usar cualquier otra pieza de la suite |
| 2.14 | Español e inglés a la vez: una palabra está bien si cualquiera de los dos diccionarios la tiene | Omar pidió los dos. Así no hay que decirle al programa en qué idioma está cada párrafo. El costo: un error que resulta ser una palabra válida del otro idioma no se marca |
| 2.14 | Para cada idioma se toma el primer diccionario que haya de una lista de preferencia (`es_MX`, `es_ES`, `es_ANY`, cualquier `es_*`; `en_US`, `en_GB`, cualquier `en_*`), y `:spell` acepta otro por su nombre | Arch reparte el español en un paquete por país. La preferencia es un supuesto que se cambia en una línea de `retro-spell` |
| 2.14 | Al arrancar, el corrector se enciende solo si están los dos idiomas. Si falta uno, queda apagado y la barra de estado dice qué instalar; `:spell` lo enciende con el que haya | Con un solo diccionario, todo lo escrito en el otro idioma saldría subrayado: peor que no tener corrector |
| 2.14 | No se marcan la palabra que se está escribiendo, las siglas en mayúsculas, lo que lleva números ni las letras sueltas | Una palabra a medias siempre está "mal", y un subrayado que aparece y desaparece con cada tecla distrae. Lo demás casi nunca es un error |
| 2.14 | Las correcciones se ordenan por cercanía a lo tecleado (cuántos deslices las separan: una letra de más, de menos, cambiada, o dos vecinas invertidas) y, a igual cercanía, primero las que conservan la mayúscula o minúscula inicial | Cada diccionario propone en su idioma sin saber cuál se quiso. Sin ordenar, la primera propuesta para "jumsp" era la del español ("juma") y "jumps" quedaba segunda |
| 2.14 | Las palabras de cada diccionario se guardan siempre en el mismo orden | La librería las reparte al azar en cada arranque, y con eso cambiaba la lista de correcciones de una sesión a otra. El número 1 tiene que ser siempre la misma palabra |
| 2.14 | La lista de correcciones se abre en un panel debajo de la palabra (encima si no hay lugar), con un número por renglón y un último renglón, `a`, que agrega la palabra | En 100 columnas nueve propuestas no caben en la barra de estado. Con ese último renglón la lista existe aunque no haya propuestas, y aceptar una palabra queda a una tecla o a un clic |
| 2.14 | Tres juegos de teclas: F7, como en Word y LibreOffice, que además recorre todas las palabras marcadas; `]s`, `[s`, `z=` y `zg`, como en vim; y el clic derecho sobre la palabra | El teclado híbrido de la decisión 3. F7 funciona en cualquier modo; las de vim, en modo Normal y Visual |
| 2.14 | La marca es un subrayado de color rojo, recto | kitty y las terminales actuales dan color al subrayado. No es ondulado, como en Word, porque ratatui no maneja estilos de subrayado. En una terminal sin color de subrayado se ve como un subrayado normal |
| 2.14 | Las palabras propias se guardan en `~/.config/retro-office/words.txt` (o bajo `XDG_CONFIG_HOME`), en minúsculas y una por renglón | Una sola lista para todos los documentos y para toda la suite, que se puede editar a mano. Es el primer archivo de configuración del proyecto |
| 2.14 | Las marcas son de pantalla: ni el archivo ni el PDF las llevan, y el idioma no se guarda en el documento | El corrector no cambia el documento. ODT puede anotar el idioma de cada texto; eso queda para cuando haga falta |
| 2.14 | En las compilaciones de desarrollo (`cargo run`), `spellbook` y `retro-spell` se compilan optimizados | Los diccionarios se leen en cada arranque. Así tardan 43 ms los dos; el resto del programa sigue compilando rápido |
| 3.1 | Una tabla no es un objeto aparte: cada celda es un párrafo con una marca (qué columna es, cuántas tiene su fila y cuántos caracteres le caben). Una fila son esos párrafos seguidos, y una tabla, las filas seguidas con los mismos anchos | Es como Word guarda las tablas por dentro. Escribir, dar formato, alinear, deshacer, revisar la ortografía y seleccionar ya trabajaban con párrafos y siguen igual dentro de una celda. Insertar una tabla o una fila son cambios que ya existían (partir un párrafo, cambiarle el estilo), así que deshacer no necesitó nada nuevo |
| 3.1 | En la hoja la tabla se dibuja con reglas que ocupan celdas, como en una máquina de escribir: una regla, y por columna un espacio, el texto, otro espacio y una regla. Cada fila es un renglón para su regla y los de su texto; un renglón más cierra la tabla | Omar pidió "una clásica tabla que se mire en la consola". Una fila de un renglón ocupa dos; una vista compacta, sin regla entre filas, queda como posible variante |
| 3.1 | La tabla nace con columnas iguales que llenan el ancho de la hoja; caben hasta 16 en Carta | El caso común sin preguntar nada. Cambiar anchos y agregar o quitar columnas es el paso siguiente |
| 3.1 | Una celda es un solo párrafo. Enter baja a la celda de abajo y, desde la última fila, sale de la tabla (creando un párrafo debajo si la tabla termina el documento). No hay listas en celdas ni tablas dentro de tablas | Con un párrafo por celda Enter no puede abrir otro, y bajar es lo que hace una hoja de cálculo. Salir con Enter garantiza que siempre se puede seguir escribiendo bajo una tabla |
| 3.1 | Tab y Shift+Tab pasan de celda en celda; Tab en la última agrega una fila | Es lo que hacen Word y LibreOffice, y deja llenar una tabla sin saber de antemano cuántas filas tendrá |
| 3.1 | En una tabla, lo que vim llama línea es la fila: `dd`, `yy`, `V`, `p`, `P`, `cc`, `o` y `O` actúan sobre filas enteras | Es la unidad con la que se piensa una tabla. Una celda suelta no es "línea" de nada; para vaciarla están `D` y `cc` sobre su texto |
| 3.1 | Borrar un tramo de texto nunca rompe una fila: dentro de la tabla solo vacía celdas, y nada se une a una celda que se queda. Las filas se van cuando el rango sale de la tabla (seleccionar desde el texto de arriba hasta el de abajo) o cuando se quitan como líneas (`dd`, `V` y `d`) | Un arrastre del ratón y Suprimir no deben costar una fila. Es la regla de Word: Supr vacía, y la tabla se va si la selección incluye texto de fuera |
| 3.1 | Al pegar, las filas llegan como filas solo si vienen enteras; media fila llega como párrafos. Lo pegado dentro de una celda se queda en ella, con sus saltos de línea vueltos espacios | Una fila a la que le falta una celda no es una fila. Todo camino por el que entra texto al documento pasa por esa comprobación |
| 3.1 | Una fila no se parte entre páginas, y necesita lugar para su regla, su texto y la regla de abajo; si no lo hay, pasa entera a la página siguiente | Es lo que hace LibreOffice con la tabla que se guarda (ver 3.2): así las dos paginaciones coinciden |
| 3.1 | Pestaña nueva en la cinta, INSERT, con el botón Table; desde el teclado, `Space n t`. Y el comando `:table COLUMNAS FILAS` | Omar llamó a este proyecto "inserción"; es la pestaña Insertar de Word, y su letra es la `n` como en Word (Alt+N), porque la `i` ya es Italic. Imágenes y fórmulas tendrán ahí sus botones |
| 3.2 | En el archivo es una tabla real de OpenDocument, con reglas de medio punto, medida para que LibreOffice ponga cada carácter en su celda de la cuadrícula y cada regla por el centro de las celdas donde Retro Writer la dibuja: columna de (ancho + 3) décimas de pulgada, texto a celda y media de la regla, fila de (renglones + 1) sextos de pulgada con el texto centrado, y medio renglón de margen arriba y abajo de la tabla, menos media regla cada vez | Que el documento sea el mismo aquí, en LibreOffice y en Word, con una tabla que allá se pueda seguir editando. Los números salieron de medir doce archivos de prueba en LibreOffice 24.2 |
| 3.2 | LibreOffice no deja el margen superior de una tabla al inicio de una página, salvo en la primera del documento. La fila que nuestra maquetación pone al inicio de una página se guarda con un estilo propio, que le devuelve ese medio renglón | Sin eso, todo lo que sigue en esa página queda medio renglón más arriba que en pantalla. El costo: si el archivo se edita en LibreOffice y esa fila deja de estar al inicio de página, se verá medio renglón más alta |
| 3.2 | Al abrir, una tabla que es una cuadrícula simple se lee como tabla. Si sus columnas no miden celdas enteras se reparten el ancho de la hoja (`table measures`); varios párrafos en una celda se juntan (`table cell contents`); fondos o celdas sin bordes se avisan (`table formatting`), igual que las filas de encabezado que se repiten (`repeated table headings`). Con celdas combinadas, filas desiguales o una tabla dentro de otra se conserva el texto y se avisa `tables` | La regla de siempre: lo que no se puede conservar se dice, y el archivo queda marcado `[partial]` para no pisarlo por accidente |
| 3.2 | En el PDF las reglas son líneas de medio punto por el centro de las celdas de regla | El mismo dibujo que hace LibreOffice del archivo guardado |
| 3.3 | Las columnas de una tabla miden siempre lo mismo y llenan la hoja. Al agregar o quitar una, las que quedan se reparten el ancho otra vez. No hay forma de cambiar el ancho de una sola | Omar, después de probar las tablas en kitty: ajustar ancho y largo sería sobrecomplicar; lo que quiere es agregar y quitar columnas. Con una sola regla no hay nada que configurar. El costo: una tabla de otro programa que llegó con columnas desiguales las pierde al cambiarle el número de columnas |
| 3.3 | `:col` agrega una columna después de la del cursor y `:col before`, antes; `:col del` quita la del cursor con su texto. La celda nueva toma la alineación de la columna del cursor, y el cursor pasa a ella. Quitar la única columna quita la tabla | "Después" es lo que hace Tab con las filas: se crece hacia donde se escribe. La alineación heredada sirve para repetir una columna de números. Una tabla sin columnas no es una tabla |
| 3.3 | Agregar o quitar una columna son los cambios de siempre (partir o unir párrafos, quitar texto, cambiar el estilo), fila por fila de abajo hacia arriba, y juntos forman un solo paso de deshacer | El modelo de celdas que son párrafos (3.1) sigue sin necesitar nada nuevo: deshacer devuelve la columna con su texto, su formato y sus anchos |
| 3.3 | La pestaña Insert gana cuatro botones, Row, Column, Del row y Del column, atenuados fuera de una tabla, y existe `:row` (`:row above`, `:row del`) junto a `:col` | Las filas ya tenían teclas de vim (`o`, `O`, `dd`), pero ningún botón para quien usa el ratón. Debajo de cada botón va su comando y no la tecla de vim, porque no hacen exactamente lo mismo: `o` pasa a modo Insert y `dd` llena el portapapeles; `:row` y `:row del` no, igual que `:col` y `:col del` |
| 3.4 | Una imagen no es un objeto aparte: es una marca en el estilo de un párrafo (qué imagen y cuántas columnas y renglones ocupa), y el texto de ese párrafo es su pie de foto. En el texto, la imagen está justo antes de la primera letra del pie | El mismo camino de las tablas (3.1): escribir el pie, alinear, deshacer, copiar y pegar ya trabajaban con párrafos, y poner, quitar o cambiar de tamaño una imagen es cambiar un estilo, que ya se sabía deshacer. Esa única idea de "dónde está" decide cada caso: partir el párrafo la deja con la primera parte; un tramo de texto la incluye si pasa por ese punto; los párrafos enteros se la llevan siempre |
| 3.4 | Retroceso al inicio del pie y Suprimir al final del renglón de arriba quitan la imagen y nada más; hace falta otra pulsación para unir los párrafos | Lo que hay "antes del cursor" ahí es la imagen. Que una sola tecla borrara la imagen y además juntara dos párrafos sería hacer dos cosas |
| 3.4 | El documento guarda el archivo de la imagen tal cual, byte por byte, bajo un nombre calculado de su contenido. La misma imagen puesta dos veces se guarda una | La preocupación de Omar era la calidad: lo que se ve en pantalla es una vista previa, y lo que se guarde y se imprima tendrá todos los píxeles del original. El nombre por contenido deja copiar una imagen de un documento a otro sin que las marcas cambien de significado |
| 3.4 | La imagen ocupa celdas enteras. El alto sale de la proporción de la imagen en el papel, donde una celda mide 1/10 por 1/6 de pulgada. Tamaño natural a 96 píxeles por pulgada, con tope en el ancho del texto y en una página menos un renglón | El modelo de máquina de escribir (decisión 2). 96 es lo que suponen las pantallas y LibreOffice. El renglón que se resta es el primero del pie, que va en la misma página que la imagen |
| 3.4 | Una imagen no se parte entre páginas y el primer renglón de su pie va justo debajo; si no caben juntos en lo que queda de la página, pasan a la siguiente | Lo que se espera de una figura con su pie. (Cambió en el paso 3.5, al medir LibreOffice: van juntas la imagen y todo su pie.) |
| 3.4 | En pantalla se dibuja con medios bloques `▄`, dos puntos de color por celda: la técnica de `catimg`, escrita dentro del programa en un crate nuevo, `retro-picture`, sobre el crate `image` (PNG y JPEG) | Omar propuso `catimg` como base. Llamar al programa devolvería texto con códigos de color que habría que interpretar de vuelta para ponerlo en la hoja, y obligaría a instalarlo; calcular los medios bloques son pocas líneas. Queda como modo para cualquier terminal cuando llegue el protocolo gráfico de kitty |
| 3.4 | La imagen se dibuja con su forma verdadera dentro de las celdas que ocupa, tomando cada media celda de la terminal por un punto cuadrado; lo que sobra del hueco, arriba y abajo, se pinta de un tono apenas más oscuro que el papel | Las celdas de la terminal son más altas que las del papel (la mitad de ancho que de alto, contra seis décimas). La primera versión llenaba el hueco y el sol de la imagen de prueba salía ovalado: una foto deformada se nota mucho más que una franja. La franja deja ver a la vez la imagen y el lugar que ocupará en el papel, que es donde quedan el pie y el texto que sigue |
| 3.4 | Las vistas previas se calculan una vez por imagen y tamaño, al aparecer en la hoja, y se guardan mientras dure el programa | Dibujar cada cuadro no debe volver a leer el archivo. Una foto de 10 megapíxeles se pone sin espera perceptible |
| 3.4 | Mientras los archivos no lleven imágenes, `:w` guarda el texto, lo dice en rojo, y el documento sigue contando como cambiado: `:q` avisa y `:wq` no sale. `:pdf` deja el hueco vacío y lo dice | Era un estado de paso, para que no pudiera perderse una imagen sin que el programa lo hubiera dicho. Se quitó en el 3.5, cuando los archivos empezaron a llevarlas |
| 3.4 | Las librerías que leen imágenes (`image`, `png`, `zune-jpeg` y las que estas usan para descomprimir) y el crate `retro-picture` se compilan optimizados también en desarrollo (`cargo run`), como ya se hacía con la ortografía | Decodificar una foto sin optimizar tarda segundos; así, una de 10 megapíxeles tarda una décima. Se probó optimizar todas las librerías con una sola regla, pero la compilación desde cero pasaba de medio minuto a dos y medio; con la lista queda en uno |
| 3.5 | En el archivo, la imagen es un marco anclado a su párrafo, sin texto a los lados, pegado al inicio del párrafo: tantas décimas de pulgada de ancho, tantos renglones de 12 puntos de alto, y a tantas celdas del margen como diga nuestra maquetación. El texto del párrafo, que es el pie, empieza justo debajo | Medido en LibreOffice 24.2 con archivos hechos a mano, como las tablas. Anclada "como carácter" el pie se corría (7.04 renglones en lugar de 7); anclada al párrafo cae exacta. La alineación se escribe como distancia porque LibreOffice centra con medidas reales, no en la cuadrícula |
| 3.5 | El párrafo de una imagen se guarda con "no partir entre páginas", y la maquetación cambió para hacer lo mismo: la imagen y **todo** su pie van en la misma página (antes, la imagen y el primer renglón del pie) | Sin esa propiedad LibreOffice deja la imagen en una página y manda el pie a la siguiente cuando solo cabe la imagen. Con ella mueve los dos juntos, pero juntos con el pie entero. La regla es "el documento es el mismo aquí y allá": se adoptó lo que LibreOffice puede hacer |
| 3.5 | El estilo del marco se basa en el estilo `Graphics` de LibreOffice, que el archivo trae | Sin ese padre LibreOffice toma el marco por un dibujo: lo muestra bien, pero al guardar lo escribe como figura y no como imagen. Con él es una imagen suya, y sus posiciones salen exactas |
| 3.5 | El `.odt` lleva cada imagen como el archivo que era, sin comprimir de nuevo, en `Pictures/` con el nombre que el documento le da; el `.fodt` la lleva dentro, en base64, con un codificador propio de 40 líneas | PNG y JPEG ya vienen comprimidos. El nombre por contenido hace que guardar dos veces dé los mismos bytes. Para base64 no hacía falta una librería más |
| 3.5 | Al abrir, una imagen PNG o JPEG en un marco se lee como imagen de su párrafo. En medio de un renglón, o fija a la página, se vuelve párrafo propio en ese punto (`image placement`); con medidas que no son celdas enteras se ajusta conservando su forma (`image sizes`); de un cuadro de texto se conservan los párrafos (`text boxes`); un dibujo, otro formato o una imagen en una celda de tabla no se conservan (`images and drawings`) | La regla de siempre: lo que no se puede conservar igual, se dice. Si un marco trae la misma imagen en varios formatos, como hace LibreOffice con los dibujos, se toma el primero que se pueda leer |
| 3.5 | En el PDF un JPEG entra tal cual y un PNG se abre y se vuelve a empacar sin pérdida, con su transparencia en una máscara. Cada imagen va una vez, aunque se muestre varias | PDF lee JPEG directamente: no se pierde nada ni crece el archivo. Para el PNG hace falta comprimir (`flate2`, que ya venía con el `.odt`). Así el PDF tiene la calidad del original, que era la preocupación de Omar |
| 3.5 | Una imagen con nota de orientación de la cámara (EXIF) se endereza al ponerla y se guarda ya girada: el JPEG como JPEG de calidad 95, el PNG como PNG. El aviso dice `turned upright` | LibreOffice y los visores de PDF dibujan los píxeles como están y la foto saldría acostada. Guardar la orientación aparte obligaba a girar en tres lugares, y en el `.odt` con una transformación del marco que rompería la colocación medida. Es el único caso en que lo guardado no es el archivo original byte por byte |
| 3.5 | Después de un comando de `:`, la vista sigue al cursor | En el video de prueba de Omar, la imagen no cupo en la página y pasó a la siguiente con su pie, pero la pantalla se quedó donde estaba y hubo que buscarla con la rueda del ratón |
| 3.6 | En kitty la imagen se muestra con los "marcadores Unicode" de su protocolo gráfico: cada celda de la imagen lleva el carácter U+10EEEE con dos marcas (su fila y su columna dentro de la imagen) y, como color, el número de la imagen | Las celdas siguen siendo texto con color, así que pasan por el mismo dibujo que todo lo demás: se desplazan con la hoja, se recortan en los bordes y quedan debajo de los menús sin una sola línea aparte. Con la otra forma del protocolo, colocar la imagen donde está el cursor, habría que borrarla y recolocarla en cada cuadro por fuera de ratatui |
| 3.6 | Lo que se entrega a la terminal no es el archivo, sino la imagen ya puesta en su hueco, al tamaño exacto en píxeles de sus celdas: el papel bajo lo transparente y la franja alrededor ya van pintados | kitty no tiene nada que estirar ni que mezclar: lo que se ve es píxel por píxel lo preparado (comprobado), y la imagen cae en el mismo lugar que con medios bloques. A cambio hay que volver a entregarla cuando cambia el tamaño de la celda |
| 3.6 | El tamaño de la celda en píxeles se pregunta al sistema antes de cada dibujo (el tamaño de la terminal en píxeles entre el tamaño en celdas). Si no lo dice, se toma 10 × 20 y la terminal ajusta | Cambiar el tamaño de la letra cambia la celda, y así las imágenes se rehacen a la medida nueva sin que nadie lo pida. Es una consulta barata, sin esperar respuesta de la terminal |
| 3.6 | Una imagen se entrega cuando entra en la vista, una sola vez por tamaño. El programa cuenta lo entregado: pasados 96 MB retira las que hace más que no se ven. Una imagen no pasa de 8 millones de píxeles; a una más grande la terminal la amplía | Un documento con muchas fotos no las manda todas al abrir. kitty tira imágenes por su cuenta a los 320 MB, sin avisar, y la hoja mostraría huecos; llevar la cuenta aquí lo evita |
| 3.6 | Una imagen seleccionada es otra imagen para la terminal: la misma, teñida, entregada la primera vez que se selecciona | La terminal no sabe teñir. La alternativa, volver a los medios bloques mientras está seleccionada, se ve como un defecto |
| 3.6 | Los píxeles viajan como RGB de 24 bits, comprimidos con zlib en su ajuste más rápido, en base64 y en trozos de 4096 caracteres | Es lo que pide el protocolo. Comprimir rápido importa más que comprimir mucho: los bytes van del programa a la terminal en la misma máquina |
| 3.6 | La terminal se reconoce por el entorno (`TERM` con "kitty" o `KITTY_WINDOW_ID`), y solo kitty se elige solo. Dentro de tmux, o con `NO_COLOR`, medios bloques. `:graphics kitty`, `blocks` y `auto` lo cambian, y `RWRITER_GRAPHICS` lo deja fijo | Preguntarle a la terminal qué sabe hacer obliga a leer su respuesta mezclada con las teclas, y la librería de terminal no lo da hecho. Ghostty y otras entienden los marcadores, pero no están probadas aquí: se pueden forzar, y si salen cuadritos se vuelve a bloques |
| 3.6 | Al salir, el programa retira sus imágenes de la terminal. Si el programa se cae no lo hace | kitty libera por su cuenta las imágenes de la pantalla alterna al dejarla; el retiro explícito es por cortesía con otras terminales |
| 3.6 | Código propio en un archivo, `graphics.rs`; el base64 es el que ya usaba el portapapeles | Decidido en el plan de las imágenes. Hay dos codificadores de base64 en el proyecto (ese y el de `retro-odf`); juntarlos queda como limpieza pendiente |
| 3.7 | Una fórmula se dibuja con caracteres sobre la cuadrícula, uno por celda: la fracción es un renglón de `─`, el exponente va en el renglón de arriba, la matriz son filas entre corchetes de líneas | Es lo que pide una hoja de máquina de escribir: ocupa celdas enteras como el texto, las tablas y las imágenes, y se ve igual en cualquier terminal. Componerla como imagen pediría un motor de composición con sus fuentes y solo se vería en kitty; queda como posible mejora |
| 3.7 | Se escribe en LaTeX, la parte con la que se escriben fórmulas: fracciones, raíces, índices, sumas e integrales, paréntesis que crecen, matrices, casos, líneas alineadas, marcas, griegas y signos | Omar ofreció "LaTeX o Unicode". LaTeX es lo que ya se sabe escribir y lo que se copia de apuntes y de internet. Lo que es tipo de letra o tamaño se acepta y no hace nada |
| 3.7 | Motor propio, el crate `retro-math`, en dos pasos: leer lo tecleado a un árbol de partes, y convertir el árbol en bloques de caracteres que se juntan por su línea base | No hay librería que dibuje fórmulas en celdas. Son unas mil líneas sin más dependencia que la que mide el ancho de un carácter |
| 3.7 | En el documento, una fórmula es una imagen de otro tipo: lo que se guarda es su texto en LaTeX, y el párrafo lleva el hueco en celdas, que es el tamaño de su dibujo | Hereda sin una línea nueva todo lo ya probado de las imágenes: un párrafo con su pie, partir y unir, copiar y pegar, deshacer, pasar entera a la página siguiente, seleccionarse. No hay ningún cambio nuevo que deshacer ni que guardar en el historial |
| 3.7 | Las líneas y esquinas son caracteres de caja (`─ │ ╭ ╮ ┌ ┐ ╱ ╲ ▁`), no las piezas de paréntesis que Unicode tiene para esto (`⎛ ⎜ ⎝`) | kitty y casi todas las terminales dibujan ellas mismas los de caja, y unen de celda a celda con cualquier fuente y tamaño. Las piezas vienen de la fuente y dejan huecos entre renglones |
| 3.7 | Exponentes y subíndices van en el renglón de arriba y en el de abajo, no como los superíndices de Unicode (`²`) | Sirve para cualquier letra o expresión, no solo para las pocas que tienen superíndice, y no depende de la fuente. Junto a algo alto, empiezan en su primer y último renglón |
| 3.7 | `∑`, `∏` y `∫` son de una celda, con sus límites arriba y abajo | LaTeX no dice dónde termina el sumando, así que el signo no puede crecer con él. De una celda se leen bien y la fórmula queda en tres renglones |
| 3.7 | Las marcas (punto, dos puntos, sombrero, barra, flecha) van en un renglón propio encima de la letra. El punto y los dos puntos son `˙` y `¨` | Están en todas las fuentes y a la misma altura. Se probó el punto y `‥` al pie de la celda, más cerca de la letra, pero `‥` viene de otra fuente en kitty y queda a otra altura que el punto de al lado |
| 3.7 | Los blancos los pone el programa por clases de signo, como TeX: alrededor de `+` y `=`, ninguno tras el menos de `-b`, ninguno dentro de un exponente. Una fracción lleva una celda en blanco a cada lado de su barra | Lo tecleado queda legible sin contar espacios. La barra no toca lo de al lado, y un menos delante de una fracción conserva su blanco porque se confundiría con la barra |
| 3.7 | `:math FÓRMULA` siempre pone una nueva. Para cambiar una, `:math` solo, con el cursor en su pie, abre la línea de comandos con `:math! FÓRMULA`, y Enter la escribe en su lugar | Tras poner una fórmula el cursor queda en su pie; si `:math` otra vez la reemplazara, la segunda fórmula borraría la primera. El `!` ya significa "encima de lo que hay" en `:w!` y `:pdf!` |
| 3.7 | La línea de comandos tiene cursor (← → Inicio Fin, Suprimir), ↑ trae la última línea ejecutada, y una línea más larga que la barra muestra la parte alrededor del cursor | Una fórmula larga con un error hay que poder corregirla por en medio y sin teclearla de nuevo. Sirve a todos los comandos |
| 3.7 | Los archivos todavía no llevan las fórmulas: `:w` guarda el texto, lo dice en rojo, y el documento sigue contando como cambiado; `:pdf` deja el hueco vacío y lo dice | Lo mismo que se hizo con las imágenes en el paso 3.4: primero verla y usarla en la hoja, después medir cómo la quiere LibreOffice |
| 3.7 | El botón de la cinta se llama Math y su letra es la `m` | La `f` de Formula ya abre la pestaña File |
| 3.8 | En el `.odt` una fórmula es un objeto de fórmula, con su carpeta `Object N` y su MathML, como los que hace LibreOffice Math | Es la manera estándar de guardar una fórmula: LibreOffice la compone con su tipografía y la deja editar. Una imagen de la fórmula no se podría corregir allí |
| 3.8 | El sitio de la fórmula lo guarda un marco de texto vacío, sin borde, del tamaño exacto de sus celdas. La fórmula va en otro marco en el mismo lugar, que el texto no rodea y que crece si hace falta | LibreOffice estira una fórmula al tamaño de su marco, corta lo que no cabe en un marco fijo, y uno que crece empuja el texto. Y una fórmula de un renglón mide allí 13.3 puntos, en renglones de 12: nunca cabe. Con dos marcos sobresale un punto, que no se ve, y el texto queda donde lo tiene Retro Writer (medido) |
| 3.8 | Las fórmulas que LibreOffice compone más altas que su dibujo aquí por más de 3 puntos van en un solo marco, que crece y empuja lo que sigue | Son las matrices (15 puntos por fila allí, 12 aquí) y el signo de una suma o integral solo en su renglón. Sobresaliendo pisarían el renglón siguiente; es mejor que LibreOffice baje el texto unos 6 puntos. Se sabe por el árbol de la fórmula, con medidas tomadas de LibreOffice |
| 3.8 | Además del MathML, el objeto lleva la fórmula en la notación de LibreOffice (`{a} over {b}`), en la anotación `StarMath 5.0` | Cuando esa anotación está, LibreOffice lee solo eso. Su lectura de MathML pierde las marcas sobre las letras y marca como error un `=` sin algo delante; así la fórmula sale como si se hubiera escrito allí. 81 fórmulas de prueba, ninguna con error |
| 3.8 | En esa notación, un signo que va entre dos cosas siempre las tiene (un grupo vacío `{}` hace de la que falte) y un paréntesis sin pareja se escribe como texto | Son los dos casos en que LibreOffice dibuja un `¿` rojo: `= b`, `x^*`, `[0, 1)`. En LaTeX son válidos |
| 3.8 | El LaTeX original va dos veces: en una anotación `application/x-tex`, y como nota al final del texto de LibreOffice (`%%tex: ...`, un comentario que no se dibuja) | LibreOffice, al guardar, tira las anotaciones que no conoce pero conserva su texto al pie de la letra, con la nota. Así la fórmula vuelve de un archivo guardado allí |
| 3.8 | La nota solo se cree si, al escribir otra vez su LaTeX en la notación de LibreOffice, sale exactamente el texto que hay | Si la fórmula se cambió en LibreOffice, la nota dice lo que era antes. Creerla traería de vuelta la fórmula vieja sin avisar: mejor contarla como perdida |
| 3.8 | El MathML se escribe como LibreOffice escribe el suyo: marcas como acentos, paréntesis con su lado (`form`), barras en parejas | Es MathML corriente, para los programas que no son LibreOffice. Se copió de lo que LibreOffice exporta |
| 3.8 | En el `.fodt` la fórmula va dentro del mismo archivo, con un tamaño estimado de sus celdas | Un archivo plano no puede dejar el tamaño sin decir: LibreOffice pone entonces uno fijo, igual para todas. La estimación deforma algo la fórmula; se dice en el manual y queda como pendiente |
| 3.8 | En el PDF la fórmula se dibuja celda por celda: Courier para letras, la fuente Symbol para griegas y signos, y trazos para las líneas de caja | Symbol es una de las 14 fuentes que todo visor trae: no hay que incrustar nada y el PDF sigue pesando un par de kilobytes. Las líneas como trazos unen bien a cualquier aumento |
| 3.9 | Tab completa el nombre del archivo en `:e`, `:w`, `:image` y `:pdf` (y sus variantes con `!`) | Lo pidió Omar. Los nombres de archivo son lo único largo y exacto que se teclea en la línea de comandos |
| 3.9 | Con varios candidatos, el primer Tab escribe hasta donde coinciden y los muestra; los siguientes los recorren, y Shift+Tab va hacia atrás | Es lo que hace la consola (escribir lo común y listar) y después lo que hace vim (recorrer). Con uno solo no hay nada que elegir |
| 3.9 | La lista va en la barra de estado, a la derecha de la línea, con el elegido resaltado; si no caben todos, empieza por el elegido | No hay otro renglón libre, y una ventana encima taparía la hoja por algo que dura dos teclas |
| 3.9 | Cada comando ofrece solo sus archivos (documentos, imágenes o PDF), y siempre las carpetas | En una carpeta con de todo, la lista corta es la que sirve |
| 3.9 | Las mayúsculas cuentan; si así no hay nada, se busca sin contarlas y se corrige lo tecleado | En Linux `Informe` e `informe` son dos archivos, pero casi siempre el error es de quien teclea |
| 3.9 | Tab solo mira la carpeta: no abre ni escribe nada hasta Enter | Completar no debe poder dañar nada |
| 3.10 | Exponentes y subíndices se escriben con los caracteres pequeños de Unicode (`x²`, `ωₙ`), en el renglón de su base. Cambia la decisión del 3.7, que los ponía en el renglón de arriba y en el de abajo | En el video de Omar un renglón mide el doble de alto que una celda de ancho: `ω_n^2` ocupaba tres renglones y `K_p` quedaba como una `K` con una `p` suelta debajo. La función de transferencia de segundo orden pasó de 7 renglones a 3 |
| 3.10 | Un exponente o subíndice va en pequeño solo si todo él tiene carácter pequeño; si no, entero al renglón de arriba o de abajo, a tamaño normal | Unicode no tiene `π` ni `/` pequeños, ni `q`. Mezclar tamaños dentro de un mismo exponente se lee peor que subirlo entero |
| 3.10 | Un subíndice que es un nombre sin letras pequeñas (`d`, `C`, `CC`) se escribe con guion bajo: `K_d`, `V_CC`. Tras él, una letra lleva un blanco | No hay `d` ni mayúsculas de subíndice. `K_d` es como lo teclea y lo lee cualquiera que programa, y queda en un renglón; la letra suelta debajo era lo peor del video |
| 3.10 | La marca sobre una sola letra comparte su celda: la letra y el carácter de Unicode que se dibuja sobre el anterior (`ẋ` es `x` y U+0307). Cambia la decisión del 3.7, que la ponía en un renglón propio | El punto de `ẋ` quedaba un renglón entero arriba, pequeño y lejos de su letra. La celda de un dibujo pasa a ser un carácter con su marca |
| 3.10 | La flecha de vector también va sobre su letra (U+20D7), aunque casi ninguna fuente monoespaciada la tiene | La terminal toma la letra con su flecha de otra fuente: se ve algo distinta, pero la flecha queda en su sitio. La alternativa, una flecha suelta en el renglón de arriba, es lo que había |
| 3.10 | La raíz de un renglón se dibuja como las altas: `╲╱` y la línea encima, no con el carácter `√` | La fuente dibuja `√` del tamaño de una letra y nada lo une a la línea: en el video la raíz de adentro era un `√` con una raya flotando |
| 3.10 | La integral es un trazo de tres renglones (`╭ │ ╯`) con los límites junto a sus ganchos. Cambia la decisión del 3.7 de dejarla en una celda | Noto Sans Mono no tiene `∫` ni `∑`: la terminal los tomaba de otra fuente, pequeños. Los ganchos los dibuja la terminal y ocupan los mismos tres renglones que antes la integral con sus límites |
| 3.10 | El signo de la suma es la letra `Σ` y el del producto `Π` | Están en todas las fuentes, al tamaño de una letra |
| 3.10 | Los dos casos de una función llevan un renglón en blanco entre ellos | Una llave necesita un renglón en medio para su punta; con dos renglones salía un paréntesis |
| 3.10 | En el PDF los caracteres pequeños son los normales al 62 %, subidos 3.7 puntos o bajados 1.9, y las marcas son trazos sobre la letra, más altos sobre las letras altas | Courier solo tiene `¹ ² ³` y Symbol ninguno; y así el PDF no depende de qué tenga cada fuente |
| 3.11 | Un subíndice que es un nombre sin letras pequeñas va en versalitas: `K_d` es `Kᴅ`, `V_{CC}` es `Vᴄᴄ`. Sus dígitos son los de subíndice. Cambia la decisión del 3.10, que lo escribía `K_d` | Lo pidió Omar: que se parezca a `Kₚ`. La `d` pequeña de subíndice no existe en Unicode; la versalita es la única letra pequeña que hay para todo el alfabeto. Se pierde a la vista la diferencia entre `K_d` y `K_D`; el archivo y LibreOffice la conservan |
| 3.11 | En el PDF la versalita es la mayúscula al 62 %, bajada como un subíndice | Lo mismo que se ve en la hoja, y en su sitio de subíndice |
| 3.11 | El guion bajo queda solo para los nombres con letras griegas sin forma pequeña (`x_α`) | No hay versalitas griegas |
| 3.11 | No se usa el protocolo de kitty para texto de otro tamaño (OSC 66), que daría subíndices de cualquier letra | Solo kitty desde la 0.40 lo dibuja; Ghostty lo lee pero aún no lo dibuja. La hoja se vería distinta en las dos terminales de Omar. Queda como candidato |
| 3.12 | Con el cursor en una fórmula, la barra de estado muestra su texto y Enter (modo Normal) lo abre para cambiarlo. Dos clics sobre el dibujo hacen lo mismo | Lo propuso Omar: que al estar en una fórmula aparezca su texto y se pueda alterar. Antes había que saber que `:math` sola la abría. Enter no hacía nada en modo Normal, y dos clics es como se abre una ecuación en Word |
| 3.12 | El texto no se abre solo al pasar por la fórmula: se ve en la barra, y se edita con una tecla | Abrirlo al llegar atraparía el cursor cada vez que `j` y `k` pasan por una fórmula |
| 3.12 | La fórmula se edita en la línea de abajo, que es la línea de comandos con otro trabajo y otro nombre (`FORMULA`): contiene la fórmula y nada más | Ya tenía cursor y todas sus teclas. Sin el `:math!` delante no hay nada que borrar por error, y `del` es una fórmula de tres letras y no el comando que la quita |
| 3.12 | Una fórmula con error se queda en su línea, con lo que está mal al lado, en rojo | Antes la línea se cerraba y había que traerla de vuelta con `:` y ↑. Corregir donde se escribió es un paso menos |
| 3.12 | El botón Math y `Space n m` abren la misma línea, vacía, para una fórmula nueva; también sobre una fórmula | Tras poner una fórmula el cursor queda en ella: si el botón la abriera, no se podrían poner dos seguidas |
| 3.12 | En una fórmula, el recordatorio de la barra es solo `Enter edit formula` | El resto de la barra es para el texto de la fórmula, que se corta con `…` si no cabe |
| 3.13 | El comando se llama `rwriter` y se instala con `cargo install` | Lo pidió Omar: escribir `rwriter archivo.odt` y que se abra. Abrir un archivo desde la consola ya estaba (paso 2.1); faltaban el nombre corto y decir cómo se instala. La variable de entorno pasa a ser `RWRITER_GRAPHICS` |
| 3.13 | Un solo programa para todas las terminales, que reconoce en cuál está, en lugar de una versión para cada una | Omar pensaba en cuatro versiones (kitty, Ghostty, Konsole, GNOME Terminal). Lo único que cambia de una terminal a otra es cómo se le entrega una imagen, y eso ya era una pieza aparte (`graphics.rs`). Cuatro programas serían cuatro cosas que compilar, probar y repartir, y el usuario tendría que saber cuál le toca |
| 3.13 | La terminal se reconoce por el entorno, y `TERM` se mira antes que las variables propias de cada terminal | kitty y Ghostty ponen su nombre en `TERM`; Konsole y GNOME Terminal no, y se conocen por `KONSOLE_VERSION` y `GNOME_TERMINAL_SCREEN`. Una terminal abierta desde la consola de otra hereda las variables de la otra (Konsole abierta desde kitty trae `KITTY_WINDOW_ID`), pero `TERM` lo pone ella. Antes bastaba `KITTY_WINDOW_ID` para creer que era kitty: en ese caso Konsole habría recibido imágenes que no sabe poner |
| 3.13 | Ghostty recibe las imágenes como kitty, sin que haya que pedirlo | Entiende la misma parte del protocolo: los caracteres que marcan las celdas, el color como número de la imagen, los datos comprimidos y en trozos, y retirar una imagen. Lo comprobé en su código (`src/terminal/kitty/`), no viéndolo correr: no pude instalar Ghostty en mi lugar de trabajo |
| 3.13 | Konsole y GNOME Terminal reciben medios bloques, y `:graphics` no les ofrece probar `:graphics kitty` | Konsole tiene el protocolo de kitty sin los caracteres que marcan las celdas: pone la imagen donde está el cursor, así que saldría fuera de lugar. GNOME Terminal no tiene ningún protocolo de imágenes encendido (su librería, VTE, trae sixel apagado de fábrica, y Arch decidió en 2023 no encenderlo). Lo leí en el código de las dos |
| 3.13 | `:graphics` llama a la terminal por su nombre | Así se ve qué terminal creyó reconocer el programa, que es lo primero que hay que saber si una imagen no sale |
| 3.14 | En Konsole las imágenes se entregan una vez (`a=t`) y después se le dice dónde poner cada una (`a=p`, con el recorte en píxeles y el tamaño en celdas) | Es la parte del protocolo de kitty que Konsole tiene. La probé en Konsole 23.08 y, para comparar, en kitty, que es quien define el protocolo: las dos ponen lo mismo |
| 3.14 | La pantalla se dibuja igual que para kitty, y de ella se lee dónde quedó cada imagen (`take_placements`) | La vista no cambia: no sabe que hay dos maneras. Lo que tapa una imagen (un menú) o la corta (el borde de la hoja) ya está resuelto en la pantalla dibujada; leerlo de ahí evita calcularlo dos veces y que las dos cuentas se contradigan |
| 3.14 | Una imagen tapada en parte se entrega en trozos, los rectángulos de alrededor | En Konsole la imagen va encima del texto: un menú quedaría debajo. No se puede pedir "debajo", porque debajo del texto también queda debajo del color del papel |
| 3.14 | Solo se le habla a Konsole cuando los rectángulos cambian, y cada trozo lleva un número (`p`) para que el nuevo ocupe el lugar del anterior | Sin esto habría que borrar y volver a poner en cada tecla, y la imagen parpadearía. Con el número, Konsole cambia uno por otro de un golpe |
| 3.14 | Al cambiar el tamaño de la ventana se retira todo lo puesto y se pone de nuevo | La pantalla se borra entera en ese momento, y no hay manera de saber qué conservó la terminal |
| 3.14 | Una imagen que se retira de Konsole se le envía antes reducida a un píxel | Konsole quita lo puesto pero se queda con la imagen en memoria; lo leí en su código. Un píxel es todo lo que conserva |
| 3.14 | `:graphics konsole` es la palabra para pedir esta manera, y `RWRITER_GRAPHICS=konsole` | Sirve para otras terminales que tengan el protocolo sin los caracteres que marcan las celdas. Lleva el nombre de la terminal porque es lo que el usuario conoce |
| 3.14 | Konsole anterior a 22.04, o un entorno con las variables de Konsole y de GNOME Terminal a la vez, reciben medios bloques | La primera no tiene el protocolo. En el segundo caso no se sabe cuál de las dos es, y GNOME Terminal mostraría el hueco vacío: los bloques funcionan en las dos |
| 3.14 | Pegar filas de una tabla al principio del pie de una imagen o de una fórmula ya no deja media fila | Defecto viejo (desde el paso 3.4) que encontró la prueba al azar: la primera celda se quedaba como pie y su compañera llegaba como celda suelta, con lo que la tabla quedaba rota. Ahora la compañera llega como párrafo, igual que al pegar en medio de un texto |
| 3.15 | El `README.md` es la página de entrada para quien llega por GitHub, y el manual con la historia de cada paso pasa a `docs/manual.md` | Lo pidió Omar para publicar el programa. Quien llega quiere saber qué es, cómo se instala y qué teclas tiene; el diario del desarrollo le estorba, y sigue a un enlace de distancia |
| 3.15 | Los GIF se grabaron en terminales de verdad (kitty, Konsole, GNOME Terminal), tecleando con `xdotool`, con un documento y una imagen hechos para eso | Los videos de prueba de Omar muestran su escritorio (el nombre de su red, entre otras cosas) y no son para publicar. Ghostty no tiene GIF propio porque no pude instalarlo; Omar comprobó que se ve como kitty |
| 3.16 | `:help` abre la ayuda en lugar de la hoja, y se recorre y se cierra como en vim: `j` `k`, Space y `b`, `g` y `G`; `q`, Esc o `:q` la cierran; `:help tables` va a una parte | Lo pidió Omar ("un Help estilo vim"). `docs/02-teclado.md` ya nombraba `:help` y el programa no lo tenía. Con la ayuda abierta, `:q` cierra la ayuda y no el programa, que es lo que hace en vim con su ventana de ayuda |
| 3.16 | La ayuda es un solo texto en inglés (`help.rs`), con un título en mayúsculas por parte, y una prueba comprueba que nombra todos los comandos y que cabe en 80 columnas | Es la interfaz, que va en inglés. La prueba es para que un comando nuevo no se quede sin ayuda |
| 3.16 | Licencia MIT, a nombre de `ronetrscr` | La eligió Omar. Sin licencia ni el AUR ni Debian aceptan un paquete, y nadie sabe si puede usar el código |
| 3.16 | El `README.md` va en inglés y el español queda al lado, en `README.es.md`; cada uno con sus imágenes | Lo pidió Omar: el inglés es el idioma de GitHub. Los GIF en inglés se grabaron de nuevo, con el documento y los rótulos en inglés (`docs/en/`) |
| 3.16 | Los dos paquetes se llaman `rwriter`, como el comando | Es lo que pide la guía de Arch para programas en Rust, y lo que alguien teclearía después de `yay -S` o `apt install` |
| 3.16 | El `.deb` se hace con `cargo-deb`, y sus datos están en el `Cargo.toml` de `retro-writer` | Un solo lugar para el nombre, la descripción y lo que se instala, junto al programa. Las dependencias las calcula solo |
| 3.16 | El `PKGBUILD` compila desde la versión marcada en GitHub (`v0.1.0`) y corre las pruebas | Es la manera normal en el AUR. No lo pude probar con `makepkg` porque no trabajo en Arch; probé sus órdenes de `cargo` una por una |

## Forma de trabajo

- Omar no ha programado en Rust. El proyecto avanza en pasos pequeños: cada paso compila, trae sus pruebas y se puede correr.
- Código, comentarios e interfaz en inglés. Documentos del proyecto en español.
- Antes de dar un paso por terminado: `cargo test`, `cargo clippy` y `cargo fmt` sin observaciones.

## Abierto

| Tema | Estado |
|---|---|
| Terminal objetivo | Supuesto: kitty; en otras terminales funciona sin las mejoras |
| Nombre del comando | `rwriter` desde el paso 3.13, a pedido de Omar. Antes, por supuesto mío, `retrowriter` |
| Licencia | Sin definir |
| Preguntas del mapa de teclado | Sección 8 de `02-teclado.md`; se contestan probando |

## Hito 1: "hola, hoja" (terminado)

**Criterio de terminado:** escribir `rwriter` en kitty abre una hoja Carta con su regla; se puede escribir un párrafo que se ajusta a los márgenes, alternar entre Normal e Insertar, mover el cursor con el teclado y con un clic, y guardar un `.fodt` que LibreOffice abre con el mismo texto.

| Paso | Contenido | Estado |
|---|---|---|
| 1.1 | Workspace con los tres crates. Geometría de la hoja en `retro-core`. El programa dibuja la hoja con regla y mueve un cursor con teclado y ratón | Hecho |
| 1.2 | `retro-core`: documento y párrafos con sus operaciones de edición; maquetador con ajuste de palabra, alineación izquierda y paginación. Se escribe sobre la hoja, el texto se ajusta a los márgenes y continúa en hojas nuevas | Hecho |
| 1.3 | Tabla de teclas en lugar de teclas fijas en el código; el resto del modo Normal (`w b e`, `o O`, `gg G`, `x`); línea de comandos (`:w`, `:q`, `:wq`, `:q!`); Ctrl+S, Ctrl+Q y Ctrl+flechas | Hecho |
| 1.4 | `retro-odf`: escritor de FODT. Hoja Carta, fuente monoespaciada, mismos saltos de línea y de página que en pantalla | Hecho |

**Verificación con LibreOffice 24.2** (hecha al cerrar el hito, convirtiendo los `.fodt` a PDF y a texto):

- Un documento de prueba de 7 páginas en español: los 350 renglones y los 7 saltos de página caen exactamente donde los pone Retro Writer.
- 55 párrafos de una línea: 54 en la primera hoja y 1 en la segunda. 108 líneas llenas de 65 columnas: dos hojas exactas.
- El texto que LibreOffice lee es idéntico al escrito, incluidos espacios dobles, `&`, `<`, `>`, acentos y comillas tipográficas.

Esta verificación se hizo en el entorno de desarrollo del asistente, no en la computadora de Omar.

## Hito 2: lo básico de un procesador de texto

Omar fijó la prioridad: abrir documentos, deshacer y modificar son la base para que el programa sea funcional.

| Paso | Contenido | Estado |
|---|---|---|
| 2.1 | Abrir archivos `.fodt`: `rwriter archivo`, `:e nombre`, Ctrl+O. Lector en `retro-odf` con detección de contenido que no se puede conservar | Hecho |
| 2.2 | Deshacer y rehacer: `u`, `U`, Ctrl+Z, Ctrl+Y | Hecho |
| 2.3 | Seleccionar con teclado (modo Visual, Shift) y con ratón (arrastrar, Shift+clic, doble clic); copiar, cortar y pegar | Hecho |
| 2.4 | Negritas, cursiva y subrayado: en pantalla, en el portapapeles y en el archivo `.fodt` | Hecho |
| 2.5 | Alinear párrafos: izquierda, centro, derecha y justificado | Hecho |
| 2.6 | Listas con viñetas y numeradas | Hecho |
| 2.7 | Cinta de herramientas: pestañas File y Home, botones con su tecla, clic del ratón; paleta azul | Hecho |
| 2.8 | `Space`: la cinta desde el teclado, con una letra por botón; con eso las listas tienen sus teclas | Hecho |
| 2.9 | Guardar y abrir `.odt`, que pasa a ser el formato por omisión | Hecho |
| 2.10 | Exportar a PDF: `:pdf`, botón To PDF, `Space f p` | Hecho |
| 2.11 | Párrafos enteros como en vim: `V`, `dd`, `yy`, y `p`/`P` que los pegan enteros; triple clic | Hecho |
| 2.12 | Portapapeles del sistema en los dos sentidos | Hecho |
| 2.13 | Operadores con movimiento: `d`, `c` e `y` más un movimiento (`dw`, `c$`, `yj`), y `D`, `C`, `Y` | Hecho |
| 2.14 | Corrector ortográfico para español e inglés: subrayado rojo, lista de correcciones, F7, teclas de vim, clic derecho, palabras propias, `:spell` | Hecho |

**Verificación con LibreOffice 24.2** (en el entorno de desarrollo del asistente):

- El archivo `prueba.fodt` que Omar guardó en su computadora se abre sin pérdidas.
- Ida y vuelta completa: un documento de 7 páginas guardado por Retro Writer, vuelto a guardar por LibreOffice como `.fodt` (pasa de 25 a 51 kB de XML) y abierto de nuevo en Retro Writer conserva el texto idéntico, la hoja Carta y los márgenes, sin pérdidas detectadas. Sobre ese archivo se agregó un párrafo, se escribió y deshizo otro, y se guardó: LibreOffice lo lee con el texto anterior intacto, el párrafo nuevo y las mismas 7 páginas.
- Un documento rico hecho con pandoc y LibreOffice (título, negrita, lista, tabla, nota al pie, enlace) se abre como parcial, lista diez tipos de contenido dejados fuera, y `:w` se niega a reemplazarlo; el archivo queda byte por byte igual.

**Verificación del paso 2.3** (en el entorno de desarrollo del asistente, con un terminal simulado):

- Selección con `v`, con Shift+flechas, arrastrando el ratón y con doble clic; copiar, cortar y pegar con ambos juegos de teclas; pegado de la terminal con varias líneas.
- Al copiar, el programa emite la orden de vaciar el portapapeles y luego el texto, que decodificado coincide con lo seleccionado.
- Un párrafo movido de lugar con cortar y pegar, deshecho y rehecho, y guardado: LibreOffice lee el documento con el párrafo en su sitio nuevo.
- Una prueba automática teclea, hace clic, arrastra y pega al azar. Después de cada acción comprueba que el cursor y la selección apuntan a texto que existe, y al final que deshacer todo devuelve el documento original y rehacer todo devuelve el resultado. Corrida una vez con 900 000 acciones; en `cargo test` queda una versión de 8 000. Encontró un defecto real, ya corregido: un arrastre que seguía tras una edición hecha con el botón aún oprimido.
- No se pudo comprobar aquí que kitty entregue el texto al portapapeles del sistema ni el comportamiento real del ratón. **Omar lo probó después en kitty:** copiar hacia el navegador y arrastrar con el ratón funcionan.

**Verificación del paso 2.4** (en el entorno de desarrollo del asistente, con LibreOffice 24.2 y un terminal simulado):

- Un documento de 50 líneas con formatos que cambian palabra por palabra, párrafos enteros en negrita y en cursiva subrayada, y espacios con formato: LibreOffice lo convierte a PDF con las cuatro variantes de la fuente (normal, negrita, cursiva y negrita cursiva) y los mismos 50 saltos de línea.
- Ese documento vuelto a guardar por LibreOffice como `.fodt` y leído de nuevo: texto y formatos idénticos carácter por carácter, sin pérdidas.
- Con la holgura nueva, los documentos sin formato del hito 1 conservan sus saltos: 7 páginas idénticas, 55 líneas en 54 + 1, 108 líneas llenas en 2 páginas.
- Un documento de pandoc con negrita, cursiva y ambas, pasado por LibreOffice, se abre con esos formatos.
- La prueba al azar ahora incluye Ctrl+B, Ctrl+I y Ctrl+U y compara también los formatos: 900 000 acciones sin fallo.
- El archivo `prueba.fodt` de Omar, escrito con el margen anterior, se abre igual que antes.
- El protocolo de teclado se probó con un terminal simulado que lo anuncia: Ctrl+I da cursiva, Esc y Ctrl+[ vuelven a modo Normal, y al salir se apaga. No se pudo probar con kitty real. **Omar lo probó después en kitty:** las negritas y cursivas se ven y las teclas responden bien.

**Verificación del paso 2.5** (en el entorno de desarrollo del asistente, con LibreOffice 24.2 y un terminal simulado):

- Un documento de 42 líneas con las cuatro alineaciones, párrafos largos y cortos, y espacios al inicio y al final: cada línea cae en el mismo renglón en LibreOffice, y su inicio y su final quedan a media celda como máximo de los de Retro Writer.
- Ese documento vuelto a guardar por LibreOffice y leído de nuevo: texto y alineaciones idénticos, sin pérdidas.
- Un documento escrito en el programa (título centrado en negrita, párrafo justificado, fecha a la derecha), guardado y dibujado por LibreOffice: mismas líneas y mismas alineaciones. Su copia guardada por LibreOffice se abre igual en Retro Writer.
- La prueba al azar incluye ahora las cuatro teclas de alineación y compara también la alineación: 900 000 acciones sin fallo.
- Las cuatro teclas se probaron como las envía una terminal antigua. El archivo `prueba.fodt` de Omar se abre igual que antes.

**Verificación del paso 2.6** (en el entorno de desarrollo del asistente, con LibreOffice 24.2 y un terminal simulado):

- Un documento de 32 líneas con viñetas, doce puntos numerados, puntos largos, líneas de exactamente 60 caracteres y puntos centrados, a la derecha y justificados: en LibreOffice cada viñeta, cada número y cada texto empiezan en la misma celda que en Retro Writer (a media celda en los puntos centrados o a la derecha), con los mismos saltos de línea.
- Ese documento vuelto a guardar por LibreOffice (que reescribe las listas con sus propios estilos de diez niveles) y leído de nuevo: texto, listas y alineaciones idénticos, sin pérdidas.
- Un documento escrito en el programa con las marcas `- ` y `1. `, guardado y dibujado por LibreOffice: iguales. Su copia guardada por LibreOffice se abre igual en Retro Writer.
- La prueba al azar teclea ahora las marcas de lista y ejecuta `:bullets` y `:numbers`: 900 000 acciones sin fallo, comparando texto, formatos, alineación y listas al deshacer y rehacer.

**Defecto encontrado y corregido en este paso.** La prueba al azar descubrió un fallo que existía desde el paso 2.3: mientras se escribe, si se empezaba una selección con Shift y se volvía al punto de partida (o Shift no tenía hacia dónde moverse), la selección quedaba abierta sin nada dentro. La primera letra tecleada después quedaba seleccionada y la siguiente la reemplazaba: escribir "ab" dejaba solo "b". Ahora teclear cierra siempre la selección, y hay una prueba que lo vigila.

**Verificación del paso 2.7** (en el entorno de desarrollo del asistente, con un terminal simulado):

- 332 pruebas (eran 310), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- En un terminal simulado de 120 × 30 se armó un documento completo solo con clics del ratón sobre la cinta, enviados como los envía una terminal: centrar, negrita, viñetas, cursiva, subrayado y numeración. El resultado es la imagen `paso-2-7.png`, con Bold, Left y Bullets encendidos porque el cursor está sobre una palabra en negrita de una viñeta.
- Pestaña File: Save as abre `:w `, To PDF avisa que todavía no está, Quit se niega con cambios sin guardar y sale cuando no los hay.
- En 80 columnas se ven los rótulos cortos y los clics caen en el botón correcto. En 15 renglones no hay cinta y los clics en esa zona no hacen nada.
- La prueba al azar pulsa ahora también los botones de la pestaña Home: 900 000 acciones sin fallo.
- Los tres diseños que se le mostraron a Omar se dibujaron celda por celda, solo con caracteres y colores, para que lo elegido se pudiera programar tal cual.
- **Confirmado por Omar en kitty** (video del 1 de diciembre de 2026, kitty sobre Hyprland): la cinta se ve como en el diseño, con sus botones encendidos y atenuados. Se ven funcionando negrita, cursiva y subrayado, párrafos centrados, listas con viñetas y numeradas, guardar con `:w` y, tras cerrar el programa, volver a abrir con `:e` sin perder nada. En el video no se distingue qué se hizo con teclas y qué con clics.

**Verificación del paso 2.8** (en el entorno de desarrollo del asistente, con un terminal simulado):

- 343 pruebas (eran 332), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- En el terminal simulado, con las teclas tal como las envía una terminal: `Space b`, `Space e` y `Space -` sobre una palabra; `Space f a` abre `:w ` y la cinta vuelve a Home; en modo Visual `Space u` subraya y conserva la selección, y Esc cierra solo el menú; con mayúsculas, `Space F Q` sale.
- La imagen `paso-2-8.png` muestra el menú abierto: las letras bajo los botones, la F de FILE subrayada y el recordatorio en la barra de estado.
- La prueba al azar teclea `Space` en modo Normal y Visual, así que abre el menú y pulsa botones por su letra: 900 000 acciones sin fallo. En la primera corrida larga falló la propia prueba, no el programa: daba por hecho que un Esc siempre lleva a modo Normal, y ahora el primer Esc puede cerrar solo el menú. La prueba pulsa Esc dos veces y comprueba que quedó en modo Normal.
- Falta probarlo en kitty.

**Verificación de los pasos 2.9 y 2.10** (en el entorno de desarrollo del asistente, con LibreOffice 24.2, poppler y qpdf):

- 375 pruebas (eran 343), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- El `.fodt` que escribe el programa es idéntico, byte por byte, al de antes de reorganizar el escritor.
- Un documento con título centrado en negrita, cursiva, subrayado, viñetas y numeración, guardado como `.odt` (2.5 kB; el `.fodt` pesa 4.9): la orden `file` lo reconoce como "OpenDocument Text", y LibreOffice lo convierte a un PDF idéntico, palabra por palabra y posición por posición, al que hace del `.fodt`.
- Ese `.odt` vuelto a guardar por LibreOffice (14 kB, con sus propios archivos de configuración y miniatura) y leído de nuevo: el mismo documento, sin pérdidas.
- El PDF propio de ese documento: `qpdf --check` no encuentra errores; `pdffonts` muestra las cuatro Courier sin incrustar; `pdftotext -layout` da exactamente el mismo texto que el PDF de LibreOffice. Las posiciones escritas en los dos archivos coinciden a una décima de punto en el texto alineado a la izquierda y en las listas; el título centrado difiere en 1.9 puntos, la media celda ya conocida del paso 2.5.
- Un documento justificado de 5 páginas, pegado en el programa, guardado como `.odt` y exportado: el PDF propio y el de LibreOffice tienen las mismas palabras en las mismas líneas y las mismas 5 páginas.
- La prueba al azar: 900 000 acciones sin fallo.
- Falta probarlo en kitty, y abrir el PDF en el visor de Omar: la forma exacta de las letras depende de la fuente que cada visor use en lugar de Courier.
- **Probado por Omar** (1 de diciembre de 2026): escribió un documento completo con el programa y lo guardó como `.odt`; dijo sentirse cómodo al escribir.

**Verificación de los pasos 2.11 y 2.12** (en el entorno de desarrollo del asistente, con un terminal simulado):

- 405 pruebas (eran 375), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- La prueba al azar ahora pulsa `V`, `dd` y `yy`, y pega desde un portapapeles del sistema fingido que cambia de contenido, deja de poder leerse o recibe lo copiado: 900 000 acciones sin fallo.
- El portapapeles del sistema se probó de punta a punta con dos programas de reemplazo llamados `wl-copy` y `wl-paste` que guardan y leen un archivo: `yy` deja en él el párrafo terminado en salto de línea; un texto puesto ahí por fuera se pega con `p`; líneas completas entran como párrafos debajo, y con Ctrl+V al escribir, en el cursor. Sin esos programas, el programa se comporta como antes.
- No se pudo probar con el `wl-clipboard` real ni en kitty: no hay escritorio en el entorno de desarrollo. Falta que Omar lo confirme, y que tenga instalado `wl-clipboard`.

**Verificación de los pasos 2.13 y 2.14** (en el entorno de desarrollo del asistente, con un terminal simulado y diccionarios reales):

- 439 pruebas (eran 405), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Operadores, con las teclas tal como las envía una terminal: `dw`, `d$`, `db`, `de`, `cw`, `yw` y `p`, `dj`, `dG`, `D`, `C`, y `d` seguido de End, de una flecha y de Ctrl+→. Mientras `d` espera, su letra se ve en la barra de estado; Esc lo cancela.
- El corrector se probó con el diccionario `es_MX` (el de hunspell, tomado del paquete `dictionary-es-mx`) y el `en_US` del sistema. Cargar los dos tarda 43 ms en una compilación de desarrollo; revisar una pantalla de 520 palabras, 0.3 ms; proponer correcciones para una palabra, unos 40 ms.
- Primera propuesta para algunos errores: "corector" → corrector, "ortografico" → ortográfico, "tambien" → también, "recivir" → recibir, "wrold" → world, "jumsp" → jumps.
- En el terminal simulado: F7 con su secuencia real recorre las palabras marcadas y abre la lista (imagen `paso-2-14.png`); un número corrige; el clic derecho abre la lista y un clic en un renglón lo elige; `zg` escribe `words.txt` y, al volver a abrir el programa, la palabra sigue aceptada con minúscula, mayúscula inicial o en mayúsculas; `:spell es` marca las palabras en inglés; `:spell fr` dice qué paquete falta; `:spell` apaga.
- El entorno de desarrollo tiene solo el diccionario de inglés: ahí el programa arranca con el corrector apagado y el aviso de instalar `hunspell-es_mx`, y `:spell` lo enciende con inglés.
- La prueba al azar corre ahora con el corrector encendido, y pulsa `]s`, `[s`, `z=`, `zg`, F7, el botón derecho y los renglones de la lista, además de los operadores: 900 000 acciones sin fallo.
- No se pudo comprobar aquí, y falta que Omar lo confirme en kitty: que el subrayado salga rojo, que F7 y el clic derecho lleguen al programa, y que los paquetes `hunspell-es_mx` y `hunspell-en_us` de Arch dejen sus diccionarios donde el programa los busca (`/usr/share/hunspell`).

## Hito 3: insertar

Con la escritura completa y probada en kitty (el subrayado rojo y F7 incluidos), Omar abrió el segundo proyecto, el de inserción, con tres objetivos: **tablas**, **imágenes** y **fórmulas matemáticas** (LaTeX o Unicode). Pidió empezar por las tablas.

| Paso | Contenido | Estado |
|---|---|---|
| 3.1 | Tablas en el documento y en la hoja: `:table`, pestaña Insert, Tab y Shift+Tab, Enter, filas con `o`, `O`, `dd`, `yy`, `p`, `V` | Hecho |
| 3.2 | Tablas en los archivos: guardar y abrir `.odt` y `.fodt`, exportar a PDF | Hecho |
| 3.3 | Dar forma a una tabla: agregar y quitar columnas (`:col`) y filas (`:row`), con sus botones en la pestaña Insert. Sin ajuste de anchos, por decisión | Hecho |
| 3.4 | Imágenes en el documento y en la hoja: `:image`, el botón Image, el pie de foto, y el dibujo con medios bloques, como `catimg` | Hecho |
| 3.5 | Imágenes en los archivos: guardar y abrir `.odt` y `.fodt` con la imagen original dentro, exportar a PDF, y enderezar las fotos giradas | Hecho |
| 3.6 | Imágenes a resolución completa en kitty, con su protocolo gráfico; `:graphics` para elegir | Hecho |
| 3.7 | Fórmulas en la hoja: `:math` con la fórmula en LaTeX, dibujada con caracteres; la línea de comandos con cursor | Hecho |
| 3.8 | Fórmulas en los archivos: en el `.odt` y el `.fodt` como objetos de fórmula que LibreOffice compone, que vuelven aunque se guarden allí, y en el PDF | Hecho |
| 3.9 | Completar nombres de archivo con Tab en `:e`, `:w`, `:image` y `:pdf` | Hecho |
| 3.10 | Fórmulas más compactas en la hoja: exponentes y subíndices pequeños en su renglón, marcas sobre su letra, raíces e integrales dibujadas | Hecho |
| 3.11 | Los subíndices sin letra pequeña, en versalitas (`Kᴅ`) | Hecho |
| 3.12 | Cambiar una fórmula: su texto en la barra, y Enter o dos clics la abren en su línea | Hecho |
| 3.13 | El comando `rwriter`, y un solo programa que reconoce kitty, Ghostty, Konsole y GNOME Terminal | Hecho |
| 3.14 | Imágenes con todos sus píxeles en Konsole | Hecho |
| 3.15 | La página para GitHub: un `README.md` corto con la instalación y todos los comandos, y el manual largo en `docs/manual.md` | Hecho |
| 3.16 | `:help` al estilo de vim, licencia MIT, README en inglés, y los paquetes: `PKGBUILD` para Arch y `.deb` para Debian y Ubuntu | Hecho |

**Verificación de los pasos 3.1 y 3.2** (en el entorno de desarrollo del asistente, con un terminal simulado y LibreOffice 24.2):

- 474 pruebas (eran 439), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Antes de escribir el código de los archivos se midió LibreOffice con doce `.fodt` hechos a mano: dónde caen el texto y las reglas según márgenes y rellenos, cómo ajusta el texto dentro de una celda (igual que nuestra maquetación) y qué hace al final de una página. De ahí salieron dos hallazgos: no deja el margen superior de una tabla al inicio de una página, y exige que quepa también el margen inferior.
- Un documento hecho en el programa (título centrado en negrita, tabla de 3 × 3 con celdas de dos renglones y una fila de encabezado en negrita), guardado como `.odt` y exportado a PDF: en el PDF que hace LibreOffice del `.odt`, cada palabra está donde en el nuestro (a una décima de punto), y las reglas, en las mismas coordenadas. Las imágenes `paso-3-1.png` y `paso-3-1-libreoffice.png` son ese documento.
- Tres documentos con la tabla al final de una página (una fila que pasa entera a la siguiente, la tabla completa que empieza la página 2, y todo en la primera): mismas páginas y mismas posiciones en los dos PDF.
- Ese `.odt` vuelto a guardar por LibreOffice, como `.odt` y como `.fodt`, se abre en Retro Writer con la misma tabla y sin pérdidas.
- `qpdf --check` no encuentra errores en los PDF con tablas.
- La prueba al azar ahora inserta tablas, pulsa Tab y Shift+Tab, y comprueba después de cada acción que ninguna fila quedó incompleta: 900 000 acciones sin fallo. En la primera corrida encontró un defecto, ya corregido: Tab agregaba una fila con una selección abierta y la selección seguía apuntando al texto que la fila nueva había empujado hacia abajo.
- Probado por Omar en kitty: las reglas se ven continuas, el ancho de las celdas sigue al texto y todo funciona.
- El video que Omar envió sobre imágenes en la terminal no se pudo abrir desde el entorno de desarrollo; después dijo el nombre de la herramienta, `catimg`, que será la referencia para el paso 3.4.

**Verificación del paso 3.3** (mismo entorno):

- 478 pruebas (eran 474), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- En el programa real, dentro de un terminal simulado: una tabla de 3 × 3 a la que se le agrega una columna al final, se le quita una de en medio y se le agrega otra antes de la última. Guardada como `.odt` y exportada a PDF, LibreOffice pone cada palabra y cada regla en el mismo lugar que nuestro PDF.
- La cinta en 100 y en 80 columnas: los cinco botones de Insert caben con sus comandos debajo. La imagen `paso-3-3.png` es esa pantalla.
- La prueba al azar ahora también agrega y quita columnas y filas con `:col` y `:row`: 900 000 acciones sin fallo, deshaciendo todo al final de cada corrida.
- Falta probarlo en kitty.

**Plan de las imágenes**, propuesto a Omar al terminar el paso 3.3 y aceptado ("vamos en orden"): primero la técnica de `catimg` dentro del programa (3.4), después los archivos (3.5) y al final la calidad completa en kitty (3.6). `ratatui-image`, la librería que ya hace las tres cosas, se descartó: por defecto se enlaza con `libchafa`, y lo que hace falta del protocolo de kitty es poco código propio.

**Verificación del paso 3.4** (mismo entorno):

- 517 pruebas (eran 478), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- En el programa real, dentro de un terminal simulado: un PNG de 960 × 600 a 46 y a 50 columnas, el mismo en JPEG, un PNG con transparencia (el papel se ve a través) y una foto vertical alineada a la derecha y seleccionada con `V`. La imagen `paso-3-4.png` es una de esas pantallas.
- Un JPEG de 4000 × 2500 se lee y se reduce en 0.12 s en la compilación de desarrollo; un PNG de 960 × 600, en 0.007 s.
- Después de 48 renglones de texto, una imagen de 11 renglones pasa entera, con su pie, a la página 2. Un clic sobre la imagen lleva el cursor al pie.
- La prueba al azar ahora pone, cambia de tamaño y quita imágenes de dos archivos, y comprueba después de cada acción que ningún párrafo quedó mal formado y que cada imagen en la hoja tiene su vista previa: 900 000 acciones sin fallo, deshaciendo todo al final de cada corrida.
- Las librerías nuevas no suben la versión mínima de Rust (sigue en 1.89).
- No hay kitty en el entorno de desarrollo: falta que Omar vea los colores y la forma con su fuente.

**Prueba de Omar en kitty** (video del 1 de diciembre): texto, una tabla de 5 × 7, el corrector y una foto de 56 × 35 celdas con medios bloques, todo bien. Lo único que falló fue que, al pasar la imagen a la página siguiente, la vista no la siguió; corregido en el paso 3.5. También tecleó mal el nombre de una carpeta: completar nombres con Tab queda como candidato.

**Verificación del paso 3.5** (mismo entorno, LibreOffice 24.2):

- 544 pruebas (eran 517), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Antes de escribir el código se midió LibreOffice con unos treinta `.fodt` hechos a mano: cuatro maneras de anclar el marco, la imagen al final de la página con y sin "no partir", pies de dos renglones, y bloques más altos que una página.
- Un documento hecho en el programa con un PNG centrado, un JPEG a la derecha y un PNG con transparencia, guardado como `.odt` y como `.fodt` y exportado a PDF. En el PDF que LibreOffice hace de cada archivo, las imágenes ocupan los mismos puntos que en el nuestro (120 a 324 de alto, 144 a 475.2 de ancho la primera) y cada palabra está en su lugar.
- Dos documentos con la imagen al final de la página (47 y 48 renglones antes): en uno cabe con su pie y en el otro pasa a la página 2, igual en LibreOffice que aquí.
- El `.odt` y el `.fodt` vueltos a guardar por LibreOffice se abren en Retro Writer sin `[partial]`, con las mismas imágenes en el mismo lugar.
- `qpdf --check` no encuentra errores en los PDF con imágenes. `pdfimages` confirma que el JPEG va tal cual (los mismos 29 KB) y que el PNG transparente lleva su máscara.
- Una foto con nota de orientación sale derecha en pantalla, en nuestro PDF y en el de LibreOffice.
- La prueba al azar ahora guarda cada documento que resulta en los dos formatos y lo vuelve a abrir: 600 documentos, con tablas, listas e imágenes, vuelven idénticos y sin pérdidas, tras 900 000 acciones.

**Verificación del paso 3.6.** Esta vez sí hubo un kitty de verdad: el entorno de desarrollo pudo instalar kitty 0.32.2 y correrlo sobre una pantalla virtual (Xvfb, con dibujo por software), manejándolo con su control remoto y sacando capturas de la ventana.

- 565 pruebas (eran 544), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Antes de escribir el código, un prototipo de treinta líneas confirmó contra ese kitty los bytes del protocolo: la entrega comprimida en trozos y los marcadores con sus marcas y su color.
- En el programa, dentro de kitty: una foto JPEG de 960 × 600 y un PNG con transparencia; la misma imagen pegada dos veces; alineada a la derecha; a medio desplazar, cortada por arriba; con la ventana más angosta que la hoja, cortada a la derecha; con la lista de correcciones encima; seleccionada con `V` y con el ratón (teñida); `:image 30` y deshacer; `:graphics blocks` y de vuelta; abrir un `.odt` con imágenes desde la línea de comandos; y salir, que deja la terminal limpia. La imagen `paso-3-6.png` son dos de esas capturas.
- Con la letra a 8, 11, 15 y 20 puntos (celdas de 7 × 14 a 17 × 32 píxeles) la imagen se rehace sola a cada medida.
- Una imagen de prueba con un tablero de cuadros de un píxel, puesta de modo que no hubiera que cambiarle el tamaño: en la captura, 0 de sus 16 200 píxeles son distintos del archivo. kitty no estira ni suaviza nada.
- Tiempos con `cargo run`, la primera vez que la imagen aparece: 0.06 s una de 960 × 600, 0.26 s una de 10 megapíxeles, 0.002 s un logotipo. Con `cargo install`, 0.02 y 0.10 s. Lo que viaja a la terminal pesa entre 9 y 300 KB.
- Fuera de kitty (terminal simulado, `TERM=xterm-256color`) todo sigue con medios bloques, y `:graphics` lo dice.
- La prueba al azar corre ahora la mitad de las veces como en kitty y cambia entre las dos maneras con `:graphics`: después de cada acción, toda imagen en la vista ha sido entregada y lo escrito a la terminal son mensajes enteros. 900 000 acciones sin fallo.
- Lo que falta: que Omar lo vea en su kitty, que es más nuevo, corre en Wayland y con su fuente. Ghostty y las demás terminales que entienden los marcadores no se han probado.

**Prueba de Omar en kitty** (segundo video, 2 de diciembre): en kitty 0.51 sobre Hyprland, una foto de 56 × 35 celdas con el protocolo gráfico, nítida, desplazándose con la hoja. Sin defectos. Pidió las fórmulas, y el completado con Tab al final.

**Verificación del paso 3.7** (terminal simulado y kitty 0.32 sobre pantalla virtual):

- 592 pruebas (eran 565), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto. 17 son del motor de fórmulas, con el dibujo esperado carácter por carácter.
- Las fórmulas de prueba: la general de segundo grado, una suma con su fórmula cerrada, una integral impropia, un límite, una ecuación diferencial con puntos y su función de transferencia, una matriz de rotación, una función por partes, líneas alineadas, raíces dentro de raíces y fracciones dentro de fracciones.
- Verlas dibujadas encontró tres defectos que las pruebas escritas a mano no tenían: los límites de `lim` y de una suma contigua se tocaban (`T→∞k=0`), `-\sin\theta` salía con un blanco tras el menos, y la barra de una fracción con otra dentro se alargaba una celda. Corregidos, cada uno con su prueba.
- En kitty: las líneas de las raíces, fracciones y corchetes unen de celda a celda; una fórmula seleccionada con `V` toma el color de la selección; `:math` sobre una fórmula larga abre la línea de comandos mostrando su final; un error y después `:` y ↑ devuelven lo escrito. La imagen `paso-3-7.png` es una de esas pantallas.
- Todo carácter que el motor puede dibujar ocupa exactamente una celda (comprobado con la misma tabla de anchos que usa la terminal), y una letra que ocupa dos, como las japonesas, se rechaza con su mensaje.
- La prueba al azar ahora pone, cambia y quita fórmulas, también una con error: 900 000 acciones sin fallo, deshaciendo todo al final de cada corrida. Los documentos con fórmulas se saltan la comprobación de ida y vuelta por archivo hasta el paso 3.8.
- Lo que falta: que Omar vea en su fuente (Noto Sans Mono) los signos `∑ ∫ √` y las marcas `˙ ¨`, que aquí se vieron con DejaVu Sans Mono.

**Verificación del paso 3.8** (LibreOffice 24.2 sin pantalla, con su parte Math):

- 614 pruebas al terminar el paso (eran 592), con `clippy` y `fmt` limpios. 11 son de la notación de LibreOffice y del MathML; las demás nuevas, de los archivos y del PDF.
- 81 fórmulas de todas las clases, incluidas las raras (`= b`, `x^*`, `[0, 1)`, `\sum` sola, un `\left(` sin nada dentro), en un documento abierto por LibreOffice: ninguna con marca de error, y vistas una por una en el PDF que LibreOffice hace de él.
- El mismo documento, guardado por LibreOffice como `.odt` y como `.fodt` y abierto de nuevo aquí: las 81 fórmulas vuelven iguales, sin avisos.
- Las posiciones: en un documento con diez fórmulas de una a siete filas, cada renglón de texto cae a la misma altura en el PDF de LibreOffice y en el nuestro, salvo después de una matriz y de una integral sola, donde LibreOffice baja unos 6 puntos. Con un solo marco que crece, que fue el primer intento, toda fórmula de un renglón bajaba el texto 1.4 puntos: de 81 fórmulas, 56.
- Esto encontró lo que las pruebas escritas no podían: LibreOffice no dibuja las marcas (`\hat`, `\dot`) que lee de MathML, ni siquiera del MathML que él mismo escribe, y marca error en `|x|`, en `a \mid b` y en la llave sola de `cases`. De ahí salió escribir la fórmula también en su notación. También que LibreOffice sin `libreoffice-math` deja las fórmulas en blanco sin decir nada.
- El PDF: las fórmulas de la imagen `paso-3-8.png`, vistas con poppler y comprobadas con qpdf.
- La prueba al azar ahora guarda y vuelve a leer cada documento, con sus fórmulas, en `.odt` y en `.fodt`: 900 000 acciones sin fallo.
- Lo que falta: que Omar abra en su LibreOffice un `.odt` con fórmulas.

**Verificación del paso 3.9** (terminal simulado y kitty 0.32 sobre pantalla virtual):

- 624 pruebas (eran 614), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Las pruebas usan carpetas de verdad, con documentos, imágenes, otros archivos, una carpeta dentro y un archivo oculto: uno solo, varios, ninguno, dentro de una carpeta, con `~/`, con mayúsculas cambiadas, con el cursor a media línea y con comillas.
- En kitty: las cinco pantallas de `paso-3-9.png`.
- La prueba al azar ahora abre la línea de comandos y pulsa Tab y Shift+Tab: 900 000 acciones sin fallo.

**Prueba de Omar** (tercer video, 2 de diciembre): la lista de 31 fórmulas en su kitty con Noto Sans Mono, guardada y abierta en LibreOffice. La exportación, bien. En la hoja, las fórmulas "hay que refinarlas": los exponentes y subíndices en renglones propios las hacían altas y difíciles de leer, las marcas quedaban lejos de su letra, y `∑` y `∫` salían pequeños. De ahí el paso 3.10.

**Verificación del paso 3.10** (kitty 0.32 sobre pantalla virtual, ahora con Noto Sans Mono, la fuente de Omar):

- 627 pruebas (eran 624), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto. Los dibujos esperados de las pruebas del motor se reescribieron uno por uno.
- Se comprobó qué tiene cada fuente: Noto Sans Mono y DejaVu Sans Mono tienen todos los caracteres pequeños que se usan (DejaVu no las cinco griegas) y las marcas, menos la flecha de vector y los tres puntos. Ninguna de las dos tiene `∮`, y Noto tampoco `∑` ni `∫`.
- Las fórmulas del video, dibujadas de nuevo: es la imagen `paso-3-10.png`. La de segundo orden pasó de 7 renglones a 3, y la ecuación con puntos, de 3 a 1.
- En el PDF, vistas con aumento: los puntos y las flechas quedan sobre su letra sin tocarla, y los caracteres pequeños a su altura.
- En LibreOffice: las 81 fórmulas de prueba siguen sin error y vuelven iguales; con los dibujos nuevos, cada renglón de texto sigue cayendo donde lo tiene Retro Writer, salvo tras una matriz.
- La prueba al azar: 900 000 acciones sin fallo.
- Lo que falta: que Omar lo vea en su kitty. En particular las letras con flecha, que dependen de qué otra fuente tenga su sistema.

**Prueba de Omar** (cuarto video, 2 de diciembre): el mismo documento en kitty y en Ghostty. Lo da por suficiente "con estas limitaciones", y lo ve más estético en Ghostty. Pidió que `K_d` se parezca a `Kₚ`. Lo que se ve en el video: Ghostty usa otra fuente, de trazo más grueso (por la forma de las letras, JetBrains Mono, la que trae), y las letras con flecha conservan allí su fuente, mientras en kitty salen de otra, más delgadas.

**Verificación del paso 3.11:**

- 627 pruebas, con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Se comprobó qué fuente tiene las versalitas: Noto Sans Mono todas; DejaVu Sans Mono y JetBrains Mono casi ninguna (la terminal las toma de otra fuente).
- En kitty 0.32 con Noto Sans Mono y con JetBrains Mono: es la imagen `paso-3-11.png`. Con la segunda se reproduce el aspecto de Ghostty del video, salvo las letras con flecha.
- Lo que falta: que Omar lo vea en sus dos terminales. Las versalitas de `c`, `o`, `s`, `v`, `w` y `z` son casi iguales a la minúscula: `v_C` se lee `vc`.

**Verificación del paso 3.12** (terminal simulado y kitty 0.32 sobre pantalla virtual):

- 632 pruebas (eran 627), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto.
- Las pruebas nuevas: abrir con Enter, corregir y deshacer; Esc; un error que se queda en la línea; `del` como fórmula; el botón Math para una nueva; dos clics sobre el dibujo, sobre el pie y al lado; y la barra de estado en tres anchos.
- En kitty: las cuatro barras y la hoja de `paso-3-12.png`.
- La prueba al azar ahora abre la línea de una fórmula (Enter está entre sus teclas) y teclea en ella. Encontró un defecto: con el botón del ratón abajo, Enter abría la línea y el arrastre seguía seleccionando texto mientras se tecleaba la fórmula. Corregido, con su prueba; después, 900 000 acciones sin fallo. Lo que comprueba es que nunca queda abierta la línea de comandos, que es la que puede guardar y salir.
- Lo que falta: que Omar lo pruebe, y Tab, que entregué en el paso 3.9 y aún no ha visto.

**Verificación del paso 3.13:**

- 635 pruebas (eran 632), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto. Las nuevas: reconocer cada terminal por lo que dice en el entorno (también una abierta desde la consola de otra), el nombre de cada una, y lo que `:graphics` dice en cada una.
- `cargo install --path crates/retro-writer --locked` deja `rwriter` instalado; `rwriter --help`, `rwriter --version` y una opción desconocida responden lo que deben.
- En terminales de verdad, sobre pantalla virtual y tecleando como una persona (`xdotool`): kitty 0.32, Konsole 23.08 y GNOME Terminal 3.52. En las tres, el mismo recorrido: `rwriter archivo.odt`, escribir, negrita con Ctrl+B, `:image` con Tab para completar el nombre, `:math`, Enter para abrir la fórmula, un clic en la pestaña Insert, `:w`, `:graphics`, salir, y abrir de nuevo el archivo desde la consola. Todo funcionó en las tres; es la imagen `paso-3-13.png`.
- Las variables que cada terminal pone las leí de las terminales mismas, no de su documentación.
- **Lo que no pude probar: Ghostty.** No pude instalarlo en mi lugar de trabajo. Lo que sé de él lo leí en su código, en la versión del 2 de diciembre de 2026. Falta que Omar lo vea correr.
- En Konsole 23.08 Ctrl+I es lo mismo que Tab, como en toda terminal sin el protocolo de teclado de kitty: la cursiva se da con `:italic`. El código actual de Konsole ya trae ese protocolo, así que en versiones nuevas Ctrl+I debería funcionar solo.

**Prueba de Omar (paso 3.13):** `rwriter` y las imágenes en Ghostty funcionan; en su opinión se ven mejor que en kitty.

**Verificación del paso 3.14:**

- 647 pruebas (eran 635), con `clippy` y `fmt` limpios, también en una copia limpia del proyecto. Las nuevas: leer de la pantalla los rectángulos de una imagen (entera, cortada por los bordes, con algo encima, dos imágenes juntas), lo que se le dice a la terminal y cuándo (nada si no cambió, el trozo nuevo en lugar del viejo, retirar los que sobran), el cambio de tamaño, pasar de una manera a otra, las versiones de Konsole, una pantalla completa dibujada por la vista, y el pegado de filas en el pie de una imagen.
- En Konsole 23.08 de verdad, sobre pantalla virtual y tecleando como una persona: la imagen entera; cortada al mover la hoja con la rueda; con la lista de correcciones encima y al cerrarla; al cambiar el tamaño de la ventana; `:graphics blocks` y de vuelta `:graphics auto`; y la consola limpia al salir. Es la imagen `paso-3-14.png`.
- En kitty 0.32 de verdad con `RWRITER_GRAPHICS=konsole`: lo mismo, puesto en el mismo lugar. Y kitty por su manera de siempre sigue igual.
- La prueba al azar tiene ahora `:graphics konsole` entre sus comandos. Al cambiar su recorrido encontró el defecto del pegado de filas, que no tiene que ver con Konsole. Corregido; después, 4.5 millones de acciones sin fallo.
- Lo que no puedo ver en una captura: si la imagen parpadea al mover la hoja rápido en Konsole. Falta el video de Omar.

**Prueba de Omar (paso 3.14):** en Konsole 26.8.3 sobre Hyprland, con video. El programa reconoció Konsole solo y puso la imagen con sus píxeles; se movió con la hoja sin dejar restos, `u` la quitó limpia, y Tab completó `:image` y `:e`. Las fórmulas de `formulasmath.odt` se ven bien. Dos cosas que anotó o que se ven en el video, y que vienen de Konsole y no del programa:

- "Pierde un poco la calidad": la imagen se ve más suave que en kitty y Ghostty. Su pantalla tiene escala, y Konsole ajusta cada imagen a sus píxeles de antes de la escala (`pixmap.scaled(c * fontWidth, r * fontHeight)`, leído en su código) y luego la agranda. El programa ya le envía justo esos píxeles; enviar más no sirve.
- Las letras salen muy separadas, también en la consola fuera del programa: el perfil de Konsole usa una fuente que no es de ancho fijo. Por eso caben menos columnas y la cinta abrevia sus botones.

Candidatos para lo que sigue, sin orden decidido:

- Tablas: una vista compacta sin regla entre filas; pegar en celdas el texto con tabuladores que se copia de una hoja de cálculo.
- Imágenes: texto al lado de la imagen, GIF; un solo codificador de base64.
- Fórmulas: leer las escritas en LibreOffice (traducir su notación a LaTeX); el tamaño exacto en el `.fodt`; en medio de un renglón de texto; signos sueltos por su nombre al escribir (`\alpha` y Tab); en kitty, compuestas con tipografía de imprenta; letras cursivas para las variables.
- Tab: completar también los nombres de los comandos, y los de `\alpha` dentro de `:math`.
- En kitty, subíndices y exponentes de cualquier letra con su protocolo de tamaño de texto, cuando Ghostty también lo dibuje.
- Cuentas (`3dd`, `d2w`) y repetir con `.`.
- Buscar (`/`) y reemplazar.
- Ortografía: una pestaña Review en la cinta, elegir los idiomas una sola vez en un archivo de configuración, e "ignorar" una palabra solo en el documento abierto.
- Incrustar una fuente en el PDF, para tener letras fuera de Europa occidental.
