# Retro Writer — Estado del arte

**Proyecto Retro Office · Documento 00 · 1 de diciembre de 2026**

Este documento responde cuatro preguntas antes de escribir código: qué antecedentes existen, qué proyectos de código abierto lo han intentado, con qué lenguajes y librerías conviene construirlo, y cómo se estructura un editor de terminal. Cierra con los riesgos y una recomendación preliminar.

## Resumen

1. **El género está vivo, pero el hueco existe.** Hay al menos seis procesadores de texto de terminal en desarrollo, la mayoría nacidos entre 2025 y 2026. Ninguno combina hoja con regla, cinta de herramientas, teclado modal con ratón y ODT como formato nativo.
2. **La decisión que más pesa no es el lenguaje, sino cómo se corresponde la rejilla de la terminal con la hoja de papel** (sección 1). De ella dependen la regla, el justificado, la paginación y el exportador a PDF.
3. **Stack recomendado:** Rust con ratatui y crossterm si la meta es una herramienta para compartir; Python con Textual y odfdo si la meta es tener un prototipo pronto (sección 4).
4. **El "toque moderno" ya está en kitty:** ratón, teclado sin ambigüedades, texto de varios tamaños e imágenes dentro de la terminal.
5. **Riesgo principal:** abrir un `.odt` hecho en LibreOffice y destruirlo al guardar. Esa política se fija desde el paso 0 (sección 7).

---

## 1. El problema de fondo: rejilla contra hoja

Una terminal es una rejilla de celdas del mismo tamaño. Writer trabaja sobre una hoja medida en centímetros, con fuentes proporcionales. Lo que separa a un procesador de texto de un editor de texto es justamente que el primero conoce las dimensiones físicas de la página [5]. Todos los proyectos de este documento tuvieron que decidir cómo cruzar ese puente, y hay tres respuestas:

| Modelo | Cómo funciona | Quién lo usa | Costo |
|---|---|---|---|
| **A. Máquina de escribir** | El documento usa fuente monoespaciada: una celda en pantalla es un carácter en el papel. Lo que se ve es lo que se imprime. | WordStar y los procesadores de la era de impresoras de paso fijo | Todo documento sale con aspecto de máquina de escribir |
| **B. Aproximado** | La pantalla muestra estructura y atributos; los saltos de línea reales los decide el exportador con fuentes proporcionales. | WordGrinder, que declara no ser WYSIWYG [2]; TUI_Word_Processor, donde la rejilla del editor y el papel son ajustes separados [9] | La hoja y la regla en pantalla no coinciden con el papel |
| **C. Híbrido moderno** | Se edita en rejilla y una vista previa real se dibuja como imagen dentro de la terminal, o con texto escalado. | WordPerfect para UNIX ya ofrecía vista previa en terminales gráficas [6] | Más trabajo; depende de la terminal |

Números del modelo A, para dimensionar la interfaz:

- A 10 caracteres por pulgada y 6 líneas por pulgada (la medida clásica de máquina de escribir, que equivale a Courier de 12 puntos), una hoja Carta mide **85 × 66 celdas**. Con márgenes de una pulgada quedan **65 columnas × 54 líneas** de texto.
- Una hoja A4 mide 82 × 70 celdas.
- Una pulgada son exactamente 10 columnas, así que una regla en pulgadas cae en columnas enteras. Un centímetro son 3.94 columnas: una regla en centímetros lleva marcas aproximadas.

A y C no se excluyen: A da una primera versión honesta (la regla significa algo, la paginación es contar líneas) y C se puede añadir después como vista previa.

---

## 2. Antecedentes históricos

