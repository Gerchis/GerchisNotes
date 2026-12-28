# Arquitectura

```mermaid
flowchart LR
  App --> Calendar & TaskList & NoteEditor
  Calendar & TaskList & NoteEditor -->|api.ts / invoke| Rust[Comandos en lib.rs]
  CLI[gnotes.exe] & Scripts[Scripts] -->|HTTP + token| API[api.rs: axum, opcional]
  Agent[Agente de IA] -->|MCP por stdio| MCP[gnotes mcp] -->|HTTP + mcp-token| API
  Rust & API --> Ops[ops.rs]
  Ops --> notes.rs --> MD[(AAAA-MM-DD.md, según config.ini)]
  Ops --> tasks.rs & recurrence.rs --> DB[(tareas.db)]
  Ops -.->|tasks-changed, note-changed| App
  Ops & Tray[tray.rs] & Day[day.rs] -->|eventos| Hooks[hooks.rs] -->|stdin / POST| Out[command / webhook]
  Hooks -->|SSE: GET /v1/events| API
  API -->|/window/*, /ui/open| Tray
  Tray -.->|open-day, window-hidden| App
  NoteEditor -->|note_template| Hooks
  Day -->|a medianoche| Ops
  Day -.->|today-changed| App
  Ops -->|tasks_written| Reminders[reminders.rs] -->|cuenta a cero, hora de una tarea| Ops
  Ops -->|etiquetas con !| Notices[notices.rs] -->|aviso de Windows| Tray
```

La interfaz nunca accede al disco directamente: todo pasa por los comandos de Rust, y los comandos, igual que la API local, por la capa común (`ops.rs`), que emite también los eventos de los hooks. La API, la CLI, los hooks y sus decisiones están en [`api.md`](api.md).

## Código

| Archivo | Responsabilidad |
|---|---|
| `src/main.tsx` | Arranque: tema, apariencia, orientación y textos antes del primer render; polyfill de `Temporal` |
| `src/App.tsx` | Día seleccionado, mes visible, reparto tareas/nota, cambio de día y cierre |
| `src/components/Calendar.tsx` | Cuadrícula del mes y navegación con teclado |
| `src/components/Clock.tsx` | Reloj de la cabecera del calendario |
| `src/lib/clock.ts` | Hora al minuto (`useMinute`, un solo temporizador para el reloj y la lista) y formato de 12 o 24 horas (con tests) |
| `src/lib/weekStart.ts` | Primer día de la semana elegido (según el idioma, lunes o domingo) |
| `src/components/Splitter.tsx` | Asa que reparte el espacio entre tareas y nota |
| `src/components/icons.tsx` | Iconos SVG |
| `src/components/TaskList.tsx` | Tareas del día y arrastre |
| `src/components/TaskRow.tsx` | Fila de una tarea: edición del texto y, si tiene etiquetas, sus dos vistas |
| `src/components/TaskView.tsx` | Título con enlaces cortos y etiquetas, también en las previstas |
| `src/components/TimerTag.tsx` | Etiqueta de un temporizador: iniciar, pausar y reiniciar |
| `src/lib/taskTimer.ts` | Tiempo y textos de los temporizadores, total del día y llegada a cero (con tests) |
| `src/lib/useElapsed.ts` | Cuenta de cada segundo; repinta solo la etiqueta, y nada con la ventana oculta |
| `src/lib/taskTags.ts` | Tipos de las etiquetas, título partido en texto, enlaces, categorías y personas, y tono de cada categoría (con tests) |
| `src/lib/taskFilter.ts` | Filtro por categoría o persona: filas que se ven y etiqueta que se añade a una tarea nueva (con tests) |
| `src/lib/taskTime.ts` | Estado de la hora de una tarea y sus textos (con tests) |
| `src/lib/press.ts` | Deja un cambio de tamaño para después del clic en curso |
| `src/lib/taskTree.ts` | Jerarquía y cálculo de movimientos (con tests) |
| `src/components/NoteEditor.tsx` | Editor, autoguardado y conflictos (`NoteSession`) |
| `src/lib/livePreview.ts` | Vista en vivo sobre CodeMirror |
| `src/lib/dates.ts` | Operaciones y formato de fechas; primer día de la semana del idioma (con tests) |
| `src/components/PanelToggle.tsx` | Botón de desplegar y ocultar |
| `src/lib/panels.ts` | Qué secciones están desplegadas |
| `src/lib/api.ts` | Llamadas tipadas a Rust |
| `src/lib/appearance.ts` | Estilo y paleta: los de la aplicación y los del usuario |
| `src/lib/theme.ts` | Tema (sistema, claro u oscuro) de la página y de la ventana |
| `src/lib/contextMenu.ts` | Lado de la interfaz del menú contextual: qué hay bajo el puntero (`window.__context*`), opciones de apariencia y lo que se elige |
| `src-tauri/src/context_menu.rs` | Menú contextual nativo de WebView2: añade las opciones de la aplicación y emite lo elegido |
| `src/lib/userCss.ts` | Carga y recarga de `style.css`; descubre sus paletas y estilos (con tests) |
| `src-tauri/src/main.rs` | Punto de entrada; llama a `lib.rs` |
| `src-tauri/src/lib.rs` | Arranque, rutas y comandos (envoltorios de `ops.rs` con `Source::Ui`) |
| `src-tauri/src/ops.rs` | Capa común de la interfaz y la API: fechas, validación, errores, transacciones, avisos `tasks-changed` y `note-changed`, y eventos de los hooks (con tests) |
| `src-tauri/src/hooks.rs` | Hooks: lectura de `hooks.json` y plantilla, filtros, `note.saved` agrupado, hilo de reparto, una cola por hook, ejecución de `command` y `webhook`, `note.template`, el canal de SSE y `hooks.log` (con tests) |
| `src-tauri/src/day.rs` | Cambio de día: al arrancar y a medianoche, copias recursivas, `day.started` y `today-changed` (con tests) |
| `src-tauri/src/reminders.rs` | Planificador: un hilo que duerme hasta el cero de la cuenta atrás en marcha o la próxima hora de una tarea de hoy (con tests; qué hace en cada caso está en `ops.rs`) |
| `src-tauri/src/notices.rs` | Avisos de Windows (`tauri-plugin-notification`): su texto, sin el de la tarea si la ventana está protegida, y el clic (con tests) |
| `src-tauri/src/api.rs` | API HTTP local (axum): tokens, comprobaciones de seguridad, rutas (también la ventana y SSE) y especificación OpenAPI; solo arranca si se activa (con tests) |
| `src-tauri/assets/scalar/` | Scalar, la página de `/docs`, comprimido con gzip |
| `src-tauri/src/cli.rs` | Lo que la CLI toma de la aplicación sin arrancar Tauri: carpetas, puerto, tokens, textos y la regla de `[mcp] access` |
| `src-tauri/src/bin/gnotes/main.rs` | CLI `gnotes`, cliente de la API |
| `src-tauri/src/bin/gnotes/mcp.rs` | `gnotes mcp`: servidor MCP por stdio (`rmcp`), cada herramienta una llamada a la API con `mcp-token` (con tests) |
| `src-tauri/windows/hooks.nsh`, `gnotes-path.ps1` | Hooks del instalador NSIS: añaden la carpeta de la aplicación (con `gnotes.exe`) al `PATH` del usuario y la quitan al desinstalar |
| `src-tauri/build.rs` | tauri-build y el manifiesto de Windows (`windows-app-manifest.xml`) en todos los ejecutables, tests incluidos |
| `docs/openapi.json` | Copia de la especificación de la API; un test comprueba que coincide con el código |
| `src-tauri/src/tray.rs` | Bandeja, mostrar, ocultar y alternar la ventana (`window.shown` y `window.hidden`, con el origen de quien lo pide), abrir un día (`open-day`) y salir (tras `app.quitting`, esperando a los hooks como mucho 5 s) |
| `src-tauri/src/shortcuts.rs` | Atajos de teclado: acciones y combinaciones por defecto, registro de los globales y comando `get_shortcuts` (con tests) |
| `src/lib/shortcuts.ts` | Atajos dentro de la ventana: lectura de las combinaciones y escucha del teclado (con tests) |
| `src-tauri/src/window_prefs.rs` | Preferencias de la ventana que se recuerdan (`window.json`; con tests) |
| `src-tauri/src/orientation.rs` | Orientación: forma y tamaño mínimo de la ventana, y aviso a la interfaz |
| `src/lib/orientation.ts` | Refleja la orientación en `data-orientation` de `<html>` |
| `src-tauri/src/config.rs` | Carpeta de configuración: protocolo `config`, plantilla y vigilancia |
| `src-tauri/src/i18n.rs` | Idiomas: carga de `config/lang`, idioma elegido, textos de Rust y comando `get_translations` (con tests) |
| `src-tauri/templates/lang/*.json` | Plantillas de idioma (inglés y español); la inglesa es también la reserva de las claves que falten |
| `src/lib/i18n.ts` | Textos en la interfaz: `t`, `tn` (plurales) y `useLanguage`; configuración regional de fechas y horas (con tests) |
| `src-tauri/templates/style.css` | Plantilla (en inglés) que se crea si el usuario no tiene `style.css`; define las paletas y estilos salvo la base |
| `src-tauri/src/notes.rs` | Lectura y escritura de notas (con tests) |
| `src-tauri/src/tasks.rs` | Esquema y consultas de SQLite, y estado de los temporizadores (con tests) |
| `src-tauri/src/tags.rs` | Etiquetas del texto de una tarea: el único analizador; escribe el tiempo transcurrido y da el texto de comparación (con tests) |
| `src-tauri/src/recurrence.rs` | Tareas recursivas: reglas, cancelación y copias del día (con tests) |
| `tests/*.test.ts` | Tests de la interfaz con `node --test` (`pnpm test`) |

