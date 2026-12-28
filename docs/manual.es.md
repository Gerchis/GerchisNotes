# Manual de Gerchis' Notes

Manual de uso detallado, en español. El resumen y la instalación están en el [README](../README.md); la API, la CLI, el MCP y los hooks, en [api.md](api.md).

Aplicación de escritorio para apuntar notas y gestionar tareas por día. Una ventana estrecha, siempre encima de las demás, con un calendario arriba y el día seleccionado debajo.

Hecha con Tauri 2, React 19 y TypeScript. Todo se guarda en local.

## Puesta en marcha

Requisitos: Node 26 o posterior (los tests usan `Temporal`), pnpm, Rust y las herramientas de C++ de Visual Studio (SQLite se compila desde el código fuente).

```sh
pnpm install
pnpm tauri dev      # desarrollo
pnpm tauri build    # instalador en src-tauri/target/release/bundle
```

Si tienes instalada una versión anterior con el nombre «Notas diarias», desinstálala antes de instalar Gerchis' Notes: el instalador nuevo no la reconoce como la misma aplicación (ver «Nombre oficial» en [docs/arquitectura.md](arquitectura.md)). Tus notas, tareas y configuración no se tocan.

Tests:

```sh
pnpm test                       # fechas, calendario, reloj, idiomas, tareas, etiquetas y estilos del usuario
cd src-tauri && cargo test      # notas, tareas, etiquetas, tareas recursivas, idiomas y preferencias de la ventana
```

Consumo de RAM, con la aplicación abierta (ver «Memoria» en [docs/arquitectura.md](arquitectura.md)):

```powershell
powershell -File scripts/measure-memory.ps1
```

## Uso

**Calendario.** Al abrir se selecciona el día actual. En su cabecera está la hora del sistema, al minuto; clic derecho sobre ella permite elegir el formato de 12 o 24 horas, que se recuerda. Clic derecho sobre la cuadrícula → **Primer día de la semana** → **Según el idioma** (por defecto: domingo en inglés de EE. UU., lunes en español), **Lunes** o **Domingo**; también se recuerda. Un punto indica tareas pendientes y una raya, que hay nota. Clic derecho sobre otro día con tareas pendientes ofrece «Importar tareas incompletas»: las tareas sin completar pasan al día seleccionado, al final de la lista. Las completadas se quedan siempre en su día, junto con sus tareas madre, que les dan contexto. Si una madre tiene subtareas completadas y pendientes, se duplica en el día seleccionado y solo se llevan las pendientes. Una madre pendiente con todas sus subtareas completadas también se duplica, sola. En los dos casos, la madre original se marca como completada, así que en el día de origen no queda nada pendiente. Si en el día seleccionado ya hay una tarea con el mismo texto, a cualquier nivel, se reutiliza donde está en vez de duplicarla, y se queda con el estado menos avanzado de las dos: pendiente antes que en curso, y cualquiera de las dos antes que completada.

**Desplegar y ocultar.** Calendario, tareas y nota se pliegan por separado pulsando su título, y la aplicación recuerda cómo los dejaste. Con el calendario plegado, su cabecera muestra el día y las flechas pasan al anterior o al siguiente.

**Repartir el espacio.** Con tareas y nota desplegadas, entre las dos hay un asa que se arrastra para dar más sitio a una u otra (arriba y abajo en vertical, a los lados en horizontal); ninguna baja de un mínimo. Doble clic vuelve a mitad y mitad. Con el foco en el asa, las flechas la mueven de 5 en 5 %, Inicio y Fin la llevan a los extremos e Intro la centra. El reparto no se guarda: cada arranque empieza a mitad y mitad.

**Tareas.** Se escriben en «Añadir tarea…» y se confirman con Intro. Para editar una, pulsa sobre su texto; Intro o salir del campo la guarda y Esc recupera el texto anterior. Se eliminan con la ✕ al pasar el ratón. Clic derecho en la casilla (o la tecla de menú contextual) la marca «en curso» con un guion (o se la quita); sobre una completada, la reabre en curso. Completarla le quita esa marca. Las tareas en curso cuentan como pendientes.