| Programa | Año | Qué aportó | Qué rescatar |
|---|---|---|---|
| **WordStar** (MicroPro) | 1978 | Edición sin modos con el "diamante" Ctrl+E/S/D/X y menús de prefijo: Ctrl+K para archivo y bloques, Ctrl+O para formato en pantalla, Ctrl+P para negrita o subrayado. Mostraba los saltos de página mientras se escribía. | Prefijos mnemónicos y ayuda siempre visible. Su versión final (7.0, 1992) ya tenía ratón [8]. Se puede probar hoy: el archivo completo está publicado gratis desde 2024 [7]. |
| **WordPerfect** 4.2 – 5.1 | 1986 – 1989 | Pantalla casi vacía, teclas de función y "Reveal Codes": el documento visto como texto con códigos de formato intercalados. La 5.1 añadió menús desplegables y ratón. | Es el antecedente más cercano a Retro Writer, y la versión para terminales UNIX corre en Linux moderno gracias al port de Tavis Ormandy [4][6]. |
| **Microsoft Word para DOS** | 1983 | Ratón desde la primera versión; negrita, cursiva y subrayado visibles en pantalla. Internamente usa una *piece table*, estructura heredada del editor Bravo de Xerox [17]. | Ergonomía híbrida teclado + ratón, cuarenta años antes. |
| **StarWriter** (Star Division) | 1985 | Procesador en modo texto escrito por Marco Börries para Z80 y CP/M, portado después a DOS. Se convirtió en StarOffice, luego OpenOffice.org y LibreOffice [16]. | El formato ODT desciende de un procesador de modo texto. Retro Writer es, en cierto sentido, volver al origen de Writer. |
| **Turbo Vision** y **MS-DOS Editor** | 1990 – 1991 | El aspecto canónico del software de DOS: barra de menús, diálogos, sombras y ratón, todo en modo texto. | Sigue vivo en un port moderno, multiplataforma y con Unicode [13]. |

---

## 3. Proyectos de código abierto vigentes

| Proyecto | Stack | Qué hace | Qué le falta frente a Retro Writer |
|---|---|---|---|
| **WordGrinder** [1][2] | C y Lua (Luau), ncurses; interfaz gráfica opcional | El veterano: nació en 2007 y su versión 0.9 es de enero de 2025. Estilos de párrafo y de carácter, menús, corrector, ratón desde la 0.9. Importa y exporta OpenDocument, HTML y Markdown; exporta LaTeX y troff. Formato nativo de texto plano (`.wg`). Está en AUR. | No es WYSIWYG: sin hoja, regla ni paginación en pantalla. ODT es intercambio, no formato nativo. Sin PDF. |
| **Underwood** [10] | Python y curses | De 2026, inspirado en WordPerfect para DOS, con interfaz bilingüe español/inglés. Guarda RTF, DOCX y Markdown; corrector en español e inglés; selección con ratón. Exporta PDF a través de LibreOffice. Tiene un fork reescrito en Go (Lightwrite). | Sin ODT. Empaquetado para Debian. |
| **TUI_Word_Processor** [9] | Python, solo librería estándar | Estilos, títulos numerados, referencias cruzadas e imágenes. Exporta PDF con un compositor tipográfico propio, además de ODT y DOCX. | Formato nativo propio (`.wpj`); ODT solo de salida. |
| **Ordet** [11] | Rust, con framework de interfaz propio | Estilo WordStar (prefijos Ctrl+K y Ctrl+O), regla de márgenes, alineación izquierda / centro / derecha / justificado, negrita y cursiva, ratón. | Sin ODT, sin PDF, sin impresión. Recién nacido (0.1). |
| **tuidoc** [12] | Rust | Edita `.docx` con teclas modales tipo vim (Normal, Insertar, Visual) y ratón. Al guardar reescribe solo los párrafos editados y deja intacto todo lo demás. | Sin paginación ni impresión; no cambia la alineación; es DOCX, no ODT. |
| **pure** | Rust | Documentos estructurados en un formato propio y Markdown. | No apunta a formatos de oficina. |
| **Microsoft Edit** [3] | Rust, interfaz propia | De 2025: editor sin modos, con barra de menús y ratón, en menos de 250 kB. | Es editor de texto plano. Sirve como referencia de menús y ratón en una terminal moderna. |
| **Turbo** [13] | C++, Turbo Vision y Scintilla | Editor experimental que demuestra el Turbo Vision moderno. | Editor de texto plano. |
| **Helix** [18] | Rust | Editor modal con arquitectura documentada en capas (núcleo, vista, terminal) sobre una *rope*. | Editor de código. Sirve como referencia de arquitectura. |

**Lectura del panorama**

