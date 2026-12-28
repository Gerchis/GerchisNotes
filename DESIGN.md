# Diseño

Pensado para una ventana de 380 px de ancho (mínimo 220×110). La implementación y los valores exactos están en `src/App.css`.

## Estilo y paleta

Se eligen por separado en los submenús «Estilo» y «Paleta» (tras «Tema»), que se añaden al final del menú contextual nativo de WebView2 (`src-tauri/src/context_menu.rs`) sin quitarle ninguna opción, y se recuerdan entre sesiones (`src/lib/appearance.ts`). Se aplican como `data-style` y `data-palette` en `<html>`, y cada uno solo redefine tokens.

| Estilo | Forma |
|---|---|
| Suave (por defecto) | Amable y redondeado: tarjetas que flotan con sombra suave, píldoras, círculos y Nunito con títulos en 800 |
| Nítido | Esquinas cortas (4 a 8 px), bordes de 1 px en lugar de sombras, casillas cuadradas y Segoe UI con títulos en 650 |
| Cristal | Tarjetas de vidrio esmerilado (translúcidas y con desenfoque) sobre un fondo muy transparente, radios grandes y sombras amplias. Con `prefers-reduced-transparency`, tarjetas opacas |
| Papel | Editorial: Georgia, fondo opaco, sin tarjetas, filetes entre tareas, doble filete bajo el calendario, día en cursiva y secciones en versalitas espaciadas |
| Bloque | Neobrutalista: Bahnschrift, contornos de 2 px en el color del texto, sombras duras desplazadas, todo en ángulo recto |
| Terminal | Cascadia Mono a 13 px, denso y sin curvas ni sombras, secciones en mayúsculas precedidas de «#» y filas que se resaltan al pasar |

| Paleta | Neutros | Acento | Tareas | Nota |
|---|---|---|---|---|
| Menta (por defecto) | turquesa | turquesa | coral | lila |
| Arena | cálidos | terracota | azul | lila |
| Lavanda | lila | violeta | coral | verde agua |
| Grafito | grises | azul | coral | lila |
| Bosque | verdes | verde | coral | lila |
| Océano | azulados (azul marino en oscuro) | azul | coral | lila |
| Cereza | rosados | cereza | azul verdoso | lila |
| Miel | amarillos cálidos | ámbar, con texto oscuro encima | azul | lila |
| Tinta | grises puros | el color del texto (monocromo de alto contraste) | coral | lila |

Solo Menta y Suave están en `src/App.css`, como valores de `:root`: son la base de la que parten las demás y están siempre. El resto de paletas y estilos se definen en la plantilla del CSS del usuario (`src-tauri/templates/style.css`), que se copia en `config/styles/style.css` la primera vez. Los submenús muestran lo que hay en ese archivo, en su orden, con el nombre de `--name`. Para añadir una paleta a la aplicación, se añade su bloque `:root[data-palette="…"]` a la plantilla, con `--name` y los tokens de color que cambian respecto a Menta. Lo mismo vale para un estilo, con los tokens de forma respecto a Suave.

El usuario puede cambiar, quitar o añadir paletas y estilos en su archivo (ver [docs/manual.es.md](docs/manual.es.md)). Por eso los tokens y las claves de paletas y estilos son un contrato público: renombrar uno rompe el CSS de los usuarios.

## Color

Claro u oscuro según Windows o según el submenú «Tema» del menú contextual, con `light-dark()` y tokens en `:root`. En «Menta», los neutros llevan un ligero tinte turquesa (tono 185); las demás paletas mantienen sus luminosidades y cambian el tono.

| Token | Uso |
|---|---|
| `--bg-solid`, `--bg` | Fondo de la ventana; `--bg` es translúcido (62 % en «Suave» y «Nítido», 30 % en «Cristal», 82 % en «Terminal») sobre el efecto acrílico, y opaco con `prefers-reduced-transparency` |
| `--panel` | Tarjetas: calendario, campo de nueva tarea, tareas y nota |
| `--hover`, `--line` | Estados, día de hoy, código dentro de la nota |
| `--text`, `--muted` | Texto principal y secundario |
| `--accent` | Selección, foco, casillas y etiqueta «Hoy» |
| `--accent-text` | Enlaces y texto en el color del acento |
| `--on-accent` | Texto sobre el acento |
| `--task` | Marca de tareas pendientes |
| `--task-done` | Marca de días con todas las tareas completadas |
| `--note` | Marca de nota y borde de las citas |
| `--alert-*` | Conflictos y errores |
| `--shadow` | Color de las sombras `--soft` y `--soft-sm` |

El acento se reserva para selección, estado y acciones.

## Tipografía

Cada estilo fija la familia (`--font`), el tamaño base (`--font-size`, 14 px en «Suave») y el peso de títulos y secciones (`--strong`). Nunito va incluida en la aplicación con `@fontsource-variable/nunito`; las demás son fuentes de Windows. Día 19 px, mes 15 px, secciones 14 px, auxiliares 12 px. Cascadia Mono solo en código.