## Comandos

| Comando | Parámetros | Devuelve |
|---|---|---|
| `read_note` | `date` | texto, o `null` si no hay archivo |
| `write_note` | `date`, `content`, `base` | `false` si hay conflicto (no escribe) |
| `note_template` | `date` | texto inicial de un día sin nota, del hook `note.template`; `null` sin hook, si falla o si la nota ya existe. No escribe |
| `list_tasks` | `date` | tareas del día, de todos los niveles, por `position`; `recurrence` es la frecuencia si es recursiva; `title` y `tags` salen del texto y `timer` es cómo va su temporizador, o `null` (ver [`etiquetas.md`](etiquetas.md)) |
| `add_task` | `date`, `text`, `parentId` (opcional) | tarea creada, al final del primer nivel o de las hijas de `parentId` (del mismo día); rechaza un texto que ya tenga otra tarea del día, a cualquier nivel y sin distinguir mayúsculas |
| `update_task` | `id`, `text`, `done`, `inProgress`, `baseText` (opcional) | la tarea guardada, con el `title` y las `tags` de su texto, que puede no ser el enviado: al dejar de estar en curso se escribe el tiempo del temporizador. Si cambia el texto, rechaza uno que ya tenga otra tarea del día. Con `baseText`, el texto al empezar a editar, se conserva el tiempo escrito mientras tanto; la interfaz lo envía siempre |
| `set_timer` | `id`, `action` (`start`, `pause`, `reset`) | la tarea; `start` la pone en curso y pausa el temporizador que hubiera en marcha. `noTimer` si el texto no tiene temporizador |
| `move_task` | `id`, `parentId`, `index` | nada; rechaza meter una tarea en sí misma, en una descendiente o en otro día |
| `delete_task` | `id` | nada; borra también sus subtareas; `taskMissing` si no existe |
| `import_pending_tasks` | `from`, `to` | cuántas tareas pendientes llevó de `from` a `to`. Las completadas se quedan siempre en `from`, y sus madres también, como contexto. Un árbol sin ninguna completada se mueve entero; una madre con completadas y pendientes debajo se duplica en `to` (con su estado), la original se marca como completada y solo se llevan las pendientes. En `to` no se repite una tarea con el mismo texto (a cualquier nivel, sin distinguir mayúsculas): se reutiliza donde está y se queda con el estado menos avanzado (pendiente > en curso > completada). Un temporizador en marcha sigue si la tarea se mueve entera; si se duplica o se fusiona, se pausa, y la de destino se queda con el mayor tiempo |
| `settle_note_events` | — | nada; tras guardar al dejar el día o al ocultarse, los hooks reciben ya el `note.saved` que esperaba |
| `set_recurrence` | `id`, `frequency` (`daily`, `weekly`, `monthly`), `today` | nada; la hace recursiva con sus descendientes y sus antecesoras, y crea las copias de `today` que tocan. Si ya lo era, no hace nada |
| `cancel_recurrence` | `id` | nada; cancela su regla y las de sus descendientes, y las de las antecesoras que solo la alojaban y se quedan sin hijas |
| `quit` | — | termina la aplicación, después de dar a los hooks su `app.quitting` |
| `cancel_quit` | — | anula la salida y muestra la ventana |
| `cancel_planned_recurrence` | `rule` | nada; como `cancel_recurrence`, desde una tarea prevista, que solo tiene el id de su regla |
| `day_marks` | `from`, `to`, `today` | por fecha: `pending`, `done`, `note` y `planned` (tareas recursivas previstas, solo después de `today`) |
| `preview_recurring_tasks` | `date`, `today` | tareas recursivas que se crearían en `date` si es posterior a `today`, sin escribir nada: `{ id, parentId, text, title, tags, frequency, position }`, con ids de regla |
| `get_orientation` | — | `"vertical"` u `"horizontal"`; los cambios llegan con el evento `orientation-changed` |
| `get_translations` | — | `{ lang, locale, texts }` del idioma actual; los cambios llegan con el evento `language-changed` |
| `set_appearance_menu` | `choices`: `themes`, `styles`, `palettes` (pares clave–nombre) y la elección actual de cada uno | nada; guarda las opciones de los submenús «Tema», «Estilo» y «Paleta». Lo que se elija llega con el evento `appearance-selected` |

Las tareas y las previstas van en camelCase (`inProgress`, `parentId`), igual que en la API.

Los cambios que no vienen de la interfaz (la API y las copias recursivas que crea Rust) se le avisan con `tasks-changed { date }` (`date: null`, puede haber cambiado cualquier día) y `note-changed { date }`: `TaskList` y `NoteEditor` recargan si es su día, y `App`, las marcas del calendario. El cambio de día llega con `today-changed { date }`. `POST /v1/ui/open` llega con `open-day { date, focus }`: `App` va al día y pone el cursor como los atajos (`pendingFocus`).

Los errores llegan a la interfaz como `{ code, message }`: `message` en el idioma elegido (clave `error.<code>`) y `code` para reconocerlos sin depender del texto (por ejemplo, `duplicateTask`, el aviso que se va solo).

## Base de datos