**Ordenar y subtareas.** Cada tarea tiene un asa (⠿) a la izquierda para arrastrarla. Soltada entre dos tareas, se queda en ese hueco; soltada encima de otra, pasa a ser su subtarea (al final de las que ya tenga). Debajo de la última tarea vuelve al primer nivel. Una tarea se mueve siempre con sus subtareas, y eliminarla las elimina también. Completar una subtarea pone «en curso» a su madre si no está hecha, y así hacia arriba hasta la primera que lo esté. Esc cancela el arrastre. Para crear una subtarea directamente, haz clic derecho sobre la tarea (fuera de la casilla) y elige «Nueva subtarea»: aparece un campo debajo de sus subtareas; Intro la guarda y deja otro listo, e Intro en vacío o Esc lo cierran. Con el foco en el asa, las flechas arriba y abajo la mueven entre sus hermanas, la derecha la hace subtarea de la anterior y la izquierda la saca un nivel. En un mismo día no puede haber dos tareas con el mismo texto, sin distinguir mayúsculas, aunque estén en niveles distintos: al crear o renombrar una así, se avisa y no se guarda. Al desplazar la lista, las madres de la primera tarea visible se quedan fijas arriba para no perder el contexto.

**Etiquetas.** Dentro del texto de una tarea se puede escribir información que la aplicación muestra aparte, a la derecha del título. Por ejemplo, `Reunión con cliente [15:00-16:00] [!] https://meet.google.com/abc`.

| Se escribe | Qué es | Qué hace |
|---|---|---|
| `[15:00]` | Hora límite | Se resalta cuando faltan 15 minutos o menos, con el tiempo que queda, y desde las 15:00 cuenta como pasada |
| `[15:00-16:00]` | Tramo | Igual, pero se marca mientras dura y no cuenta como pasado hasta que termina |
| `[!]`, `[!!]` | Prioridad alta, urgente | Una marca visible |
| `https://…` | Enlace | Se muestra solo el dominio y se abre en el navegador con un clic |
| `[15:00!]`, `[15:00 !10m]` | Hora con aviso | Como la hora y, además, un aviso de Windows a las 15:00, o 10 minutos antes |
| `[30m!]` | Cuenta atrás con aviso | Como la cuenta atrás y, además, un aviso de Windows al llegar a cero |
| `#trabajo` | Categoría | Se ve en color, y al pulsarla filtra la lista |
| `[@Ana]` | Persona | Se ve como `@Ana`, y al pulsarla filtra la lista |

- Para una reunión va mejor un tramo: una hora suelta es un límite, y a esa hora ya sale como pasada.
- Van en cualquier parte del texto, separadas por espacios, y solo cuenta una hora, una prioridad y un temporizador por tarea. Las horas se escriben siempre en 24 horas y se ven como en el reloj (12 o 24). Un tramo no puede cruzar la medianoche. Lo que no se reconoce (`[borrador]`, `[25:00]`) se queda como texto.
- **Temporizadores.** `[30m]`, `[2h]` o `[1h30m]` es una cuenta atrás, y `[>]`, un cronómetro. Se ven como un botón: al pulsarlo se inicia, y al pulsarlo otra vez se pausa. Con tiempo transcurrido aparece al lado otro para reiniciarlo (↺), que está también en el menú contextual de la tarea.
  - Al pausar, al completar la tarea y al llegar a cero, el tiempo dedicado queda escrito en la etiqueta: `[30m>12m3s]`. Se puede corregir a mano, como cualquier texto.
  - Iniciarlo pone la tarea en curso. Solo hay uno en marcha a la vez: iniciar otro pausa el anterior, aunque sea de otro día.
  - Cuenta tiempo real, también con la aplicación cerrada. Al pasar de cero sigue en negativo; no completa la tarea, y solo avisa si lleva `!` (`[30m!]`).
  - Junto a las tareas pendientes se ve el total que queda en las cuentas atrás del día (`3 pendientes · 1 h 20 min`). La cuenta de una subtarea no se suma si su madre tiene otra.
  - El tiempo no cuenta para saber si dos tareas son iguales, y las copias de una tarea recursiva empiezan de cero.
  - También se manejan con `gnotes timer start`, `pause` y `reset`, con el número de la tarea (sale en `gnotes task list`); necesita la API local activada en `config.ini` (ver [`api.md`](api.md)).