- Cada proyecto resuelve una pieza: Ordet la regla y la alineación; tuidoc el teclado modal con ratón y el respeto al documento ajeno; TUI_Word_Processor el PDF propio; Underwood la estética WordPerfect; WordGrinder el ODT de ida y vuelta.
- Nadie junta las piezas que pides: hoja con regla fiel al papel, cinta, teclado modal más ratón y ODT nativo. Ese es el espacio de Retro Writer.
- Vale la pena una hora de prueba antes de diseñar: WordGrinder (AUR), WordPerfect para UNIX (wpunix), y Ordet y tuidoc compilados con cargo. Usarlos enseña más sobre ergonomía que leer sobre ellos.
- Para el resto de Retro Office ya hay referentes de terminal: sc-im (hoja de cálculo) y presenterm (presentaciones).

---

## 4. Lenguajes y librerías

### 4.1 Stacks viables

| Stack | Interfaz | ODT | PDF | Distribución en Arch | Perfil |
|---|---|---|---|---|---|
| **Rust** | ratatui 0.30 [14] con crossterm (ratón y teclado extendido) | A mano con `zip` y `quick-xml`; los crates dedicados a ODT son muy jóvenes | Typst embebido como librería [20], o generador propio | Un solo binario; `cargo install` o PKGBUILD | Herramienta seria para compartir. Curva de aprendizaje alta. |
| **Python** | Textual (widgets, estilos tipo CSS, ratón) o curses | **odfdo**: activo, versión 3.23 de julio de 2026, solo depende de lxml [19] | reportlab, fpdf2 o LibreOffice | pipx o PKGBUILD; requiere intérprete y arranca más lento | Prototipo rápido; el ODT ya está resuelto. Es el camino de Underwood y TUI_Word_Processor. |
| **Go** | Bubble Tea v2 (febrero de 2026) con Lip Gloss [15] | go-odf/odf (joven) o a mano con la librería estándar [21] | Typst o LibreOffice como programas externos | Un solo binario estático | Punto medio: lenguaje sencillo y fácil de distribuir. |
| **C++** | Turbo Vision moderno: menús, diálogos, ventanas y ratón ya hechos [13] | A mano con libzip y pugixml | cairo con pango, o libharu | CMake y PKGBUILD | Máxima autenticidad retro. C++ y un framework sin versiones estables. |

Otras opciones con menos tracción para este caso: C con ncurses o notcurses, y el esquema de WordGrinder (núcleo en C, lógica en Lua).

### 4.2 Capacidades de la terminal

| Capacidad | Para qué sirve aquí | Soporte |
|---|---|---|
| Atributos de texto (negrita, cursiva, subrayado, subrayado ondulado) | Mostrar el formato tal cual, y marcar errores de ortografía a futuro | Universal en terminales modernas |
| Ratón (seguimiento xterm en modo SGR) | Clic para mover el cursor, arrastre para seleccionar, rueda, botones de la cinta | Universal; lo exponen todas las librerías de 4.1 |
| Protocolo de teclado de kitty | Distinguir Ctrl+I de Tab y Ctrl+M de Enter; combinaciones con Shift | kitty, Alacritty, foot, Ghostty, iTerm2, rio y WezTerm [23] |
| Protocolo de tamaños de texto de kitty | Títulos a doble o triple tamaño, superíndices reales | kitty 0.40 o posterior; hoy, prácticamente solo kitty [22] |
| Protocolo gráfico de kitty | Vista previa de la página como imagen; imágenes en el documento | kitty, Ghostty y WezTerm, entre otras |
| Salida sincronizada | Redibujar sin parpadeo | Amplio |

Como trabajas en kitty, tienes todas disponibles. Para otras terminales conviene tratarlas como mejora progresiva: el programa funciona sin ellas y las aprovecha si existen. Una advertencia: las librerías de interfaz dibujan sobre un búfer de celdas iguales y no entienden texto escalado, así que los títulos grandes son un experimento para después, no parte de la primera versión.

### 4.3 El formato ODT