```sql
CREATE TABLE tasks (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  date       TEXT    NOT NULL,           -- AAAA-MM-DD
  text       TEXT    NOT NULL CHECK (length(text) > 0),
  done       INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
  created_at TEXT    NOT NULL DEFAULT (datetime('now')),  -- UTC
  in_progress INTEGER NOT NULL DEFAULT 0 CHECK (in_progress IN (0, 1)),  -- v2; nunca a la vez que done
  parent_id  INTEGER,                    -- v3; tarea madre del mismo día, NULL en el primer nivel
  position   INTEGER NOT NULL DEFAULT 0, -- v3; orden entre hermanas
  recurrence_id INTEGER,                 -- v4; regla de la que es copia, si es recursiva
  timer_started_at INTEGER               -- v6; ms desde epoch (UTC) desde los que corre su temporizador, NULL si no corre
);
CREATE INDEX tasks_timer ON tasks (timer_started_at) WHERE timer_started_at IS NOT NULL;  -- v6

-- v4: una regla por tarea recursiva, en árbol como las tareas.
CREATE TABLE recurrences (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  parent_id INTEGER,                     -- regla de la madre
  text      TEXT    NOT NULL,            -- el de la última edición; las copias nuevas salen con él
  frequency TEXT    NOT NULL,            -- daily, weekly, monthly
  explicit  INTEGER NOT NULL,            -- 0: madre que solo aloja a hijas recursivas
  anchor    TEXT    NOT NULL,            -- fecha de la tarea al activarla: día de la semana o del mes
  position  INTEGER NOT NULL DEFAULT 0,  -- orden entre hermanas al crear las copias
  last_date TEXT    NOT NULL             -- último día con copia: una copia eliminada no vuelve ese día
);

-- v5: estado de la aplicación que no es de ninguna tarea.
CREATE TABLE app_state (
  key   TEXT PRIMARY KEY,                -- lastDay: último día visto, para day.started; remindedUntil: hasta cuándo se han mirado las horas de las tareas (ms desde epoch)
  value TEXT NOT NULL
);
```

La migración a v3 copia `id` en `position` para conservar el orden que había.

La versión del esquema está en `PRAGMA user_version`; los cambios futuros se añaden en `migrate()`.

## Decisiones

**Arrastre con eventos de puntero.** El arrastre HTML5 nativo choca en Windows con la gestión de archivos soltados de Tauri (`dragDropEnabled`), así que se usa `pointerdown`/`pointermove` sobre el asa. La franja central de una tarea (40 %) la convierte en subtarea; las de arriba y abajo, y los huecos, reordenan. La interfaz mueve al momento y luego llama a `move_task`; los movimientos se envían en serie y, si uno falla, se recarga la lista.

**Tareas recursivas como reglas.** Hacer recursiva una tarea crea una regla en `recurrences` y la enlaza (`recurrence_id`); las copias de cada día se crean a partir de la regla, no copiando la tarea de un día anterior, para que no dependan de que ese día exista ni de su estado. Las reglas forman un árbol paralelo al de las tareas: cada una tiene su frecuencia, y una madre `explicit = 0` (recursiva solo por una hija) no toca por sí misma, solo cuando toca a alguna descendiente. Solo se generan para hoy, y lo hace Rust (`day.rs`) al arrancar y a medianoche local, aunque la ventana esté oculta: las copias llegan a la interfaz con `tasks-changed` y el día nuevo, con `today-changed`. `last_date` evita recrear una copia eliminada ese mismo día y, como empieza en la fecha de la tarea, que el día de la original se duplique. La unicidad de texto por día se respeta enlazando la tarea que ya tenga ese texto. Los días futuros muestran una vista previa calculada con las mismas reglas (`preview`), sin escribir en la base de datos, al principio de la misma lista que las tareas (comparten el desplazamiento) y sin `data-id`, para que ni el menú contextual, ni el arrastre, ni las madres fijadas las traten como tareas; las previstas cuyo texto ya tiene el día se omiten y sus hijas previstas suben al primer nivel. Mover una tarea recursiva cambia la madre y la posición de su regla; dejarla dentro de una madre no recursiva la convierte en regla de primer nivel en vez de volver recursiva a esa madre.

**Capa común de operaciones.** `ops.rs` tiene la lógica que antes estaba en los comandos, y la usan igual la interfaz y la API, con el origen del cambio (`Source`: `ui`, `api`, `mcp`, `hook`, y `system` para lo que hace la aplicación sola). Así una tarea completada desde la API hace lo mismo que desde la interfaz, produce los mismos eventos para los hooks, y lo que no viene de la interfaz se le avisa. Los eventos de tareas salen de comparar las tareas del día antes y después, dentro de la misma transacción, y solo si hay algún hook. Las operaciones compuestas (crear la madre por su texto, cambiar el texto y mover, crear y hacer recursiva) van en una sola transacción: `tasks.rs` y `recurrence.rs` tienen variantes `_in` que trabajan dentro de una ya abierta.

**API local opcional.** `api.rs` solo arranca si `[api]` o `[mcp]` están activados en `config.ini`; si no, no se abre ningún puerto. Escucha en `127.0.0.1`, comprueba `Host`, exige token (`config/api/token` o `config/api/mcp-token`) y `Content-Type: application/json` al escribir. Las rutas se registran con `utoipa-axum`, así que la especificación (`/v1/openapi.json`, con Scalar en `/docs`) sale de las mismas llamadas que el router. Las operaciones, que bloquean (SQLite y disco), se ejecutan con `spawn_blocking` en el runtime de Tauri. Detalles en [`api.md`](api.md).

**Eventos por SSE y ventana desde la API.** `GET /v1/events` no tiene un sistema propio: el hilo que reparte los eventos a los hooks (`hooks.rs`) los publica también en un canal `broadcast` de tokio, y cada cliente de SSE es un receptor. Mientras haya alguno, `ops.rs` prepara los eventos aunque no haya hooks; sin ninguno, no cuesta nada. Las rutas de la ventana llaman a `tray.rs` (las mismas funciones que la bandeja y los atajos) en un hilo de `spawn_blocking`, porque Tauri pasa cada llamada a la ventana a su hilo y espera.

**CLI como cliente de la API.** `gnotes.exe` es un segundo binario del crate (`default-run` sigue siendo la aplicación). No abre la base de datos ni las notas: habla con la aplicación por HTTP (`ureq`, sin TLS), con el puerto y el token que lee de `config.ini` y de la carpeta de configuración (`cli.rs`, sin arrancar Tauri). Sus textos están en `lang` (`cli.*`).

**Servidor MCP en la CLI.** `gnotes mcp` es un subcomando de `gnotes.exe` que el agente lanza como proceso hijo y que habla MCP por stdin y stdout (`rmcp`, con un runtime de tokio de un hilo). Cada herramienta es una llamada a la API con su propio token (`config/api/mcp-token`), así que la aplicación no cambia: impone `[mcp] access`, marca los cambios con `source: mcp` y avisa a la interfaz. Solo ofrece las herramientas que permite `access`, con la misma regla que la API (`api::allowed`, a través de `cli::access_allows`). Con la aplicación cerrada o el MCP desactivado, el servidor arranca igual y cada herramienta responde un error que lo explica. Las descripciones de las herramientas van en inglés y no se traducen; los errores sí. Detalles en [`api.md`](api.md).

**Notas en archivos y tareas en SQLite.** Las notas se pueden abrir con Obsidian y las tareas quedan en un formato consultable. A cambio, una copia de seguridad tiene que incluir los dos sitios.

**Guardado con `base`.** Cada escritura envía el último contenido leído. Si el archivo ya no coincide, no se escribe y la interfaz pregunta. No se sale del día mientras la nota no se haya podido guardar.

**Plantilla de las notas nuevas.** Al abrir un día sin nota, `NoteSession` pide `note_template`, que ejecuta el hook `note.template` si lo hay (2 s por defecto, 5 s como mucho). Su salida se muestra como texto inicial (`initial`) y no cuenta como cambio: el archivo se crea con el primer guardado tras cambiar algo, así que recorrer el calendario no crea notas. Si falla, la nota empieza vacía y el fallo va a `hooks.log`. Detalles en [`api.md`](api.md).

**Bandeja y salida.** `CloseRequested` se anula y la ventana se oculta; el evento `window-hidden` hace que la interfaz guarde. Ocultarla desde la API (`/v1/window/hide` o `toggle`) pasa por el mismo `window-hidden`. «Salir» emite `quit-requested`: la interfaz guarda y responde con `quit`, o con `cancel_quit` si no pudo. Si no llega a responder porque está bloqueada, repetir «Salir» termina el proceso.