- **Categorías y personas.** Puede haber varias en una tarea, y se quedan en su sitio de la frase: `Llamar a [@Ana García] #ventas`. El nombre de una categoría empieza por letra y admite letras, cifras, `-`, `_` y `/` (`#trabajo/cliente` es otra categoría, no parte de `#trabajo`). Las tareas que ya tuvieran algo como `#login` lo muestran como categoría.
  - Al pulsar una, solo se ven sus tareas del día, con sus subtareas y, atenuadas, las madres que les dan contexto. Una barra sobre la lista dice qué filtro hay y cuántas quedan.
  - Se quita con la ✕ de la barra, con Esc o pulsando otra vez la misma. También al cambiar de día. Solo hay un filtro a la vez.
  - Una tarea añadida con el filtro puesto lleva ya esa categoría o persona al final del texto.
  - Con el filtro puesto no se pueden mover tareas.
- **Avisos.** Solo avisa una etiqueta con `!`, que lleva una campana.
  - Una hora avisa en las tareas de hoy sin completar, y en un tramo cuenta el principio. La antelación llega hasta 24 horas (`!1h30m`), pero el aviso no sale antes de que empiece el día de la tarea. Una cuenta atrás avisa sea del día que sea.
  - Con **Ocultar al compartir pantalla** activado, el aviso no lleva el texto de la tarea: «Tienes una tarea a las 15:00». Con la opción desactivada, muestra el título. Los avisos que ya estén en el centro de notificaciones no cambian al activarla.
  - Pulsar el aviso mientras está en pantalla abre la ventana en ese día. Desde el centro de notificaciones no hace nada.
  - La aplicación tiene que estar en marcha, aunque sea oculta en la bandeja. Lo que tocaba con ella cerrada o el equipo suspendido solo avisa si fue hace 5 minutos o menos.
  - Se silencian en la configuración de notificaciones de Windows.
- Al pulsar la tarea se edita el texto entero, con sus etiquetas. Para quitar una, se borra.
- La hora solo se resalta en las tareas de hoy sin completar. No cambia el orden de la lista.
- Las etiquetas forman parte del texto: `Reunión [15:00]` y `Reunión [17:00]` son dos tareas distintas y pueden estar el mismo día. En una tarea recursiva, cambiar la hora la cambia también en las próximas.

**Tareas recursivas.** Clic derecho sobre una tarea (fuera de la casilla) → **Repetir** → **Cada día**, **Cada semana** o **Cada mes**. Las semanales se repiten el mismo día de la semana que la tarea, y las mensuales el mismo día del mes (o el último, si el mes es más corto). Se marcan con unas flechas en círculo junto al texto. Cada día que toca, la tarea se crea pendiente en el día de hoy, al abrir la aplicación o al cambiar de día; los días en que la aplicación no estuvo abierta no se rellenan. Si hoy ya toca, se crea al momento.

En los días futuros se ve lo planificado: el calendario marca con un rombo los días con tareas recursivas previstas, y al abrir uno aparecen arriba de la lista, con contorno discontinuo y el mismo tamaño que las demás; se desplazan junto con las tareas del día. No se pueden completar, editar, mover ni eliminar hasta que llega el día y se crean de verdad, pero clic derecho sobre una de ellas ofrece **Dejar de repetir**, igual que sobre la tarea original. No se repite lo que el día ya tenga con el mismo texto.

- Hacer recursiva una madre hace recursivas también las subtareas que tiene en ese momento, con la misma frecuencia; las que se le añadan después, no.
- Hacer recursiva una subtarea hace recursiva también a su madre (y a las madres de esta), pero solo para alojarla: la madre se crea los días que toca a alguna de sus subtareas recursivas, cada una con su frecuencia, y sin las subtareas que no son recursivas.
- Sobre una tarea recursiva, el menú ofrece **Dejar de repetir**. En una madre, deja de repetir también sus subtareas; en una subtarea, su madre deja de repetirse si solo lo hacía para alojarla y ya no le quedan otras. Las tareas ya creadas se quedan como tareas normales.
- Cambiar el texto de una tarea recursiva cambia el de las próximas. Eliminarla la quita solo de ese día: no vuelve hasta la siguiente vez que toque.
- Si el día ya tiene una tarea con el mismo texto, se usa esa, donde esté, en vez de crear otra. Mover una tarea recursiva hace que las próximas salgan en el mismo sitio; si se deja en una madre que no se repite, salen en el primer nivel.