## Estructura

- El calendario es una tarjeta fija arriba y el día se desplaza debajo. Con menos de 620 px de alto y el calendario desplegado se desplaza todo junto.
- Calendario, tareas y nota se pliegan desde su título, con la flecha junto al texto.
- La cabecera del calendario lleva el reloj (hora y minutos del mismo tamaño y peso que la fecha de al lado, con cifras tabulares; «a. m.»/«p. m.» a 11 px en `--muted`) antes de «Hoy», visible también con el calendario plegado. Su menú contextual elige 12 o 24 horas (`src/lib/clock.ts`).
- Por debajo de 300 px de ancho se reduce el margen a 8 px y se abrevia el mes.
- Siempre seis semanas, para que la ventana no salte al cambiar de mes. La primera columna es el primer día de la semana elegido (por defecto, el del idioma).
- Con tareas y nota desplegadas, un asa entre las dos reparte el espacio (`src/components/Splitter.tsx`): una raya corta y tenue en `--muted` que se marca al pasar, y pasa a `--accent` al enfocarla o arrastrarla; horizontal en vertical y vertical en horizontal.
- Al desplazar las tareas, las madres de la primera visible se quedan fijas arriba, con fondo opaco aunque el estilo tenga tarjetas translúcidas.
- Las formas salen de los tokens `--radius-*`, `--soft`, `--soft-sm`, `--card`, `--card-border`, `--backdrop` y `--bg-alpha`, y los títulos de `--title-*` y `--section-*`. En «Suave»: días en círculo (píldora si la ventana es muy estrecha), botones y campo de nueva tarea en píldora, tarjetas con radio de 14 a 18 px y casillas circulares.
- Las etiquetas de una tarea (`src/components/TaskView.tsx`) van a la derecha del título, primero la prioridad, luego la hora y luego el temporizador, y si no caben saltan debajo. Son píldoras de 12 px con cifras tabulares y `--radius-pill` (10 px como mucho, por si ocupan varias líneas). Al editar se ve el texto tal cual, sin píldoras. Los enlaces se quedan en su sitio del título, con el dominio, en `--accent-text` y subrayados. El temporizador (`src/components/TimerTag.tsx`) es la única que se pulsa: lleva el icono de lo que hará el botón (iniciar o pausar) y, con tiempo transcurrido, otra píldora al lado para reiniciar. En las completadas y las previstas solo se ve, con un cronómetro para no confundirla con una hora. Las que avisan (`[15:00!]`, `[30m!]`) llevan una campana detrás del texto, salvo en las completadas, y lo dicen en su `aria-label`: «Límite a las 15:00, con aviso».

  | Etiqueta | Color |
  |---|---|
  | Hora lejana, de otro día o de una tarea completada | `--muted` sobre `--hover`, con borde `--line` |
  | Faltan 15 minutos o menos | `--accent-text`, con borde, y el tiempo que queda |
  | Dentro del tramo | `--on-accent` sobre `--accent` |
  | Pasada | `--alert-text` sobre `--alert-bg`, con un reloj |
  | Prioridad | `--text` en negrita, con borde `--task`; `!` o `!!` |
  | Temporizador parado, o de una tarea completada | `--muted` sobre `--hover`, con borde `--line` |
  | Temporizador en marcha | `--on-accent` sobre `--accent` |
  | Cuenta atrás pasada de cero, en marcha o en pausa | `--alert-text` sobre `--alert-bg`, con el signo `−` |

- Las categorías (`#trabajo`) y las personas (`@Ana`) se quedan en su sitio del título, en peso 600 y sin píldora. Son botones que filtran la lista; la del filtro activo lleva un anillo de su color. Cada categoría tiene uno de 8 tonos, que sale de su nombre y gira el de `--accent-text` con la misma luminosidad; en «Tinta» no hay color. Las personas van en el color del texto. El filtro se ve en una barra de 12 px entre «Añadir tarea» y la lista, con su recuento y una ✕. Con él, las asas se apagan, y las madres que solo dan contexto van en `--muted` y sin ✕.
- Cada tarea y la nota son tarjetas, con sombra en «Suave» y con borde en «Nítido». Sin ventanas modales.

## Accesibilidad

Calendario como `grid` con una sola parada de tabulador y etiquetas completas por día. Las marcas se distinguen también por su forma (punto para tareas, raya para nota). La casilla «en curso» se distingue por el guion. Las etiquetas no dependen solo del color y llevan su texto completo en `aria-label` y `title` («Límite a las 15:00, ha pasado hace 5 minutos»); que una hora cambie de estado no se anuncia, y que una cuenta atrás llegue a cero, sí, una vez. El botón de un temporizador dice la acción y la duración, no el tiempo, que cambia cada segundo. El asa entre tareas y nota es un `separator` enfocable con su valor en porcentaje y se maneja con las flechas, Inicio, Fin e Intro. Foco visible, `prefers-reduced-motion` y `forced-colors` contemplados (en alto contraste las tarjetas pasan a tener borde).