**Instancia única.** `tauri-plugin-single-instance` evita una segunda copia cuando la ventana está oculta: abrir la aplicación muestra la existente. También afecta a desarrollo: `pnpm tauri dev` no abre otra ventana si la aplicación instalada está en marcha.

**Escritura atómica.** Se escribe un temporal y se renombra, para no dejar notas truncadas.

**Finales de línea.** CodeMirror trabaja con `\n`; si el archivo usa `\r\n`, se conserva al guardar.

**Menú contextual nativo ampliado.** Las opciones de la aplicación se añaden al menú de WebView2 (`context_menu.rs`) en vez de dibujar uno propio, para conservar las del sistema (copiar, pegar, corrector…). El menú no sabe qué hay bajo el puntero: el evento `contextmenu` llega antes a la página, que deja en `window.__context*` la tarea, el día, el reloj o la cuadrícula (`contextMenu.ts`), y Rust lo lee al construirlo. Lo elegido vuelve a la interfaz como evento (`subtask-requested`, `import-requested`, `clock-format-selected`, `week-start-selected`, `appearance-selected`…). Las preferencias que solo usa la interfaz (secciones, tema, estilo y paleta, formato de hora y primer día de la semana) se guardan en `localStorage` (claves `panels`, `theme`, `appearance`, `clockFormat` y `weekStart`); las que necesita Rust al arrancar, en `window.json`.

**Primer día de la semana.** Por defecto, el del idioma (`Intl.Locale` y su `weekInfo`, a partir de `language.locale`), así que cambia al cambiar de idioma; se puede fijar en lunes o domingo. Solo hay esos dos: un idioma que empiece en sábado se queda con el lunes. El calendario, las teclas Inicio y Fin y el rango de `day_marks` usan el mismo valor.

**Reparto entre tareas y nota.** El asa (`Splitter.tsx`) guarda una proporción de 0 a 1 que el CSS aplica con `--split` (vertical, `flex-grow`) o `--tasks-fr` y `--note-fr` (horizontal, columnas de la rejilla). Al arrastrar mide los mínimos de cada sección (en vertical, cabecera, avisos, campo de añadir y unas dos tareas, o el alto mínimo del editor; en horizontal, 180 px) para que ninguna desborde. No se guarda: es un ajuste del momento, y una proporción guardada podría no caber en otro tamaño de ventana.

**Madres fijadas.** Al desplazar la lista de tareas, las madres de la primera visible se quedan arriba con `position: sticky` y un `top` calculado para cada una (`TaskList.tsx`), con fondo opaco. Durante el arrastre no se fijan, para que cada fila esté en su sitio.

**Etiquetas en el texto.** La hora, la prioridad, los enlaces, las categorías y las personas de una tarea se escriben en su texto y se deducen al leerlo (`tags.rs`), así que no hay columnas para ellos y funcionan igual desde la CLI, la API y el MCP. Solo analiza Rust: la interfaz pinta un texto recién editado tal cual hasta que `update_task` devuelve la tarea. Una fila con etiquetas tiene dos vistas: sin foco, el título y las etiquetas, con el `<textarea>` encima y transparente; al editar, solo el `<textarea>`. No se desmonta, porque de él dependen el tabulador y el guardado al salir. El estado de la hora (faltan 15 minutos, dentro del tramo, pasada) lo calcula la interfaz cada minuto. El diseño y las decisiones están en [`etiquetas.md`](etiquetas.md).

**Filtro por categoría o persona.** Vive solo en `TaskList`, así que se va al cambiar de día. Las filas se calculan sobre la lista entera y se filtran después (`taskFilter.ts`): por eso una madre sabe que tiene subtareas aunque estén ocultas. Mientras hay filtro no se mueven tareas, porque las posiciones saldrían de una lista parcial.

**Temporizadores.** Lo transcurrido hasta el último evento está en el texto (`[30m>12m3s]`), y la base de datos solo guarda desde cuándo corre (`timer_started_at`). Así cuenta tiempo real aunque la aplicación esté cerrada, y no se escribe nada cada segundo. Como el texto cambia solo, todo lo que compara textos (duplicados, `parentText`, importación, recurrencia, previstas) usa `tags::identity`, el texto sin lo transcurrido, y las reglas recursivas guardan ese, para que cada copia empiece de cero. Un temporizador en marcha implica una tarea en curso, y solo hay uno a la vez. La llegada a cero la decide Rust (`reminders.rs`), porque WebView2 ralentiza una ventana oculta: un hilo duerme hasta el próximo cero, 60 s como mucho para notar una suspensión, y sin límite si no hay ninguna cuenta en marcha. Lo despierta `Notify::tasks_written`, tras cualquier cambio de tareas. La interfaz solo pinta: calcula desde `runningSince` en un componente propio (`TimerTag.tsx`), para no repintar la lista cada segundo. Mientras se edita una tarea, la fila guarda su propio borrador y no mira el texto que llega, así que una cuenta a cero o una pausa desde la CLI no lo cambian bajo el cursor; al guardar envía `baseText`, y Rust junta lo escrito con el tiempo.

**Avisos de Windows.** Solo los da una etiqueta con `!`, y los decide el mismo planificador que la llegada a cero. `Ops::due_tasks` mira las horas de las tareas de hoy que han llegado desde `remindedUntil`, emite `task.due` y pide el aviso, que muestra `notices.rs` con `tauri-plugin-notification`. Lo que hace que no se repitan ni salgan tarde está en [`etiquetas.md`](etiquetas.md), «Decisiones de la fase 3». El título de la tarea solo sale en el aviso si «Ocultar al compartir pantalla» está desactivado, y eso se decide en una sola función (`message`), en el momento de avisar.

**Secciones plegables.** El estado se guarda en `localStorage` (clave `panels`). Plegar solo oculta: el editor sigue montado y guardando. Los avisos de error y conflicto quedan fuera de la parte plegable para que siempre se vean.

**Fechas sin zona horaria.** Se usa `Temporal.PlainDate`, que no desplaza el día. Si el WebView2 es anterior a la versión 144 se carga `temporal-polyfill`.

**Vista en vivo propia.** CodeMirror no la incluye. Cubre títulos, énfasis, tachado, código, citas, listas, casillas, separadores y enlaces. Se muestran como texto, sin formato especial: tablas, imágenes, `[[wikilinks]]`, etiquetas y frontmatter.

**Nombre oficial: Gerchis' Notes (2026-12-22).** Sustituye al provisional «Notas diarias». Se escribe de dos formas:
- **Gerchis' Notes**, con el apóstrofo recto, en los textos: título de la ventana (`tauri.conf.json`), `<title>` de `index.html`, la bandeja, el título de la API (`api.rs`, `docs/openapi.json`), las cabeceras de las plantillas `config.ini` y `style.css`, y la documentación. En el código, `PRODUCT_NAME` (`lib.rs`).
- **GerchisNotes**, en CamelCase, en carpetas y archivos: la carpeta de notas por defecto (`PRODUCT_FOLDER`) y `productName`, del que salen la carpeta de instalación, el nombre del instalador y el acceso directo del menú Inicio. Se escribe mejor en una consola, sin comillas ni apóstrofos. Además, el instalador NSIS de Tauri no se genera con un apóstrofo en `productName`: su plantilla mete el nombre en una llamada COM ya entre comillas simples (`IsShortcutTarget`) y el apóstrofo parte los argumentos. El MSI sí se genera. El apóstrofo tipográfico (’) funciona, pero se descartó porque no se teclea.

Como `productName` también da la descripción del ejecutable, el menú Inicio, «Aplicaciones instaladas» y el Administrador de tareas muestran «GerchisNotes». El nombre no se traduce, como cualquier nombre propio. La abreviatura es `gnotes`, que ya usaban la CLI, el MCP, `GNOTES_*` y `X-GNotes-*`, así que esos contratos no cambian.