**Nota.** Hay una por día, en Markdown con vista en vivo: la sintaxis solo se ve en la línea del cursor. Se guarda sola medio segundo después de dejar de escribir, al cambiar de día, al ocultar la ventana y al salir. `Ctrl+clic` abre un enlace.

| Teclas | Dónde | Acción |
|---|---|---|
| Flechas | Calendario | Mover el foco por días y semanas |
| Inicio / Fin | Calendario | Primer / último día de la semana |
| RePág / AvPág | Calendario | Mes anterior / siguiente |
| Intro | Calendario | Seleccionar el día con el foco |
| Ctrl+S | Nota | Guardar ya |
| Ctrl+Z / Ctrl+Y | Nota | Deshacer / rehacer |
| Flechas, Inicio / Fin, Intro | Asa entre tareas y nota | Repartir el espacio, llevarlo a un extremo, mitad y mitad |
| Flechas | Asa de una tarea | Mover entre hermanas, meter en la anterior, sacar un nivel |

Si la ventana queda abierta de un día para otro y estabas en «hoy», al volver a ella pasa al día nuevo.

## Menú contextual

El clic derecho mantiene las opciones de WebView2 y añade las de la aplicación. Según dónde se pulse:

| Dónde | Opciones |
|---|---|
| Tarea (fuera de la casilla) | **Nueva subtarea**, **Repetir** o **Dejar de repetir** |
| Tarea prevista de un día futuro | **Dejar de repetir** |
| Casilla de una tarea | No abre menú: alterna «en curso» al momento |
| Día del calendario con tareas pendientes | **Importar tareas incompletas** |
| Cuadrícula del calendario | **Primer día de la semana** |
| Reloj | **Formato de hora** |
| Cualquier sitio | **Ir a la carpeta de configuración**, **Idioma**, **Tema** (sistema, claro u oscuro), **Estilo**, **Paleta**, **Orientación**, **Siempre en primer plano** y **Ocultar al compartir pantalla** |

Todo lo que se elige se recuerda entre sesiones.

## Bandeja del sistema

Cerrar la ventana (✕ o Alt+F4) la oculta en la bandeja, junto al reloj, y la aplicación sigue en marcha. Windows puede dejar el icono dentro de la flecha de iconos ocultos.

- **Clic izquierdo** en el icono, o volver a abrir la aplicación: muestra la ventana.
- **Clic derecho**: menú con **Abrir** y **Salir**. «Salir» es la forma de cerrarla de verdad y guarda antes lo pendiente.

Si la nota no se puede guardar al salir, la ventana vuelve a mostrarse con el aviso. Repetir «Salir» en menos de 30 segundos cierra descartando esos cambios.

## Dónde están los datos

| Dato | Ubicación por defecto | Ajuste en `config.ini` |
|---|---|---|
| Notas, `AAAA-MM-DD.md` (el nombre se cambia con `name`) | `Documentos\GerchisNotes` (o `Documentos\Notas diarias`, si ya existía y la nueva no) | `notes` |
| Tareas, `tareas.db` | `%APPDATA%\local.notasdiarias.app` | `data` |
| Preferencias de la ventana e idioma, `window.json` | `%APPDATA%\local.notasdiarias.app` | `data` |
| Idiomas y estilos (`lang`, `styles`) | `%APPDATA%\local.notasdiarias.app\config` | `config` |

Las carpetas se cambian en `config.ini`, dentro de la carpeta de configuración (clic derecho → **Ir a la carpeta de configuración**). Se crea la primera vez con todos los ajustes vacíos y comentados; un valor vacío usa la ubicación por defecto. Los cambios se aplican al volver a abrir la aplicación (bandeja → **Salir** y abrirla de nuevo).

```ini
[folders]
notes = D:\Obsidian\Vault\Daily
data =
config =

[notes]
name = YYYY/MM/YYYY-MM-DD

[shortcuts]
show_hide = Ctrl+Alt+H
quick_note = none
```