- Un `.odt` es un ZIP con una entrada `mimetype` (la primera, sin comprimir), `META-INF/manifest.xml`, `content.xml` con el texto, `styles.xml` con estilos y página, y `meta.xml` [21].
- Lo que pide la primera versión cabe en pocos elementos: párrafo (`text:p`), tramo (`text:span`) y estilos automáticos con `fo:font-weight="bold"`, `fo:font-style="italic"`, `style:text-underline-style="solid"` y `fo:text-align` con valores `start`, `center`, `end` y `justify`. El tamaño de hoja y los márgenes van en `style:page-layout`.
- Atajo para desarrollo: el **ODT plano** (`.fodt`) es el mismo documento en un solo archivo XML, sin ZIP. LibreOffice lo abre directo y se puede leer y comparar con `diff`.

### 4.4 Exportar a PDF

| Ruta | Cómo | A favor | En contra |
|---|---|---|---|
| LibreOffice sin interfaz | `soffice --headless --convert-to pdf archivo.odt` | Cero código; resultado idéntico al de Writer. Es lo que hace Underwood [10]. | Dependencia pesada y varios segundos de arranque por conversión [20]. |
| Typst como motor | Generar un `.typ` y compilarlo, por línea de comandos o embebido en el binario | Rápido, buena tipografía, sin dependencias externas si se embebe | Un formato intermedio más que mantener |
| Generador propio | Escribir el PDF directamente | Con el modelo A es casi trivial: Courier de 12 puntos mide exactamente 10 caracteres por pulgada, y las fuentes estándar de PDF cubren el español sin incrustar nada | Con fuentes proporcionales se convierte en un compositor tipográfico completo, como el de TUI_Word_Processor [9] |

---

## 5. Estructura de un editor de texto de terminal

```
tecla / clic ──► evento ──► comando ──► documento ──► maquetación ──► pantalla
                (parser)   (teclado,    (párrafos,    (líneas,        (cinta,
                            cinta,       tramos,       páginas,        regla,
                            ratón)       deshacer)     mapa cursor)    hoja)
                                            │
                                            └──► archivo ODT · exportación PDF
```

| Pieza | Qué hace | Nota para Retro Writer |
|---|---|---|
| **Capa de terminal** | Pone la terminal en modo *raw* (sin eco ni búfer de línea) y pantalla alterna, activa ratón y teclado extendido, traduce secuencias de escape a eventos y envía a pantalla solo las celdas que cambiaron. | La entrega la librería de interfaz. |
| **Bucle de eventos** | Evento → comando → cambio de estado → redibujar. | Sin temporizador: se redibuja solo cuando algo cambia. |
| **Registro de comandos** | Cada acción ("negrita", "centrar", "guardar") es un comando con nombre. | **La clave de la ergonomía híbrida.** El atajo, el botón de la cinta, el clic y la línea `:` invocan el mismo comando. Helix separa así comandos y mapas de teclas [18]; tuidoc demuestra que modal y ratón conviven [12]. |
| **Modos y mapas de teclas** | Tabla de modo y secuencia de teclas a comando. | Un perfil clásico sin modos es solo otra tabla. |
| **Modelo del documento** | Estructura en memoria del texto y su formato. | La unidad es el párrafo, no la línea: Documento → Párrafos (con alineación) → Tramos (texto más negrita, cursiva, subrayado). Calca la estructura de ODT. |
| **Almacenamiento del texto** | Estructura que abarata insertar y borrar: *gap buffer* (Emacs), *piece table* (Bravo, Word, VS Code) [17] o *rope* (Helix) [18]. | Con el párrafo como unidad, una cadena por párrafo basta para empezar. |
| **Maquetador** | Parte los párrafos en líneas visuales, aplica la alineación, reparte las líneas en páginas y mantiene el mapa entre posición en el documento y (página, fila, columna). | **El corazón del proyecto.** De ese mapa dependen el movimiento del cursor, el clic del ratón, la regla y el desplazamiento. El justificado se calcula aquí repartiendo espacios y nunca se guarda en el documento. |
| **Vista** | Dibuja cinta, regla, hoja con márgenes, barra de estado y diálogos. | Función pura del estado: mismo estado, misma pantalla. Eso permite probar con capturas de texto. |
| **Deshacer y rehacer** | Pila de operaciones inversas, agrupando ráfagas de tecleo. | Se diseña desde el inicio; añadirlo después obliga a reescribir el modelo. |
| **Persistencia** | Lee y escribe ODT, exporta PDF. | Aislada: el núcleo no sabe nada de XML. |