Lo interno se queda como estaba, porque cambiarlo rompería instalaciones y datos sin que el usuario gane nada que vea:
- El identificador `local.notasdiarias.app` (ver el punto siguiente).
- El nombre del crate (`notas-diarias`) y el de `package.json`.
- `tareas.db` y las variables `NOTAS_*` de los tests.

**Ejecutable: `GerchisNotes.exe` (0.5.0, 2026-12-23).** Hasta la 0.4.0 se llamaba como el crate, `notas-diarias.exe`, y era lo único con el nombre antiguo que veía quien abría la carpeta de instalación. Lo da `mainBinaryName` en `tauri.conf.json`, sin renombrar el crate: la build de release y el instalador usan `GerchisNotes.exe`, y `cargo` sigue generando `notas-diarias.exe` cuando se compila sin la CLI de Tauri. `gnotes.exe` no cambia. Al instalar la 0.5.0 encima de la 0.4.0, el instalador rehace el acceso directo del menú Inicio, pero un acceso directo fijado a mano en la barra de tareas o el escritorio sigue apuntando a `notas-diarias.exe` y hay que volver a fijarlo; el `notas-diarias.exe` antiguo puede quedarse en la carpeta de instalación y se puede borrar.

Consecuencias:
- **Carpeta de notas por defecto.** Pasa a ser `Documentos\GerchisNotes`. Si no existe y sí existe `Documentos\Notas diarias`, se sigue usando la antigua (`default_notes_dir`, en la aplicación y en la CLI), para que quien no eligió carpeta en `config.ini` no pierda sus notas. No se mueve nada.
- **Instalador.** NSIS y MSI usan `productName` para la carpeta de instalación (`%LOCALAPPDATA%\GerchisNotes`), la entrada de «Aplicaciones instaladas» y el acceso directo. El instalador nuevo no ve el antiguo como la misma aplicación: hay que desinstalar «Notas diarias» antes, o quedarían las dos y dos carpetas con `gnotes.exe` en el `PATH`. Desinstalar no borra notas, tareas ni configuración.
- **Archivos del usuario ya creados.** `config.ini` y `style.css` se copian de la plantilla solo si no existen, así que los que ya tiene el usuario conservan la cabecera con el nombre antiguo. Es solo un comentario.

**Identificador `local.notasdiarias.app`.** Determina la carpeta de las tareas y de la configuración: si se cambia, la aplicación dejará de encontrar `tareas.db`, `window.json`, `config.ini`, los tokens y los hooks hasta moverlos. Por eso no sigue al nombre oficial; cambiarlo exigiría migrar la carpeta al arrancar.

**Preferencias de la ventana en Rust.** «Siempre en primer plano» y «Ocultar al compartir pantalla» se cambian desde el menú contextual nativo y se guardan en `window.json`, en la carpeta de datos, no en `localStorage`: así `setup` lo aplica antes de que cargue la página. Lo que falta en el archivo toma el valor de `tauri.conf.json`, y un archivo que no se puede leer se ignora. La orientación sigue el mismo camino: `setup` da forma a la ventana y la interfaz la pide antes del primer render, así que no parpadea; la disposición la decide el CSS según `data-orientation`.

**Nombres en inglés en lo que toca el usuario.** La aplicación se orienta a un alcance internacional: la carpeta de configuración y sus archivos (`config`, `styles`, `style.css`, `lang`), las variables que define el usuario (`--name`), las claves de los idiomas y la plantilla están en inglés. La interfaz se traduce con los archivos de `lang` (ver «Idiomas en archivos JSON»).

**Carpeta de configuración.** Es `config`, dentro de `app_config_dir()` (en Windows, `%APPDATA%\local.notasdiarias.app\config`; se cambia con `config` en `config.ini`), con una subcarpeta por tipo de archivo, y se abre desde el menú contextual. Los estilos están en `styles/style.css` y no pasan por un comando: el protocolo `config` los sirve (`http://config.localhost/styles/style.css`; solo los archivos de `SERVED` en `config.rs`) y `index.html` lo enlaza al final del `<body>`, detrás de los estilos de la aplicación para ganarles con la misma especificidad, y antes del script, que espera a que cargue; así el primer pintado ya lo incluye y `main.tsx` puede aplicar una paleta del usuario. No se usa `@layer` para la aplicación porque los estilos de CodeMirror, sin capa, le ganarían. Las paletas y estilos se descubren en las reglas (`[data-palette="…"]`, con `--name` para el menú); para leerlas el enlace lleva `crossorigin` y la respuesta, `Access-Control-Allow-Origin`. Se recarga al cambiar el archivo (`notify`, que vigila `config` con sus subcarpetas, porque los editores guardan renombrando, y emite `config-file-changed` con la ruta relativa) y, como respaldo, al volver a la ventana; solo si el texto cambió. Una elección que desaparece del CSS aplica la de por defecto pero se recuerda. Si el archivo no existe, el protocolo sirve la plantilla, porque la página puede pedirlo antes de que `setup` lo cree. Añadir otro tipo de configuración: su subcarpeta, la plantilla en `src-tauri/templates/` y su entrada en `SERVED`. La API y los hooks usan dos subcarpetas que no se sirven: `api` (los tokens) y `hooks` (`hooks.json`, que se crea con una plantilla y se recarga en caliente con el mismo vigilante, y `hooks.log`, donde se apuntan los hooks ignorados, los fallidos y lentos, y avisos como el del puerto ocupado).

**Carpetas en `config.ini`, no en variables de entorno.** Las carpetas de notas, datos y configuración se eligen en `config/config.ini` (`settings.rs`), que sustituye a `NOTAS_DIR`, `NOTAS_DATA_DIR` y `NOTAS_CONFIG_DIR`: un archivo con comentarios, que se abre desde el menú, es más fácil para el cliente que definir variables de Windows. INI y no JSON porque admite comentarios y las barras invertidas de las rutas no se escapan; el lector es propio (secciones, `clave = valor`, `;` y `#` como comentarios, comillas opcionales, `%VARIABLE%` y rutas relativas al archivo) para no añadir dependencias. Vive siempre en la carpeta por defecto, porque decide dónde está la de configuración; `setup` lo lee antes que nada y guarda la carpeta resuelta en el estado (`ConfigDir`), que es la que usan el protocolo, el vigilante y el menú. Solo se lee al arrancar: cambiar carpetas en caliente obligaría a reabrir la base de datos y mover el vigilante. Una línea que no se entiende o una clave desconocida se ignoran con un aviso en la consola; si no existe, se crea con la plantilla (`templates/config.ini`), con todos los valores vacíos.

**Atajos de teclado.** Las acciones y sus combinaciones por defecto están en `ACTIONS` (`shortcuts.rs`); `[shortcuts]` de `config.ini` cambia las que quiera el usuario (vacío, la de por defecto; `none`, desactivada). Los globales (`show_hide`, `quick_task`, `quick_note`) los registra `tauri-plugin-global-shortcut` en Windows; `show_hide` oculta la ventana si está activa (como cerrarla, con `window-hidden` para que se guarde) y si no la muestra, y los otros dos la muestran y emiten `shortcut` con la acción. Los de la ventana los atiende la interfaz (`useShortcuts`), que pide las combinaciones con `get_shortcuts` y escucha `keydown` en fase de captura en `window`, para ganar a CodeMirror; compara con `KeyboardEvent.code`, la tecla física, para que no dependa de la distribución del teclado. Poner el cursor en una sección es un estado de `App` (`pendingFocus`) que la sección limpia al cumplirlo: así espera a que se despliegue y a que se monte la del día nuevo, y la nota, a que termine de cargar. `quick_task` y `quick_note` van antes a hoy, para no apuntar en otro día por descuido. Solo se leen al arrancar, como el resto de `config.ini`.