- Las rutas pueden ser absolutas, usar variables de Windows (`%USERPROFILE%\Notas`) o ser relativas a la carpeta de `config.ini`. Las comillas son opcionales.
- `config.ini` se queda siempre en la carpeta por defecto, aunque `config` lleve los idiomas y estilos a otra (por ejemplo, una compartida por varios equipos). En ese caso, **Ir a la carpeta de configuración** abre la nueva.
- Para recuperar el archivo original, bórralo y reinicia la aplicación.

**Nombre de las notas.** `name`, en `[notes]`, es el nombre de cada nota sin `.md`, con los mismos códigos de fecha que Obsidian. Vacío, `YYYY-MM-DD`.

| Código | Ejemplo | | Código | Ejemplo |
|---|---|---|---|---|
| `YYYY` | 2026 | | `YY` | 26 |
| `MM` | 03 | | `M` | 3 |
| `DD` | 04 | | `D` | 4 |

- `/` o `\` crean subcarpetas: `YYYY/MM/YYYY-MM-DD` guarda el 4 de marzo en `2026\03\2026-03-04.md`.
- El texto entre corchetes se deja tal cual: `[Diario] DD-MM-YYYY` da `Diario 04-03-2026.md`. El resto del texto también, pero conviene poner las palabras entre corchetes porque Obsidian lee algunas letras como códigos.
- Hacen falta año, mes y día, para que cada día tenga su archivo. Un formato que no se puede usar (sin día, con `:` o `?`, que sale de la carpeta…) se ignora y se usa el de por defecto.
- Las notas ya guardadas no se renombran: si cambias el formato, renómbralas tú o dejarán de aparecer.
- Los nombres de mes y día de la semana (`MMMM`, `dddd`) no están disponibles.

**Atajos de teclado.** Se cambian en `[shortcuts]`. Un valor vacío usa el de por defecto y `none` lo desactiva.

| Acción | Por defecto | Qué hace |
|---|---|---|
| `show_hide` | `Ctrl+Alt+N` | Global: muestra u oculta la ventana |
| `quick_task` | `Ctrl+Alt+T` | Global: abre hoy con el cursor en «Añadir tarea» |
| `quick_note` | `Ctrl+Alt+J` | Global: abre hoy con el cursor al final de la nota |
| `go_today` | `Alt+Home` | Va a hoy |
| `prev_day` / `next_day` | `Alt+Left` / `Alt+Right` | Día anterior o siguiente |
| `focus_tasks` | `Ctrl+1` | Cursor en «Añadir tarea» |
| `focus_note` | `Ctrl+2` | Cursor al final de la nota |

- Los globales funcionan aunque la ventana esté oculta o en segundo plano; el resto, con la ventana activa, y ganan a los atajos del editor de la nota.
- Se escriben como `Ctrl+Alt+N`: modificadores `Ctrl`, `Alt`, `Shift` y `Win`, y una tecla (`A`, `1`, `F1`…`F12`, `Left`, `Home`, `PageUp`, `Space`, `Delete`…). Las letras se refieren a la tecla, no al carácter: `Ñ` y los signos no están.
- Un atajo mal escrito, repetido o que ya usa otro programa se ignora.
- Ojo con `Ctrl+Alt`: en el teclado español equivale a `AltGr`, así que no conviene usarlo con teclas que escriben símbolos (`E`, `1`, `2`, `3`…).

Para usar la carpeta de notas diarias de un vault de Obsidian, pon su ruta en `notes` y en `name` el formato de fecha que tengas en Obsidian.

Se puede editar la misma nota desde Obsidian: los cambios se recogen al volver a la ventana. Si ambos la han modificado, la aplicación no sobrescribe nada y pregunta con qué versión quedarse.

Las tareas de la lista son independientes de las casillas `- [ ]` que se escriban dentro de la nota.

## Personalización

Clic derecho en la ventana → **Ir a la carpeta de configuración** abre la carpeta `config`. Cada tipo de configuración tiene su subcarpeta:

```text
config/
  config.ini
  lang/
    en.json
    es.json
  styles/
    style.css