Hay dos tradiciones para guardar el formato: códigos intercalados en el texto (WordStar, WordPerfect) o tramos con propiedades (Word, ODT). Como el destino es ODT, la segunda evita traducir en cada guardado.

Lecturas para profundizar: el tutorial *Build Your Own Text Editor* (basado en kilo, un editor en unas mil líneas de C), el documento de arquitectura de Helix [18] y el artículo *Data Structures for Text Sequences* de Charles Crowley.

---

## 6. Boceto de referencia

Punto de partida para discutir, a escala reducida (la hoja real mide 85 columnas). No es una decisión de diseño.

```
┌───────────────────────────────────────────────────────────── Retro Writer ─┐
│  Archivo  [Inicio]                                                         │
│  N  K  S  │  Izquierda  Centro  Derecha  [Justificado]                     │
├────────────────────────────────────────────────────────────────────────────┤
│          0────·────1────·────2────·────3────·────4────·────5────           │
│     ┌──────────────────────────────────────────────────────────────┐       │
│     │                                                              │▒      │
│     │    Informe de laboratorio                                    │▒      │
│     │                                                              │▒      │
│     │    El  sistema  de  control  se  probó  con  tres  cargas    │▒      │
│     │    distintas y en todos los casos el error se mantuvo por    │▒      │
│     │    debajo  del  dos  por  ciento, dentro de la tolerancia    │▒      │
│     │    fijada.█                                                  │▒      │
│     │                                                              │▒      │
│     └──────────────────────────────────────────────────────────────┘▒      │
│      ▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒      │
├────────────────────────────────────────────────────────────────────────────┤
│ NORMAL │ Pág 1/1 │ Lín 7 Col 8 │ 33 palabras │ informe.odt [+]             │
└────────────────────────────────────────────────────────────────────────────┘
```

El párrafo del boceto está justificado con el algoritmo más simple (repartir espacios enteros): los huecos desiguales que se ven son el aspecto real del justificado en rejilla.

---

## 7. Riesgos conocidos

| Riesgo | Por qué importa | Mitigación |
|---|---|---|
| **Destruir documentos ajenos** | Un `.odt` de LibreOffice trae tablas, imágenes y estilos. Si se lee a un modelo reducido y se reescribe, todo eso se pierde. | Fijar la política desde el inicio: conservar intacto lo no soportado, como hace tuidoc con DOCX [12], o abrir como importación y avisar antes de guardar. |
| **Ctrl+I es Tab** | En el protocolo clásico ambas teclas envían el mismo byte, igual que Ctrl+M y Enter [23]. El atajo de cursiva de Word no se puede distinguir. | Activar el protocolo de teclado de kitty y definir atajos alternos para terminales sin él. |
| **Justificado en rejilla** | Solo se pueden repartir espacios enteros; aparecen huecos desiguales. | Aceptarlo como estética de máquina de escribir, o alternar el lado por el que se reparte en cada línea. |
| **Cursiva** | Depende de que la fuente de la terminal tenga variante cursiva. | Indicador alterno configurable (color). |
| **Ancho de caracteres** | Acentos compuestos, emoji y caracteres asiáticos ocupan cero, una o dos celdas. | Medir por grupos de grafemas con tablas de ancho Unicode desde el primer día. |
| **Ancho de la hoja** | Carta a 10 caracteres por pulgada son 85 columnas, más la interfaz. | Desplazamiento horizontal en terminales angostas. |
| **Crecimiento del alcance** | Tablas, imágenes, estilos, corrector... | Primera versión cerrada: lo de la lista inicial y nada más. |

---

## 8. Recomendación preliminar

Sujeta a las decisiones de arranque, que se registran en `01-decisiones.md`.