**Nombre de las notas configurable.** `name` en `[notes]` de `config.ini` lo da, con los códigos de fecha de Obsidian (moment.js), para que el cliente copie el formato que ya usa allí. Solo los numéricos (`YYYY`, `YY`, `MM`, `M`, `DD`, `D`), `[texto]` literal y `/` o `\` como subcarpetas; el resto del texto se deja tal cual, aunque moment interpretaría algunas letras. No se buscan archivos por nombre: la aplicación siempre va de la fecha al archivo (`NoteFiles::path`), también para marcar los días del calendario, así que no hace falta leer nombres ni el formato tiene que ser reversible. `NameFormat::parse` exige año, mes y día (si no, varios días compartirían archivo) y rechaza lo que no vale en Windows o sale de la carpeta (`..`, carpetas vacías, `:`, punto o espacio al final); un formato rechazado deja el de por defecto. El temporal de guardado va junto al archivo, en su subcarpeta.

**Idiomas en archivos JSON.** Un archivo por idioma en `config/lang`, con el código como nombre y un objeto plano clave → texto. JSON y no texto o CSV porque admite comillas, saltos de línea y comas sin reglas de escape propias, y lo leen igual Rust (`serde_json`) y la interfaz. Rust es la única fuente: los necesita para el menú contextual, la bandeja y los errores, y se los da a la interfaz con `get_translations`, que `main.tsx` espera antes del primer render, como la orientación. La plantilla inglesa va compilada en la aplicación y rellena las claves que falten, así que un idioma a medias o un archivo roto no dejan huecos; un archivo que no se puede leer no aparece en el menú. Sin elección guardada, el idioma del sistema (`sys-locale`; primero `es-ES`, luego `es`) y si no, el inglés. Al elegir un idioma, o al cambiar un archivo de `lang` (el vigilante de `config`), se recarga y, si los textos cambian, se emite `language-changed` y se cambian los textos de la bandeja. La interfaz vuelve a pintarse desde `App` (`useLanguage`); el editor de la nota cambia su marcador y su etiqueta con un `Compartment`. Las fechas y la hora usan `language.locale` con `Intl`, y los días de la semana también salen de `Intl`. Los plurales los elige `Intl.PluralRules`. Las plantillas solo se copian si no existe la carpeta `lang`, para que el usuario pueda quitar un idioma; si la carpeta se queda sin ningún `.json` (al arrancar o al recargar), se vuelve a crear `en.json`, que sirve de plantilla y mantiene el submenú; un test comprueba que todas tienen las mismas claves.

**Paletas y estilos en el archivo del usuario.** `App.css` solo tiene la base (Menta y Suave en `:root`). Las demás paletas y estilos están activos en la plantilla `style.css` y la aplicación los toma de ahí, de modo que el usuario puede cambiarlos o quitarlos. `PALETTES` y `STYLES` (`appearance.ts`) contienen solo la base. Un test comprueba que la plantilla define todas las paletas y estilos con `--name`.

## Memoria

La aplicación tiene que ser ligera: está siempre abierta, en segundo plano o encima de las demás. Desde la 0.4.0 se mide el consumo de RAM durante el desarrollo, para ver cuándo un cambio lo dispara y no descubrirlo cuando ya se ha publicado.

**Qué se mide.** El conjunto de trabajo privado (la columna «Memoria» del Administrador de tareas) del ejecutable de la aplicación (`GerchisNotes.exe` desde la 0.5.0; `notas-diarias.exe` antes, o al compilar solo con `cargo`) **más** los procesos `msedgewebview2.exe` que cuelgan de él. La mayor parte de la RAM la usa WebView2, no el proceso de Rust, así que mirar solo el ejecutable da una cifra engañosa. El script busca los dos nombres.

**Cómo.** Con la aplicación abierta:

```powershell
powershell -File scripts/measure-memory.ps1                         # una medida, con el desglose por proceso
powershell -File scripts/measure-memory.ps1 -Samples 30 -Interval 2 # mínimo, media y máximo durante un minuto
```

Las cifras que se comparan entre sí salen de la build de release (`pnpm tauri build`, instalada o lanzada desde `target/release`). En `pnpm tauri dev`, el binario de depuración y el servidor de Vite dan cifras más altas: solo valen para comparar entre sí, en el mismo modo.

**Cuándo.**
- Antes de cada versión, con la build que se va a entregar. Se apunta en la tabla de abajo.
- Durante el desarrollo, al añadir algo que pueda pesar: una dependencia o una librería de la interfaz, cachés, vigilantes de archivos, listas largas o cálculos por cada día del mes.

**Escenario.** Para que las cifras sean comparables, siempre el mismo:
1. Al arrancar: la ventana visible en el día de hoy, después de unos segundos sin tocarla.
2. En uso: tras recorrer un par de meses en el calendario, abrir varias notas y añadir y mover tareas.
3. Oculta en la bandeja durante unos minutos.

Si una versión sube claramente respecto a la anterior, se busca la causa antes de publicarla.

| Versión | Fecha | Al arrancar | En uso | Oculta | Notas |
|---|---|---|---|---|---|
| 0.4.0 | | | | | Primera medida de referencia, pendiente |
| 0.4.0 + API (fase 1), API desactivada | 2026-12-22 | 121 MB (120–131); Rust 6,4 MB | | | Sin puerto abierto. Ver «API activada y desactivada» |
| 0.4.0 + API (fase 1), API activada | 2026-12-22 | 117 MB (113–124); Rust 7,0 MB | | | Tras 140 peticiones de lectura: 111 MB (107–116); Rust 7,5 MB |
| 0.4.0 + MCP (fase 2), solo MCP activado | 2026-12-22 | 114 MB (108–122); Rust 7,0 MB | | | Tras 120 llamadas de `gnotes mcp`: 118 MB (116–124); Rust 7,0 MB. Ver «Solo el MCP activado» |
| 0.4.0 + hooks (fase 3), API activada, sin hooks | 2026-12-22 | 106 MB (106–106); Rust 7,0 MB | | | Con la plantilla de `hooks.json`. Tras 43 escrituras por la CLI: 167 MB (144–182); Rust 7,1 MB. Ver «Con hooks» |
| 0.4.0 + hooks (fase 3), API activada, 9 hooks | 2026-12-22 | 109 MB (108–110); Rust 7,3 MB | | | Tras las mismas 43 escrituras: 135 MB (135–135); Rust 7,9 MB. Ver «Con hooks» |
| 0.4.0 + SSE (fase 4), API y MCP activados, sin cliente | 2026-12-22 | 112 MB (107–118); Rust 7,0 MB | | | Con 2 hooks (`note.template` y `*`). Ver «Con un cliente SSE» |
| 0.4.0 + SSE (fase 4), un cliente SSE conectado | 2026-12-22 | 105 MB (103–112); Rust 6,9 MB | | | Tras 11 eventos, cambios de ventana y de día: 137 MB (123–155); Rust 7,5 MB. Ver «Con un cliente SSE» |
| 0.5.0 + etiquetas (fase 2), sin temporizador en marcha | 2026-12-23 | 151 MB (145–154); Rust 7,6 MB | | | Con 15 tareas. CPU: 0,5 % de un núcleo. Ver «Con un temporizador en marcha» |
| 0.5.0 + etiquetas (fase 2), cuenta atrás en marcha | 2026-12-23 | 152 MB (152–153); Rust 7,6 MB | | 146 MB; Rust 7,5 MB | CPU: 0,8 % de un núcleo visible y 0,2 % oculta |
| 0.5.0 + etiquetas (fase 3) | 2026-12-23 | 112 MB (110–115); Rust 7,1 MB | | | Sin tareas, dos arranques. Sin `tauri-plugin-notification`, igual: 110 MB (110–111); Rust 7,1 MB |
| 0.5.0 | | | | | Medida de la build de release, pendiente |
| 0.6.0 | | | | | Con las 4 fases de etiquetas. Medida de la build de release, pendiente |

**API activada y desactivada.** Medido con la build de release, las carpetas reales y la ventana visible, 15 s después de arrancar, con 10 muestras cada 2 s y sin escribir nada. La diferencia está en el proceso de Rust: unos 0,6 MB con el servidor en marcha y 0,5 MB más tras 140 peticiones de lectura (estado, tareas, marcas de seis semanas, notas de casi dos meses, la especificación y Scalar). El total lo dominan los procesos de WebView2, que varían unos ±10 MB entre muestras y entre arranques, así que no deja ver la API: en esta medida salió incluso más bajo con la API activada. Ejecutables: `notas-diarias.exe` 9,4 MB (Scalar comprimido incluido) y `gnotes.exe` 0,9 MB. Faltan los escenarios «En uso» y «Oculta», que necesitan manejar la interfaz.

**Con hooks.** Medido con la build de release, carpetas temporales (`[folders]` de `config.ini` apuntando a ellas, y el archivo restaurado después), la API activada y la ventana visible, 15 s después de arrancar, con 10 muestras cada 2 s. Los 9 hooks de la prueba: `*` con un `command` (`findstr` a un archivo), `command` con `match` de `source` y `text`, `webhook` de notas con `headers`, `webhook` de `day.started`, un `webhook` que responde con una redirección, un `command` que agota su `timeout`, otro que vuelve a llamar a la API con `X-GNotes-Source: hook` (PowerShell) y uno solo para `ui`; además, uno rechazado por no ser local y otro desactivado. Las 43 escrituras: crear, completar, empezar, repetir y borrar tareas, y añadir a la nota, por la CLI. Lo que cuesta está en el proceso de Rust: unos 0,3 MB con los hooks cargados y unos 0,8 MB tras las escrituras (cada una da varios eventos, y algunas, un proceso o un POST). Los hilos vuelven a los de antes al terminar (un hilo por hook solo mientras tiene trabajo). El total sube igual sin hooks: lo que crece es WebView2, que recarga la lista, la nota y las marcas con cada `tasks-changed` y `note-changed`, y varía mucho entre muestras. `notas-diarias.exe` pasa de 9,4 MB a 9,8 MB porque enlaza `ureq` para los webhooks.

**Solo el MCP activado.** Mismo método, con `[api] enabled = false` y `[mcp] enabled = true` (`access = write`). La aplicación no cambia con la fase 2: el servidor axum es el mismo y el proceso de Rust queda en 7,0 MB, también tras 120 llamadas de `gnotes mcp` (estado, tareas, notas de casi dos meses, marcas de seis semanas, previstas y `append_to_note`). El total varía por WebView2, como antes. `gnotes mcp` es otro proceso, que solo existe mientras el agente lo tiene abierto: 2,0 MB privados (11 MB de conjunto de trabajo). `gnotes.exe` pasa de 0,9 MB a 2,4 MB por `rmcp` y tokio.

**Con un cliente SSE.** Medido con la build de release, carpetas temporales (como en «Con hooks»), `[api]` y `[mcp]` activados y la ventana visible, con 10 muestras cada 2 s. El cliente es `curl -N` en `GET /v1/events`. Conectarlo no cambia nada que se vea: el proceso de Rust sigue en 6,9–7,0 MB (un receptor del canal y una conexión abierta, que recibe un comentario cada 15 s), y el total salió incluso más bajo, por la variación de WebView2. Los eventos de la prueba (crear, completar y reabrir una tarea, añadir a la nota, ocultar, alternar dos veces y abrir otros días con `gnotes open`) llevan el proceso de Rust a 7,5 MB. Lo que sube el total es WebView2, que recarga al cambiar de día y al mostrarse, como en las medidas de la fase 3. Al desconectar el cliente, la API sigue respondiendo. `notas-diarias.exe` pasa de 9,8 MB a 9,9 MB; `gnotes.exe` sigue en 2,4 MB.

**Con un temporizador en marcha.** Medido con una build de release, otro identificador y carpetas temporales, 15 tareas y la API activada. RAM: 3 muestras. CPU: la suma de todos los procesos en ventanas de 8 s, alternando en pausa y en marcha tres veces con la ventana visible (en pausa 0,8, 0,4 y 0,4 % de un núcleo; en marcha 0,2, 1,6 y 0,6 %). Oculta, 0,2 % en los dos casos: no se repinta nada. Cada segundo cambia un solo nodo de texto, el del botón, y la traza da un layout y un dibujo, unos 3 ms en total. Una primera medida, sin dejar asentarse la aplicación y con otro método, dio un 20 % en marcha; no se ha repetido, y con la aplicación recién abierta salió también un 12 % en pausa. No incluye lo que gaste Windows en componer el fondo acrílico (`dwm.exe`), ni son comparables con las de otras versiones, medidas con otros datos.

## Pendiente

**Tareas recursivas.**
- Falta probar en la aplicación el menú «Repetir» / «Dejar de repetir», el icono, la creación al cambiar de día y la vista previa de los días futuros; solo están comprobados el compilado y los tests de Rust.
- La vista previa calcula cada día del mes visible por separado (`planned_counts`): con muchas reglas podría notarse al cambiar de mes.
- Una madre que solo aloja hijas no se puede hacer recursiva por sí misma desde el menú (ya es recursiva y solo ofrece «Dejar de repetir»), ni se puede cambiar la frecuencia sin cancelar antes.

**Internacionalización.**
- El primer día de la semana solo puede ser lunes o domingo; los idiomas que empiezan en sábado usan el lunes.
- `index.html` empieza con `lang="es"` hasta que llegan los textos; el título de la ventana y el de la bandeja (Gerchis' Notes) no se traducen, porque son el nombre de la aplicación.
- Los nombres de las paletas y estilos (`--name` en `style.css`, y Menta y Suave en `appearance.ts`) no dependen del idioma.
- Los mensajes de la consola (`eprintln!`, `console.error`) siguen en español.
- Falta probar en la aplicación el cambio de idioma y la recarga en caliente de `lang`; solo están comprobados el compilado y los tests.
- Las claves de paletas y estilos (`menta`, `nitido`…) están en español y ya son un contrato: las usa el CSS del usuario y se guardan en `localStorage`. Si se renombran, hay que hacerlo antes de publicar y migrar la elección guardada.
- Nombres de datos y entorno en español: `tareas.db` e identificador `local.notasdiarias.app` (cambiarlo mueve la carpeta de datos), que se quedan así con el nombre oficial (ver «Nombre oficial»). La carpeta `Documentos\Notas diarias` solo se usa si ya existía.
- Documentación en español.

**Configuración del usuario.**
- La plantilla solo se copia si el usuario no tiene `style.css` (y las de idioma, si no tiene la carpeta `lang`): las paletas, estilos, idiomas o claves nuevas, o los cambios en los que ya existen, no llegan a quien ya tiene los archivos (las claves nuevas se ven en inglés). Haría falta un mecanismo de actualización, como una versión en la plantilla, un aviso o una fusión.
- La URL del protocolo (`http://config.localhost/`) es la de Windows; en macOS y Linux sería `config://localhost/`.
- No se pueden usar fuentes propias desde `config`: habría que servir archivos de fuentes por el protocolo.
- Falta probar en la aplicación la carga, la recarga en caliente y «Ir a la carpeta de configuración»; solo están comprobados el compilado y los tests.
- Falta probar en la aplicación `config.ini` (creación, carpetas cambiadas y nombre de las notas); solo están comprobados el compilado y los tests de `settings.rs` y `notes.rs`.
- Falta probar en la aplicación los atajos de teclado; solo están comprobados el compilado y los tests. Quien ya tiene `config.ini` no recibe la sección `[shortcuts]` de la plantilla, aunque los atajos por defecto funcionan igual. Los atajos no aparecen en ningún sitio de la interfaz.
- Cambiar `name` no renombra las notas existentes, y quien ya tiene `config.ini` no recibe la sección `[notes]` de la plantilla (mismo problema que `style.css`). Los nombres de mes y día (`MMMM`, `dddd`) no están: dependerían del idioma. Un error en el archivo solo se avisa por consola, que el cliente no ve.