```

### Idiomas

Clic derecho → **Idioma** muestra un idioma por cada archivo de `lang`, con su propio nombre. Lo elegido se aplica al momento (interfaz, menús y bandeja) y se recuerda en `window.json` (`"language": "es"`). Sin elección, se usa el idioma del sistema si hay archivo para él, y si no, el inglés.

Cada archivo es un JSON con un texto por clave, y su nombre es el código del idioma:

```json
{
  "language.name": "Español",
  "language.locale": "es-ES",
  "menu.theme": "Tema",
  "tasks.pending.one": "{count} pendiente",
  "tasks.pending.other": "{count} pendientes"
}
```

- `language.name` es el nombre en el menú y `language.locale`, el formato de fechas y horas ([etiqueta BCP 47](https://www.rfc-editor.org/info/bcp47)). Sin ellos se usa el código del archivo.
- `{count}`, `{text}`… se sustituyen por valores; deben quedarse tal cual en la traducción.
- Los textos con número tienen una clave por forma de plural (`.one`, `.other` y, si el idioma las usa, `.zero`, `.two`, `.few`, `.many`).
- **Idioma nuevo:** copia `en.json` con el código del idioma (`fr.json`, `pt-BR.json`) y traduce los textos. Aparece en el menú al guardarlo. Las claves que falten se muestran en inglés, y un archivo con errores no aparece en el menú.
- Editar el archivo del idioma actual se ve al guardar, sin reiniciar.

`en.json` y `es.json` se crean solo si no existe la carpeta `lang`: para recuperarlos, bórrala y reinicia la aplicación. Si se borran todos los idiomas, vuelve a aparecer `en.json` para usarlo de plantilla.

### Estilos

`style.css` se crea la primera vez y contiene, activas, todas las paletas y estilos que ofrece la aplicación: los menús «Paleta» y «Estilo» muestran los que hay en el archivo, en su orden. También explica las variables disponibles y trae una paleta de ejemplo comentada. Los cambios se ven al guardar, sin reiniciar. Para recuperar el archivo original, bórralo y reinicia la aplicación.

- **Cambiar una paleta o un estilo:** edita su bloque en el archivo.
- **Quitar uno del menú:** borra su bloque. Menta y Suave son la base de la aplicación y siguen disponibles aunque el archivo esté vacío.
- **Paleta nueva:** una regla `:root[data-palette="clave"]` con las variables de color. Aparece en el menú «Paleta» con el nombre de `--name`, o con la clave si no lo tiene. Las variables que no defina se toman de Menta.
- **Estilo nuevo:** igual, con `:root[data-style="clave"]` y las variables de forma y tipografía. Aparece en «Estilo», y lo que no defina se toma de Suave.

```css
:root[data-palette="coral"] {
  --name: "Coral";
  --accent: light-dark(oklch(0.58 0.15 30), oklch(0.8 0.11 30));
  /* … */
}
```

Si la paleta o el estilo elegidos desaparecen del archivo, se usa el de por defecto hasta que vuelvan. Una regla con errores se ignora y el resto se aplica. Las variables se mantienen entre versiones; las clases de los elementos pueden cambiar.

## Ventana

`src-tauri/tauri.conf.json` define el tamaño (380×780, mínimo 220×110, que es lo que ocupa todo plegado) y estas dos opciones, que ya existían en el proyecto:

- `alwaysOnTop`: siempre por encima de las demás ventanas.
- `contentProtected`: no aparece en capturas ni al compartir pantalla.

Las dos se cambian en caliente desde el clic derecho en la ventana, con **Siempre en primer plano** y **Ocultar al compartir pantalla**. Lo elegido se recuerda entre sesiones, en `window.json`; mientras no se cambie desde el menú, se usa lo que diga `tauri.conf.json`.

**Orientación.** Clic derecho → **Orientación** → **Vertical** u **Horizontal**. Al cambiarla, la ventana intercambia ancho y alto (380×780 pasa a 780×380) sin salirse de la pantalla. En horizontal hay tres columnas que empiezan arriba del todo: la fecha con el calendario debajo, las tareas y la nota; el ancho mínimo se triplica (660) para que quepan las tres columnas. Plegado, el calendario queda como una tarjeta estrecha arriba de su columna: el día y, justo debajo, «Hoy» y las flechas para cambiar de día en la misma línea. También se recuerda en `window.json` (`"orientation": "horizontal"`); sin preferencia, vertical.

## Más documentación

- [Arquitectura y decisiones](arquitectura.md)
- [Producto](../PRODUCT.md)
- [Diseño](../DESIGN.md)