| Tema | Recomendación | Alternativa |
|---|---|---|
| Modelo de hoja | A, máquina de escribir, con el maquetador aislado para añadir vista previa después | B, aproximado con fuentes proporcionales |
| Lenguaje | Rust con ratatui y crossterm, en tres módulos: núcleo (documento y maquetación), formato (ODT y PDF) y aplicación de terminal. El núcleo se reutiliza en futuras piezas de Retro Office | Python con Textual y odfdo |
| Formato | ODT nativo con alcance acotado; `.fodt` durante el desarrollo | Formato propio con importación y exportación |
| PDF | Generador propio (viable con el modelo A) | LibreOffice sin interfaz |
| Teclado | Modal tipo vim con el ratón siempre activo; atajos, cinta y clics sobre los mismos comandos | Sin modos, estilo Word o WordStar |

Primer hito propuesto una vez tomadas las decisiones: un "hola, hoja" que dibuje la hoja con su regla, acepte texto, lo ajuste a los márgenes y lo guarde como `.fodt` que LibreOffice abra.

---

## Fuentes

1. WordGrinder, repositorio — https://github.com/davidgiven/wordgrinder
2. WordGrinder, descripción del paquete — https://mankier.com/package/wordgrinder · AUR — https://aur.archlinux.org/packages/wordgrinder/
3. Microsoft Edit — https://learn.microsoft.com/en-au/windows/edit/ · https://www.infoq.com/news/2025/05/microsoft-edit-new-tui-editor
4. WordPerfect para UNIX en Linux (wpunix) — https://github.com/taviso/wpunix
5. wpunix, preguntas frecuentes — https://github.com/taviso/wpunix/wiki/FAQ
6. Tavis Ormandy, *WordPerfect for UNIX* — https://cmpxchg8b.com/wordperfect.html · The Register — https://theregister.com/2022/07/20/wordperfect_for_unix_for_linux
7. Robert J. Sawyer, archivo completo de WordStar 7 — https://sfwriter.com/ws7.htm
8. Tom's Hardware sobre el archivo de WordStar 7 — https://www.tomshardware.com/software/cult-sci-fi-author-repackages-wordstar-7-dos-680mb-zip-has-software-emulators-manuals-and-tips-squished-in
9. TUI_Word_Processor — https://github.com/sbuhlert/TUI_Word_Processor/releases/tag/export
10. Underwood — https://github.com/SilvestreParbut/Underwood/releases/tag/underwood-2.1 · fork Lightwrite — https://github.com/magiccityreader/Lightwrite
11. Ordet — https://github.com/LeonardoAmadeo/Ordet
12. tuidoc — https://github.com/christianhelle/tuidoc
13. Turbo Vision moderno — https://github.com/magiblot/tvision · Turbo — https://www.github.com/magiblot/turbo
14. Ratatui 0.30 — https://ratatui.rs/highlights/v030/
15. Bubble Tea v2 — https://charm.land/blog/v2/
16. Historia de StarWriter y StarOffice — https://en.wikipedia.org/wiki/StarOffice · https://www.libreoffice.org/about-us/libreoffice-timeline/
17. *Piece table* — https://en.wikipedia.org/wiki/Piece_table
18. Helix, repositorio y documento de arquitectura (`docs/architecture.md`) — https://github.com/helix-editor/helix
19. odfdo — https://pypi.org/project/odfdo/
20. Typst embebido y comparación con LibreOffice sin interfaz — https://docs.rs/crate/typst-bake/0.1.3 · https://githubnewbie0.github.io/odf-kit/guides/odt-to-typst-pdf.html
21. go-odf/odf y estructura del paquete ODT — https://pkg.go.dev/github.com/go-odf/odf@v0.1.0
22. kitty, protocolo de tamaños de texto — https://sw.kovidgoyal.net/kitty/text-sizing-protocol/
23. kitty, protocolo de teclado — https://sw.kovidgoyal.net/kitty/keyboard-protocol/ · terminales compatibles — https://blessed.readthedocs.io/en/1.40/keyboard_kitty.html

Páginas que no se pudieron leer completas: la lista de proyectos del tema `wordprocessor` en GitHub muestra 20 de 52 repositorios, así que puede haber más procesadores de terminal que los listados aquí. Los datos de **pure** provienen solo de su descripción pública.