**API local, CLI, MCP y hooks.** Las cuatro fases están implementadas (ver [`api.md`](api.md)).
- La fase 4 se ha probado de punta a punta con la build de release y carpetas temporales: SSE (los mismos eventos, `id` y `source` que el hook `*`, comentario cada 15 s, también con `mcp-token`, y que la API sigue bien al desconectar el cliente), `gnotes show`, `hide`, `toggle` y `open` (con `windowVisible` de `/status` y el `source: api` de `window.shown` y `window.hidden`), los 403 del `mcp-token` en la ventana, el 415 sin `Content-Type` y los 400 de `/ui/open`. En `note.template`: el rechazo en `hooks.json` de un `timeout` de más de 5 s y de otros eventos en `on`, que `*` no lo recibe, que la interfaz lo pide al abrir un día sin nota y no crea el archivo, y que un fallo o un tiempo agotado van a `hooks.log`. El texto propio del 403 de la ventana (`error.accessDeniedWindow`), en las cuatro rutas, con `access` `full` y `read`, en inglés y en español; el de `access` sigue saliendo en lo demás. Una carpeta `lang` copiada antes de la clave da el texto en inglés (ver «Configuración del usuario»).
- Falta ver en la ventana, que no se deja capturar: que la plantilla aparece en el editor, que se guarda al cambiarla (y no antes), que `gnotes open --focus` despliega la sección y pone el cursor, que `hide` guarda una nota a medio escribir y que `open` no cambia de día si la nota no se puede guardar. Tampoco se ha probado un cliente SSE lento que se quede atrás (más de 256 eventos), ni si `app.quitting` llega por SSE al salir.
- El instalador NSIS lleva `gnotes.exe` y cambia el `PATH`; está comprobado el script del `PATH` por separado (añadir, repetir, quitar) y el contenido del instalador, pero no una instalación y desinstalación reales. El MSI no cambia el `PATH`.
- Quien ya tiene `config.ini` no recibe las secciones `[api]` y `[mcp]` de la plantilla (mismo problema que `style.css`): hay que añadirlas a mano.
- `gnotes mcp` se ha probado de punta a punta con la build de release y carpetas temporales, con MCP Inspector (`--cli`) en los tres modos (las 17 herramientas que había entonces, el filtrado y las anotaciones) y con un cliente propio para la sesión larga: aplicación cerrada (`appNotRunning`), MCP desactivado (`mcpDisabled`, con y sin `mcp-token`) y `tools/list_changed` al arrancar la aplicación. No se ha probado con un agente real (Claude Code o Claude Desktop) ni con el MCP Inspector gráfico.
- Los hooks se han probado de punta a punta con la build de release, carpetas temporales y la API activada, y con la CLI como origen de los cambios: la plantilla (en español), el rechazo del webhook no local y de una errata, la recarga en caliente, `command` con stdin y las variables `GNOTES_*`, `webhook` con `headers` y sin seguir una redirección, el `timeout`, los filtros, `note.saved` agrupado (API y `hook` por separado), un hook que llama a la API con `source: hook`, y `day.started` una vez por día y con `previous`. Falta probar lo que necesita manejar la interfaz: `app.quitting` y la espera al salir desde la bandeja, `window.shown` y `window.hidden`, `note.saved` agrupado al teclear, al cambiar de día y al ocultar la ventana (`settle_note_events`), y el cambio de día a medianoche con la ventana abierta (`today-changed`, copias recursivas y que la lista recargue). Tampoco un hook `command` con `.bat`, ni el hilo de un hook muy lento con muchos eventos en cola.
- La API, la CLI y `/docs` se han probado de punta a punta con la build de release (con carpetas temporales). Falta ver en la aplicación que la interfaz recarga con `tasks-changed` y `note-changed`: la ventana protegida al compartir pantalla no se deja capturar. Los tests de Rust cubren `ops.rs` y las reglas de `api.rs`, pero no las peticiones HTTP.

**Etiquetas en las tareas.** Hechas las cuatro fases: ver [`etiquetas.md`](etiquetas.md).
- La interfaz de la fase 1 se ha probado en Edge sin ventana, con la interfaz compilada y los comandos de Rust simulados: estados de la hora, edición, enlaces (hasta la llamada a `openUrl`), arrastre, teclado, subtareas, madres fijadas, previstas, 220 y 380 px, los 6 estilos y `forced-colors`. El texto de las etiquetas tiene un contraste de 4,7 o más en las 9 paletas, en claro y en oscuro.
- Falta ver en la ventana real: que el enlace se abre en el navegador, que la hora cambia de estado sola con la ventana abierta y tras estar oculta, el menú contextual sobre una fila con etiquetas, un lector de pantalla y las etiquetas sobre el fondo acrílico (sobre todo en «Cristal»).
- La 2A se ha probado de punta a punta con una build de desarrollo, otro identificador y carpetas temporales: la migración de una base v5, la llegada a cero a su hora con la ventana oculta, los eventos por webhook, la CLI, los errores de la API, los duplicados, la regla y la prevista de una recursiva, la importación que mueve, `control_timer`, el reinicio con una cuenta en marcha (reciente y de hace 10 minutos), y en la interfaz, que se ve el texto entero y que completar escribe el tiempo. La importación que duplica o fusiona, solo con tests.
- La 2B se ha probado en la aplicación real, aislada igual que la 2A, con ratón y teclado simulados: los botones, la edición mientras llega a cero o se pausa desde la API, completar, el total, la ventana oculta, los 6 estilos, 220 px, `forced-colors` y el contraste (4,7 o más en todas las paletas, en claro y en oscuro).
- Falta ver de los temporizadores en la ventana real: la opción «Reiniciar temporizador» del menú nativo (está probado lo que hace, no que salga), el anuncio de la llegada a cero con un lector de pantalla, el botón en marcha sobre el fondo acrílico y ocultar desde la bandeja o el atajo.
- Falta probar los temporizadores con una suspensión real del equipo y con un cambio de hora, y la migración a v6 con datos reales (conviene copiar antes `tareas.db`: una versión anterior de la aplicación no conoce la v6).
- Los avisos de la fase 3 se han probado con una build de release aislada: `[HH:MM!]`, `[HH:MM !3m]` y `[6s!]` con la ventana oculta, `task.due` y `task.timerExpired`, que no se repiten al reiniciar, y el texto con la protección activada y desactivada. Se han leído del centro de notificaciones: en el equipo de la prueba no salían en pantalla.
- Falta ver de los avisos: que salen en pantalla y con sonido, **el clic** (abrir la ventana en el día de la tarea), el nombre y el icono de la aplicación instalada, y una suspensión y un cambio de día reales.
- El filtro de la fase 4 se ha probado en Edge sin ventana, con los comandos de Rust simulados. Falta verlo en la ventana real: el menú contextual sobre una lista filtrada, los colores sobre el fondo acrílico y un lector de pantalla. No se ha medido la RAM: no añade dependencias ni procesos, y entra en la medida pendiente de la 0.6.0.
- Quien ya tiene la carpeta `lang` ve en inglés los textos nuevos: los del filtro (`tasks.filter*`, `tasks.addFiltered` y `tasks.moveFiltered`), los de los avisos (`notice.*`), los `tags.*` (los que salen al pasar por una etiqueta y los que leen los lectores de pantalla) y los textos y errores de los temporizadores. En su ayuda de la CLI (`cli.help`, que ya existía) no sale `gnotes timer`, aunque funciona.

## Fuera de alcance por ahora

Buscar, mover tareas entre días, plantillas y ajustes en la interfaz. Los recordatorios dejan de estar aquí: son la fase 3 de [`etiquetas.md`](etiquetas.md).
