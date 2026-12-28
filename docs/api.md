# API local, CLI, MCP y hooks

> **Estado: implementado** (fases 1 a 4, 2026-12-22): la API, la CLI, el servidor MCP, los hooks, el cambio de día en Rust, los eventos por SSE, el control de la ventana y `note.template` (ver «Fases»). Lo que se decidió al implementar cada fase está en «Decisiones de la fase 1» a «Decisiones de la fase 4».

Objetivo: que otros programas puedan leer y cambiar notas y tareas, y que la aplicación avise de lo que pasa para automatizar tareas. Hay cuatro piezas:

- **API HTTP local**, opcional y desactivada por defecto.
- **CLI** (`gnotes`), que es un cliente de esa API para usarla desde la consola y desde scripts.
- **Servidor MCP** (`gnotes mcp`), para que un agente de IA consulte y cree notas y tareas.
- **Hooks**: programas o URL que la aplicación llama cuando ocurre algo.

```mermaid
flowchart LR
  Agent[Agente de IA] -->|MCP por stdio| MCP[gnotes mcp]
  MCP -->|HTTP + token| API
  CLI[gnotes.exe] -->|HTTP + token| API
  Scripts[Scripts / backend] -->|HTTP + token| API
  API[api.rs - axum] --> Core
  UI[Interfaz] -->|invoke| Core[Comandos: notes.rs, tasks.rs, recurrence.rs]
  Core --> Events[Emisión de eventos]
  Events -->|tasks-changed, note-changed| UI
  Events --> Hooks[hooks.rs: command / webhook]
  Events -->|SSE| API
```

## Decisiones

**axum como servidor.** Es una función opcional: si no se activa, no se arranca nada y no consume RAM. Se prefiere la opción más cómoda para crecer a la más mínima (`tiny_http`). Además reutiliza el runtime de tokio que ya trae Tauri (`tauri::async_runtime`). Hay que medir con `scripts/measure-memory.ps1` con la API encendida y apagada, y apuntarlo en la tabla de «Memoria» de `arquitectura.md`.

**CLI como ejecutable aparte.** El ejecutable de la aplicación es de ventana en release (`windows_subsystem = "windows"` en `main.rs`), así que no puede escribir en la consola. La CLI es un segundo binario de consola en el mismo crate (`src-tauri/src/bin/gnotes/`), que usa `tauri_app_lib` para la configuración y los textos sin arrancar Tauri ni WebView2. Habla con la aplicación en marcha a través de la API; nunca abre la base de datos ni las notas por su cuenta. Así hay un único escritor, los hooks se disparan igual y la interfaz se entera.

**El comando se llama `gnotes`.** Es la abreviatura del nombre oficial, Gerchis' Notes (ver «Nombre oficial» en `arquitectura.md`). Las variables de entorno (`GNOTES_*`) y la cabecera `X-GNotes-Source` siguen el mismo nombre. Es un contrato: en cuanto haya scripts y hooks que lo usen, cambiarlo los rompe.

**Hooks en `config/hooks/hooks.json`.** Van en una subcarpeta propia, como `styles` y `lang`. JSON porque los hooks son una lista con filtros, algo que en INI quedaría forzado.

**Configuración en `config.ini`.** Activar la API y elegir el puerto es un ajuste más, con comentarios para el usuario. Como el resto del archivo, solo se lee al arrancar.

**Puerto fijo, configurable.** Por defecto es el 47615, y se cambia con `port` en `[api]`. No se elige al azar ni se anota en ningún archivo: la CLI lee el mismo `config.ini`, así que siempre usa el puerto que use la aplicación. Si el puerto está ocupado al arrancar, la API no se activa. El aviso queda en `hooks.log`, porque la consola no la ve nadie, y la aplicación sigue funcionando sin la API.

**`gnotes.exe` en el `PATH`.** El instalador añade la carpeta de la aplicación al `PATH` del usuario (`HKCU\Environment`, sin pedir permisos de administrador) y la quita al desinstalar. Así `gnotes` funciona desde cualquier consola nueva.

**Webhooks solo locales.** Un `webhook` solo puede apuntar a este equipo: `localhost`, `127.0.0.0/8` o `::1`. Cualquier otra URL se rechaza al cargar `hooks.json` y se apunta en `hooks.log`. Para enviar algo a Internet, se usa un hook `command` o un servicio local que lo reenvíe. Así las notas no salen del equipo sin que el usuario lo haya programado él mismo.

**Nombres en inglés.** Rutas, campos JSON, nombres de eventos, subcomandos de la CLI y claves de configuración van en inglés, por el alcance internacional. Los textos que ve el usuario (errores, salida de la CLI, comentarios de la plantilla) tienen su clave en `lang`.

## Configuración

Sección nueva en `templates/config.ini` (la del MCP, `[mcp]`, está en «Servidor MCP»). El servidor HTTP arranca si `[api]` o `[mcp]` están activados:

```ini
[api]

; Local HTTP API, for other programs and the gnotes command line tool.
; Only reachable from this computer. Default: false
enabled =

; Port it listens on (127.0.0.1 only). Default: 47615
port =
```

Archivos nuevos en la carpeta de configuración:

| Archivo | Qué es |
|---|---|
| `api/token` | Token de la API (CLI, scripts y hooks). Se genera al arrancar con la API activada si no existe; borrarlo lo renueva |
| `api/mcp-token` | Token de `gnotes mcp`. Se genera al arrancar con el MCP activado si no existe; borrarlo lo renueva y revoca al agente |
| `hooks/hooks.json` | Hooks. Si no existe, se crea con una plantilla vacía y comentada en `description` |
| `hooks/hooks.log` | Ejecuciones fallidas y lentas de los hooks, con un tamaño máximo |

`hooks.json` sí se recarga en caliente con el vigilante de `config` (`config-file-changed`), porque no obliga a reabrir nada.

## Seguridad

- Escucha solo en `127.0.0.1`.
- Cada petición lleva `Authorization: Bearer <token>`. Sin él, responde 401. Las únicas excepciones son la documentación (`/v1/openapi.json` y `/docs`), que no contiene datos del usuario.
- Comprueba la cabecera `Host` (`127.0.0.1:<port>` o `localhost:<port>`) para evitar ataques de DNS rebinding.
- No se envían cabeceras CORS, así que una página web no puede leer las respuestas.
- No se expone nada que cambie la configuración, la apariencia ni la salida de la aplicación.

**Token siempre obligatorio.** No hay opción para desactivarlo. A diferencia del SSL, la autenticación no protege lo que viaja, sino quién se conecta, y a `127.0.0.1` se puede conectar más que el propio usuario:

- **Páginas web.** Cualquier web abierta en el navegador puede enviar peticiones a `127.0.0.1:47615`. No puede leer las respuestas, pero sí enviar peticiones «simples» (un POST de formulario) que añadan texto a una nota o creen tareas. Una página no puede conocer el token.
- **Otros usuarios del equipo.** Otra cuenta de Windows (Escritorio remoto, un servicio) no puede leer los archivos del usuario, pero sí conectarse al puerto, porque es del equipo y no de la sesión. El token está en la carpeta del usuario, fuera de su alcance.

Como segunda barrera, aunque haya token:

- Las peticiones que escriben exigen `Content-Type: application/json`. Así el navegador obliga a una consulta previa (CORS preflight), que la API no acepta, y ninguna página puede escribir.
- Se comprueba siempre la cabecera `Host`.
- El token se compara en tiempo constante.

**Sin SSL.** La API va por HTTP sin cifrar, a propósito:

- El tráfico a `127.0.0.1` no sale del equipo: no pasa por la tarjeta de red y nadie puede capturarlo desde la red.
- Para leer el tráfico de loopback hace falta un programa en la sesión del usuario o permisos de administrador. Con eso ya se pueden leer directamente las notas, `tareas.db` y el token, que están en disco sin cifrar.
- Para `localhost` haría falta un certificado autofirmado, que `curl`, PowerShell o n8n rechazan si no se instala como raíz de confianza en Windows.

**SSL obligatorio si se abre a la red.** Si algún día la API escucha fuera de loopback (otro equipo, un backend remoto) o los webhooks dejan de ser solo locales, el SSL pasa a ser obligatorio junto con la autenticación. No se debe añadir una opción para escuchar en otra dirección sin él.

## API HTTP

Base: `http://127.0.0.1:<port>/v1`. Los cuerpos y las respuestas van en JSON.

**Fechas.** Donde haya `{date}` vale `AAAA-MM-DD`, `today`, `yesterday` o `tomorrow`. Rust los resuelve con la fecha local (`chrono`).

**Errores.** Usan el mismo formato que los comandos de la interfaz, `{ code, message }`, con `message` en el idioma elegido (clave `error.<code>`) y un código HTTP según el caso:

| HTTP | Códigos |
|---|---|
| 400 | `invalidDate`, `emptyTask`, `invalidChange`, `moveIntoItself`, `parentOtherDay`, `parentConflict` (nuevo), `invalidFrequency` (nuevo), `invalidRange` (nuevo), `noTimer` (la tarea no tiene temporizador), `invalidTimerAction`, `invalidRequest` (nuevo: JSON o parámetros mal formados, `Host` incorrecto) |
| 401 | `unauthorized` (nuevo) |
| 403 | `apiDisabled`, `mcpDisabled`, `accessDenied` (fuera del `access` del MCP) (nuevos) |
| 404 | `taskMissing`, `parentMissing`, `noteMissing` (nuevo), `ruleMissing` (nuevo) |
| 409 | `duplicateTask`, `duplicateText`, `noteConflict` (nuevo) |
| 500 | `database`, `readNote`, `saveNote` |

`invalidRequest` también sale con 404 (ruta desconocida), 405 (método no admitido) y 415 (una petición que escribe sin `Content-Type: application/json`).

### Estado

| Método | Ruta | Respuesta |
|---|---|---|
| GET | `/status` | `{ appVersion, apiVersion, today, lang, windowVisible }` |

### Notas

| Método | Ruta | Cuerpo | Respuesta |
|---|---|---|---|
| GET | `/notes?from=&to=` o `/notes?dates=` | — | Varias notas. Ver «Varias notas» |
| GET | `/notes/{date}` | — | `{ date, content, etag }`; 404 si no hay archivo |
| PUT | `/notes/{date}` | `{ content }` + `If-Match: <etag>` (opcional) | `{ etag }`; 409 `noteConflict` si el archivo cambió. Equivale a `write_note` con `base`. Sin `If-Match` sobrescribe sin comprobar, como manda HTTP (`replace_note` del MCP exigirá el etag) |
| POST | `/notes/{date}/append` | `{ text }` | `{ etag }`. Añade al final, en una línea nueva, de forma atómica. Crea la nota si no existe |

El `etag` es un hash del contenido. `append` se hace en Rust (leer, añadir y escritura atómica) con el mismo final de línea que tenga el archivo.

#### Varias notas

- **Qué días.** Un rango (`from` y `to`, como mucho 92 días, el mismo límite que las previstas) o una lista de fechas separadas por comas (`dates=2026-12-01,2026-12-08,today`, como mucho 92), para días que no van seguidos. Si se dan las dos cosas, o ninguna, responde 400 `invalidRange` (nuevo).
- **Respuesta.** `{ notes: [{ date, content, etag }], missing: [fechas], next }`, por fecha ascendente. Los días sin nota van en `missing` y no dan error. Como siempre, se va de la fecha al archivo (`NoteFiles::path`): no se buscan archivos por nombre.
- **Tamaño máximo.** La respuesta lleva como mucho unos 200 000 caracteres de contenido (`?maxChars=` lo baja). Las notas no se cortan: si la siguiente no cabe, la respuesta termina antes y `next` dice desde qué fecha seguir. Si ha terminado, `next` es `null`. Una sola nota que supere el máximo se devuelve entera, sola. Así un agente no llena su contexto por pedir un año de golpe, y un script puede recorrerlas todas.
- **Solo lectura.** Para cambiar una nota se usan las rutas de un solo día.

### Tareas

| Método | Ruta | Cuerpo | Respuesta |
|---|---|---|---|
| GET | `/days/{date}/tasks` | `?tree=true` opcional | Lista plana como `list_tasks`, o anidada (`children`) |
| POST | `/days/{date}/tasks` | `{ text, parentId?, parentText?, frequency? }` | `{ task, parent }` (201). `parent` es `null` sin madre. Ver «Crear tareas» |
| GET | `/tasks/{id}` | — | Tarea |
| PATCH | `/tasks/{id}` | `{ text?, done?, inProgress?, parentId?, parentText? }` | `{ task, parent? }`. Es parcial: la API completa lo que falte antes de llamar a `update_task`. `done` e `inProgress` a la vez en `true` dan 400. Ver «Cambiar la madre con PATCH» |
| POST | `/tasks/{id}/move` | `{ parentId \| parentText, index }` | `{ parent }` (200); `parent` es `{ task, created }`, o `null` en el primer nivel. `parentId: null` lleva la tarea al primer nivel. `parentText` busca la madre igual que al crear y, si no existe, la crea en el día de la tarea, pendiente y al final del primer nivel, en la misma transacción que el movimiento (`task.created` y después `task.moved`). Si la tarea es recursiva, la madre creada hereda la recurrencia (ver «Crear tareas»). Las dos a la vez, 400 `parentConflict`. Si el texto es el de la propia tarea o el de una descendiente, 400 `moveIntoItself` |
| DELETE | `/tasks/{id}` | — | — (204); borra también las subtareas |
| POST | `/tasks/{id}/timer` | `{ action }`: `start`, `pause` o `reset` | Tarea (200). Ver «Temporizadores» |
| PUT | `/tasks/{id}/recurrence` | `{ frequency }` | — (204); como `set_recurrence` con `today` |
| DELETE | `/tasks/{id}/recurrence` | — | — (204); como `cancel_recurrence` |
| POST | `/days/{date}/import` | `{ from }` | `{ count }`; como `import_pending_tasks` |
| GET | `/days/{date}/planned` | — | Previstas, como `preview_recurring_tasks` |

#### Etiquetas

Las tareas, las previstas y las reglas llevan dos campos que salen de `text` al leerlo; no se guardan ni se pueden enviar. La gramática está en [`etiquetas.md`](etiquetas.md).

```json
{
  "text": "Reunión con cliente [15:00-16:00] [!] https://meet.google.com/abc",
  "title": "Reunión con cliente https://meet.google.com/abc",
  "tags": { "time": { "start": "15:00", "end": "16:00" }, "priority": 1, "links": ["https://meet.google.com/abc"] }
}
```

- `title` es el texto sin las etiquetas entre corchetes. Las personas se quedan como `@Ana`. Puede quedar vacío (`[15:00]`).
- `tags` es siempre un objeto y solo lleva lo que hay: `{}` sin etiquetas ni enlaces. `time` es del día de la tarea, en hora local y `HH:MM`; `end` falta en una hora límite. `time.notifyBefore` son los minutos de antelación del aviso de Windows: 0 con `[15:00!]`, 10 con `[15:00 !10m]`; falta si no avisa. `priority` es 1 (`[!]`) o 2 (`[!!]`).
- `tags.categories` son los nombres de `#trabajo`, sin `#`, y `tags.people`, los de `[@Ana]`: en su orden y sin repetir, sin distinguir mayúsculas. No hay filtro por etiqueta en la API.
- Para poner, cambiar o quitar una etiqueta se cambia `text`. Lo que no se reconoce no da error: se queda como texto.
- Los eventos llevan los mismos campos en `data.task`. Un cambio de etiqueta es un cambio de `text` en `task.updated`; `title`, `tags` y `timer` no salen en `changes`.

#### Temporizadores

Una tarea con `[30m]` (cuenta atrás) o `[>]` (cronómetro) lleva `tags.timer`, lo que dice la etiqueta, y `timer`, cómo va. Las previstas y las reglas, solo `tags.timer`.

```json
{
  "text": "Informe [30m>5m]",
  "tags": { "timer": { "kind": "countdown", "duration": 1800 } },
  "timer": { "state": "running", "elapsed": 723, "remaining": 1077, "runningSince": "2026-12-23T14:47:57.412+01:00" }
}
```

- `kind` es `countdown` o `stopwatch`; `duration`, en segundos, falta en el cronómetro. `notify` es `true` con `[30m!]`, que da un aviso de Windows al llegar a cero, y falta en las demás.
- `timer` es `null` sin etiqueta. `state` es `idle`, `running` o `paused`. `elapsed` y `remaining` son segundos en el momento de la respuesta; `remaining` es negativo al pasar de cero y falta en el cronómetro.
- `runningSince` solo está en marcha: ahora − `runningSince` = transcurrido. Sirve para pintar la cuenta sin volver a preguntar.
- **El tiempo se escribe en `text`** al pausar, al completar la tarea o quitarle «en curso», y al llegar a cero, no cada segundo. Mientras corre, el valor bueno es `timer.elapsed`.
- **No cuenta para comparar textos.** `Informe [30m]` e `Informe [30m>5m]` son la misma tarea para los duplicados y para `parentText`.
- `start` pone la tarea en curso (y la reabre si estaba completada) y pausa el que hubiera en marcha, sea del día que sea. `pause` no quita «en curso». `reset` borra lo transcurrido y lo para. Repetir una acción no hace nada y responde 200.
- `PATCH` guarda el `text` que llega, también lo transcurrido: enviar `Informe [30m]` lo pone a cero. Para manejar el temporizador, mejor esta ruta.

#### Crear tareas

- **Madre por id o por texto.** `parentId` la señala por su id. `parentText` la señala por su texto, que es único en el día: se compara sin distinguir mayúsculas ni espacios al principio y al final, y sin contar el tiempo transcurrido de un temporizador, como la comprobación de duplicados. Así un script no tiene que leer la lista antes para saber el id. Hay que dar una de las dos o ninguna, que deja la tarea en el primer nivel. Si se dan las dos, responde 400 `parentConflict` (nuevo). Si `parentId` no existe, 404 `parentMissing`, y si es de otro día, 400 `parentOtherDay`.
- **Madre creada si no existe** (también al mover y en `PATCH`). Si ninguna tarea del día tiene el texto de `parentText`, se crea la madre, pendiente y al final del primer nivel, y la tarea nueva se crea dentro. Todo va en la misma transacción. La respuesta es `{ task, parent: { task, created } }`: `created` indica si se ha creado. La CLI lo avisa, para que una errata no pase desapercibida. Se emite `task.created` para la madre y después para la hija, con el mismo `source`. Solo se crea un nivel: `parentText` es el texto de una tarea, no una ruta.
- **La madre creada hereda la recurrencia de la hija.** Si la tarea es recursiva (porque se crea con `frequency` o porque se mueve una que ya lo es), la madre que se crea pasa a ser recursiva como madre que la aloja (`explicit = 0`), con su regla en el árbol de reglas como madre de la de la hija. Así, cada día que toque la hija aparece también la madre, y si se deja de repetir la hija, la madre deja de repetirse con ella, como ya hace `cancel_recurrence`. No toma la frecuencia de la hija como propia: no aparecería sola los días en que la hija no toca. Solo afecta a la madre creada en ese momento. Mover una tarea recursiva a una madre que ya existía y no es recursiva sigue como en la interfaz: la regla de la hija pasa al primer nivel y la madre no cambia.
- **Recurrente al crearla.** `frequency` (`daily`, `weekly` o `monthly`) crea la tarea y la hace recursiva en una sola transacción: si falla algo, no queda la tarea creada a medias. Equivale a `add_task` seguido de `set_recurrence` con `today`, así que, como en la interfaz, sus madres pasan a ser recursivas para contenerla, y la fecha de la tarea fija el día de la semana o del mes. Una frecuencia desconocida responde 400 `invalidFrequency` (nuevo).

#### Cambiar la madre con PATCH

- `parentId` y `parentText` funcionan como en `move`: `parentId: null` lleva la tarea al primer nivel; `parentText` busca la madre por texto y, si no existe, la crea, pendiente y al final del primer nivel del día de la tarea. Si la tarea es recursiva, la madre creada hereda la recurrencia como madre que la aloja. Las dos a la vez, 400 `parentConflict`.
- La tarea va **al final** de las hijas de su nueva madre. Para elegir la posición exacta se usa `move`. Si la madre no cambia (la tarea ya está en ella), no se mueve.
- Primero se aplica el texto y luego se busca la madre, así que la comparación usa el texto nuevo. Si `parentText` es el de la propia tarea o el de una descendiente, responde 400 `moveIntoItself`.
- Todo va en una sola transacción: si algo falla (un texto duplicado, por ejemplo), no se cambia nada ni se crea la madre.
- `parent` solo aparece en la respuesta si se envió `parentId` o `parentText`: `{ task, created }`, o `null` en el primer nivel.
- Los hooks reciben, por este orden y solo lo que haya ocurrido, `task.created` (la madre), `task.updated` (texto o estado) y `task.moved`.

### Calendario

| Método | Ruta | Respuesta |
|---|---|---|
| GET | `/days?from=&to=` | Marcas por día, como `day_marks`; como mucho 92 días (si no, 400 `invalidRange`) |

### Tareas recurrentes

Consultan las reglas de `recurrences`, no las copias de cada día, que ya están en `/days/{date}/tasks`.

| Método | Ruta | Cuerpo | Respuesta |
|---|---|---|---|
| GET | `/recurrences` | `?tree=true` opcional | Todas las reglas activas, en lista plana o anidada (`children`) |
| GET | `/recurrences/{id}` | — | Una regla, con sus descendientes; 404 `ruleMissing` (nuevo) |
| GET | `/recurrences/upcoming?from=&to=` | — | Por fecha, las tareas recursivas previstas, como `preview_recurring_tasks`. `from` por defecto es mañana y no puede ser hoy ni antes, porque esos días ya tienen sus copias; `to` por defecto es una semana desde `from`; el rango, como mucho 92 días. Solo los días con alguna |
| DELETE | `/recurrences/{id}` | — | — (204); cancela la regla, como `cancel_planned_recurrence`. Las copias que ya existen se quedan |

Cada regla:

```json
{
  "id": 7, "parentId": null, "text": "Revisar facturas",
  "frequency": "monthly", "hostOnly": false,
  "anchor": "2026-11-30", "lastDate": "2026-12-01",
  "nextDate": "2026-12-31", "todayTaskId": 41
}
```

- Lleva también `title` y `tags`, como una tarea (ver «Etiquetas»).
- `anchor` es la fecha de la tarea al activar la regla: en `weekly` da el día de la semana y en `monthly`, el día del mes (el último si el mes es más corto, como en `recurrence.rs`).
- `hostOnly: true` es una madre que solo aloja hijas recursivas (`explicit = 0`): su `frequency` no se usa sola y su `nextDate` es la primera de sus descendientes.
- `nextDate` es el próximo día **después de hoy** en que tocará. Se calcula con la misma regla que la generación (`is_due`), sin escribir nada.
- `todayTaskId` es la copia de hoy, si existe, para pasar a las herramientas de tareas. Si no, `null`.
- No se puede cambiar la frecuencia de una regla: igual que en la interfaz, hay que cancelarla y volver a activarla (ver «Pendiente» en `arquitectura.md`).

### Ventana y eventos

| Método | Ruta | Qué hace |
|---|---|---|
| POST | `/window/show` · `/window/hide` · `/window/toggle` | — (204). Muestra u oculta la ventana. Ocultar emite `window-hidden` para que se guarde la nota, como al cerrarla. `toggle` la oculta si está visible y sin minimizar, y si no la muestra |
| POST | `/ui/open` | `{ date, focus?: "tasks" \| "note" }` — (204). Muestra la ventana en ese día y, con `focus`, pone el cursor, como `quick_task` y `quick_note`. Un `focus` desconocido, 400 `invalidRequest` |
| GET | `/events` | Server-Sent Events con los mismos eventos y la misma envoltura que los hooks |

- Son peticiones que escriben, así que llevan `Content-Type: application/json` aunque no tengan cuerpo (la CLI envía `{}`). Así ninguna página web puede mostrar u ocultar la ventana.
- El token del MCP no puede usar `/window/*` ni `/ui/open` (403 `accessDenied`), sea cual sea `access`: el MCP no tiene herramientas de ventana. `/events` sí, porque es de lectura.
- `window.shown` y `window.hidden` llevan el `source` de quien llama (`api`, o `hook` con `X-GNotes-Source: hook`). Solo salen si la visibilidad cambia.

#### Eventos por SSE

```text
event: task.completed
id: 01JH...
data: {"event":"task.completed","id":"01JH...","at":"...","source":"ui","data":{...}}
```

- `event` es el nombre del evento, `id` su id y `data` la envoltura de los hooks, en una línea.
- Salen todos los eventos de la tabla de «Eventos», con `note.saved` agrupado igual que para los hooks. No hay filtros: cada cliente se queda con los que le interesen.
- Sin hooks y sin nadie conectado no se prepara ningún evento, como hasta ahora. Con un cliente conectado se preparan aunque no haya hooks.
- Cada 15 s sin eventos se envía un comentario (`:`), para que la conexión no se dé por muerta.
- No se repiten: lo que pasa mientras un cliente está desconectado se pierde (no se atiende `Last-Event-ID`). Un cliente que se queda más de 256 eventos atrás se desconecta y tiene que volver a conectarse.

### Lo que no se expone

`quit`, `cancel_quit`, `set_appearance_menu`, la apariencia, la orientación, los atajos y la escritura de configuración.

### Documentación OpenAPI

| Método | Ruta | Respuesta |
|---|---|---|
| GET | `/v1/openapi.json` | La especificación OpenAPI 3.1 de la API |
| GET | `/docs` | Página de documentación con Scalar, que lee `/v1/openapi.json` |

- **Generada desde el código.** Con `utoipa`, cada handler de axum lleva sus anotaciones (ruta, parámetros, cuerpos, respuestas y códigos de error), y la especificación sale de ahí. No se escribe a mano, así que no se puede quedar desfasada.
- **Sin token.** Las dos rutas no llevan datos del usuario, solo cómo es la API, así que se abren sin autenticación. Siguen la comprobación de `Host` y solo existen si el servidor está en marcha (`[api]` o `[mcp]` activados). El botón de probar de Scalar pide el token, y esas peticiones lo necesitan como cualquier otra.
- **Scalar va dentro del ejecutable**, sin CDN: la página funciona sin Internet y no carga nada de fuera del equipo. Cuesta en torno a 1 MB de ejecutable y no ocupa RAM hasta que se abre `/docs`.
- **Esquema de seguridad.** La especificación declara el token como `bearerAuth` en todas las rutas salvo estas dos.
- **Copia en el repositorio.** Un test genera la especificación y la compara con `docs/openapi.json`: falla si no coincide (y la reescribe con una variable de entorno, para actualizarla a propósito). Otro test comprueba que todas las rutas del router están en la especificación. Así los cambios de la API se ven al revisar el código.
- **En inglés y sin traducir**, como las descripciones del MCP: la leen desarrolladores y herramientas.
- **Es un contrato**, igual que la API: lo que publica es lo que darán por bueno los clientes que se generen con ella.

## CLI

Es el binario `gnotes.exe`, de consola, y se instala junto a la aplicación. Lee `config.ini` con `settings.rs` para saber el puerto y dónde está `api/token`, así que no hace falta pasarle nada. Por defecto escribe texto legible en el idioma elegido; con `--json` da la respuesta tal cual, para scripts.

```text
gnotes status
gnotes note show [date]                # la nota, por defecto la de hoy
gnotes note show --from d --to d       # varias, cada una bajo una línea con su fecha; sigue sola con `next`
gnotes note show --dates d1,d2,...
gnotes note append <text> [--date d]   # también lee de stdin: echo hola | gnotes note append -
gnotes note edit [date]                # abre la nota con $EDITOR / el programa asociado a .md
gnotes task list [date] [--tree]       # en texto, siempre en árbol; --tree cambia la forma de --json
gnotes task add <text> [--date d] [--parent id | --parent-text t] [--repeat daily|weekly|monthly]
gnotes task done <id> | start <id> | reopen <id>
gnotes task edit <id> [text] [--parent <id|none> | --parent-text t]   # al final de la nueva madre
gnotes task move <id> (--parent <id|none> | --parent-text t) --index n
gnotes task rm <id>
gnotes task repeat <id> daily|weekly|monthly
gnotes task norepeat <id>
gnotes timer start|pause|reset <id>               # el temporizador de una tarea con [30m] o [>]
gnotes repeat list [--tree]                       # reglas recurrentes, con su próxima fecha
gnotes repeat show <rule>
gnotes repeat upcoming [--from d] [--to d]        # previstas por día
gnotes repeat cancel <rule>
gnotes import --from <date> [--to <date>]
gnotes days --from <date> --to <date>
gnotes mcp                                        # servidor MCP por stdio (ver «Servidor MCP»)
gnotes show | hide | toggle | open [date] [--focus tasks|note]   # la ventana; sin salida
```

Códigos de salida:

| Código | Significado |
|---|---|
| 0 | Correcto |
| 1 | Error de la API (texto de `message`; con `--json`, el objeto completo) |
| 2 | Uso incorrecto |
| 3 | La aplicación no está en marcha o la API está desactivada, con un mensaje que explica cómo activarla |

Los textos de la CLI (ayuda, mensajes y etiquetas de la salida legible) llevan clave en `lang` (`cli.*`). Para el cliente HTTP, la opción más ligera es `ureq`, que es síncrono y solo lo usa el binario de la CLI.

## Servidor MCP

Permite que un agente de IA (Claude Code, Claude Desktop o cualquier cliente MCP) consulte y cree notas y tareas.

**Subcomando de la CLI, por stdio.** El agente lanza `gnotes mcp` como proceso hijo y habla con él por stdin y stdout (transporte stdio de MCP). `gnotes mcp` traduce cada herramienta a una llamada a la API HTTP, igual que el resto de la CLI. Por eso:

- No abre ningún puerto nuevo ni añade nada a la aplicación: si no se usa, no gasta RAM. El proceso solo existe mientras el agente lo tiene abierto.
- El token no se copia en la configuración del agente: `gnotes mcp` lo lee de `config/api/mcp-token`, su propio token (ver «Activación y modos»).
- Pasa por la capa común, así que la interfaz se entera de los cambios y los hooks se disparan.
- Necesita la aplicación en marcha con el MCP activado. Si no lo está, cada herramienta responde con un error que lo explica, en vez de que el servidor no arranque, para que el agente pueda decírselo al usuario.

Se descarta un endpoint MCP por HTTP dentro de la aplicación (`/mcp` en axum): obligaría a poner el token en la configuración del agente y no aporta nada a un agente local. Si algún día hace falta un agente remoto, entra en el caso de «SSL obligatorio si se abre a la red».

Configuración en el agente:

```text
claude mcp add gnotes -- gnotes mcp                       # Claude Code
{ "mcpServers": { "gnotes": { "command": "gnotes", "args": ["mcp"] } } }   # Claude Desktop y otros
```

### Herramientas

Los nombres y los parámetros siguen a la API. Las fechas admiten `today`, `yesterday` y `tomorrow`, porque el agente no siempre sabe qué día es.

| Herramienta | Equivale a | Anotación MCP |
|---|---|---|
| `get_status` | `GET /status` (incluye `today`) | solo lectura |
| `read_note` | `GET /notes/{date}` | solo lectura |
| `read_notes` | `GET /notes?from=&to=` o `?dates=`. Devuelve `next` si no han cabido todas; la descripción le dice al modelo que siga con él solo si lo necesita | solo lectura |
| `list_tasks` | `GET /days/{date}/tasks?tree=true` | solo lectura |
| `list_days` | `GET /days?from=&to=` | solo lectura |
| `list_recurring_tasks` | `GET /recurrences?tree=true` | solo lectura |
| `get_recurring_task` | `GET /recurrences/{id}` | solo lectura |
| `list_upcoming_recurring_tasks` | `GET /recurrences/upcoming?from=&to=` (sustituye a una herramienta por día: un solo día es `from` = `to`) | solo lectura |
| `append_to_note` | `POST /notes/{date}/append` | escribe, no destruye |
| `create_task` | `POST /days/{date}/tasks` (con `parentText` y `frequency`) | escribe, no destruye |
| `update_task` | `PATCH /tasks/{id}` | escribe |
| `move_task` | `POST /tasks/{id}/move` | escribe |
| `control_timer` | `POST /tasks/{id}/timer` | escribe, no destruye |
| `import_pending_tasks` | `POST /days/{date}/import` | escribe |
| `set_recurrence` | `PUT /tasks/{id}/recurrence` | escribe |
| `cancel_recurrence` | `DELETE /tasks/{id}/recurrence` con `taskId`, o `DELETE /recurrences/{id}` con `ruleId` (una de las dos) | escribe |
| `replace_note` | `PUT /notes/{date}` con `etag` obligatorio | **destructiva** |
| `delete_task` | `DELETE /tasks/{id}` | **destructiva** |

- Las anotaciones (`readOnlyHint`, `destructiveHint`) hacen que el agente pida confirmación antes de las destructivas.
- `replace_note` exige el `etag` de una lectura previa, para que el agente no sobrescriba una nota que no ha leído o que ha cambiado mientras tanto.
- No hay herramientas de ventana ni de configuración. La API no deja al token del MCP usar las rutas de la ventana.
- Los resultados son JSON compacto: listas en árbol con `id`, `text`, estado, `recurrence`, `tags` (si hay) y `timer` (si está en marcha o pausado), para no gastar contexto del agente. `title` no sale en ninguna respuesta: repite el texto.
- `create_task` y `update_task` explican en su descripción cómo se escriben las etiquetas (ver «Etiquetas»).

### Privacidad y riesgos

- **Los datos salen del equipo.** Lo que lee el agente (notas y tareas) se envía al proveedor del modelo, salvo que el modelo sea local. Con `read_notes` puede ser mucho de golpe (semanas o meses de notas), aunque lo limite el tamaño máximo por respuesta. Es la única pieza del diseño que lo permite: la API y los webhooks se quedan en el equipo. Es una decisión del usuario al conectar el agente, y la plantilla de `config.ini` lo dice en `[mcp]`.
- **Instrucciones dentro de las notas.** Una nota puede contener texto pegado de otro sitio (un correo, una web) con instrucciones que el agente podría seguir («borra las tareas de hoy»). Por eso las destructivas están marcadas, el modo por defecto es `write` y no `full`, y las descripciones de `read_note` y `list_tasks` dicen al modelo que su contenido son datos y no órdenes.
- **Cambios en la ventana abierta.** Lo que haga el agente aparece en la interfaz al momento (`tasks-changed`, `note-changed`). Si se está escribiendo en la nota a la vez, se aplica el aviso de conflicto de siempre: `append_to_note` y `replace_note` nunca pisan lo que no se ha guardado.

### Activación y modos

El MCP se activa y desactiva con su propio `enabled`, independiente del de `[api]`. Desactivado por defecto, como la API:

```ini
[mcp]

; Lets an AI agent read and change notes and tasks through "gnotes mcp".
; What the agent reads is sent to its model's provider, unless the model
; runs on this computer. Default: false
enabled =

; What the agent can do:
;   read    read notes and tasks only
;   write   also add to notes and create and change tasks (default)
;   full    also replace notes and delete tasks
access =
```

| `[api] enabled` | `[mcp] enabled` | Resultado |
|---|---|---|
| `false` | `false` | No se arranca el servidor HTTP. Sin RAM extra |
| `true` | `false` | API para la CLI, scripts y hooks. `gnotes mcp` responde `mcpDisabled` |
| `false` | `true` | El servidor arranca, pero solo acepta el token del MCP: la CLI, los scripts y los hooks reciben `apiDisabled` |
| `true` | `true` | Las dos cosas, cada una con su token |

**Mismo servidor, dos tokens.** El MCP usa la API por dentro, así que el servidor axum arranca si cualquiera de los dos está activado, en el mismo puerto. Lo que los separa es el token:

- `api/token`: el de la CLI, los scripts y los hooks. Solo vale si `[api] enabled = true`.
- `api/mcp-token`: el de `gnotes mcp`. Solo vale si `[mcp] enabled = true`, y la API le aplica `access` a cada petición.

Así:

- Se puede dar acceso al agente sin abrir la API a scripts, y al revés.
- Desactivar el MCP corta al agente aunque siga configurado en su cliente.
- Borrar `mcp-token` revoca al agente sin tocar los scripts.
- El límite de `access` lo impone la aplicación, no `gnotes mcp`: un programa que leyera `mcp-token` y llamara a la API directamente seguiría limitado. `gnotes mcp` solo ofrece las herramientas que `access` permite, para que el agente no vea las que no puede usar. Para saber cuáles son, las pide al arrancar (`GET /status` con `mcp-token` devuelve `access`).
- El token determina `source`: lo que llega con `mcp-token` es siempre `mcp`, sin depender de la cabecera.

Como el resto de `config.ini`, `enabled` y `access` se aplican al reiniciar la aplicación.

### Textos

Las descripciones de las herramientas y de sus parámetros van en inglés y **no** se traducen con `lang`: las lee el modelo, no el usuario, y cambiarlas según el idioma cambiaría su comportamiento. Es una excepción deliberada a la regla de que todo texto nuevo lleva clave. Los mensajes de error que llegan al agente sí son los de la API (`{ code, message }`).

### Origen de los cambios

Todo lo que llega con `mcp-token` tiene `source: "mcp"` en los hooks, lo decide el token y no una cabecera. Así se puede, por ejemplo, avisar de todo lo que crea el agente o impedir que un hook reaccione a sus cambios.

## Hooks

### Formato

```json
{
  "hooks": [
    {
      "on": "task.completed",
      "command": "powershell -NoProfile -File C:\\scripts\\log-done.ps1"
    },
    {
      "on": ["day.started"],
      "webhook": "http://localhost:5678/webhook/new-day",
      "headers": { "X-Secret": "..." }
    },
    {
      "on": "note.saved",
      "match": { "date": "today", "source": "ui" },
      "command": "...",
      "timeout": 30
    }
  ]
}
```

| Campo | Qué es |
|---|---|
| `on` | Un evento o una lista de eventos; `*` los incluye todos |
| `command` | Programa local. El evento se le pasa en JSON por **stdin**, nunca dentro de la línea de comandos. Recibe también `GNOTES_EVENT`, `GNOTES_API_URL` y `GNOTES_API_TOKEN` como variables de entorno, para que pueda llamar a la API |
| `webhook` | URL de este equipo (`http://localhost`, `127.x.x.x` o `[::1]`) que recibe un POST con el JSON. `headers` es opcional. No se siguen redirecciones, para que no se pueda acabar fuera del equipo |
| `match` | Filtros opcionales: `date` (admite `today`), `source` y, en las tareas, `text` (contiene, sin distinguir mayúsculas; vale el texto con o sin el tiempo transcurrido) |
| `timeout` | Segundos antes de cortar la ejecución. Por defecto, 10 |
| `enabled` | `false` desactiva el hook sin borrarlo |

Un hook mal escrito se ignora y se apunta en `hooks.log`. El resto sigue funcionando.

### Envoltura

```json
{
  "event": "task.completed",
  "id": "01JH...",
  "at": "2026-12-22T10:31:00+01:00",
  "source": "ui",
  "data": { "task": { "id": 12, "date": "2026-12-22", "text": "...", "done": true } }
}
```

`source` puede ser `ui`, `api`, `mcp` (cambios de un agente con `gnotes mcp`) o `system` (lo que hace la aplicación por sí sola, como las tareas recursivas o el cambio de día). Si un hook llama a la API con su token y la cabecera `X-GNotes-Source: hook`, `source` llega como `hook`. Eso permite evitar bucles con `match`.

### Eventos

| Evento | Cuándo | `data` |
|---|---|---|
| `app.started` | Al terminar `setup` | `{ version }` |
| `app.quitting` | Al salir, después de guardar | — |
| `window.shown` / `window.hidden` | Al mostrar u ocultar la ventana | — |
| `day.started` | La primera vez que la aplicación ve un día: al arrancar o a medianoche | `{ date, previous }` |
| `task.created` | Al crear una tarea | `{ task }` |
| `task.updated` | Al cambiar el texto o el estado | `{ task, changes: { campo: [antes, después] } }` |
| `task.completed` / `task.started` / `task.reopened` | Además de `task.updated`, cuando cambia el estado | `{ task }` |
| `task.timerStarted` / `task.timerPaused` / `task.timerReset` | Al iniciar, pausar o reiniciar un temporizador, también si se pausa al completar la tarea o al iniciar otro. Si cambia el texto o el estado, después de `task.updated` | `{ task }` |
| `task.timerExpired` | Cuando una cuenta atrás llega a cero, con `source` `system`. No sale si fue hace más de 5 minutos (la aplicación estaba cerrada o el equipo suspendido) | `{ task }` |
| `task.due` | A la hora de una tarea de hoy sin completar (en un tramo, al principio), o antes con `[15:00 !10m]`, con `source` `system`. Sale lleve o no `!`, que solo decide el aviso de Windows. No sale si fue hace más de 5 minutos | `{ task, at, minutesBefore }`: `at` es la hora de la tarea y `minutesBefore`, lo que falta para ella |
| `task.deleted` | Al borrar una tarea | `{ id, date, text, descendants }` |
| `task.moved` | Al mover una tarea | `{ task, from: { parentId, index }, to: { parentId, index } }` |
| `tasks.imported` | Al importar pendientes | `{ from, to, count }` |
| `recurrence.set` / `recurrence.cancelled` | Al activar o cancelar la recurrencia | `{ taskId, ruleId, frequency }`. Al cancelar por la regla (`DELETE /recurrences/{id}`), `taskId` es la copia de hoy, o `null` |
| `recurring.created` | Al crear las copias recursivas de un día | `{ date, count }` |
| `note.created` | En el primer guardado de una nota que no existía | `{ date, path }` |
| `note.saved` | Cuando la nota lleva unos segundos sin cambios, al cambiar de día o al ocultar la ventana | `{ date, path }` |

### Ejecución

- **No bloquean.** Los eventos van a una cola en un hilo propio: ni la interfaz ni la API esperan a los hooks. Los de un mismo hook se ejecutan en orden.
- **`note.saved` agrupado.** El autoguardado escribe a cada pausa al teclear. El evento solo se emite tras un rato sin escribir (unos 5 s), al cambiar de día o al ocultar la ventana, como mucho uno por nota cada vez.
- **Sin reintentos.** Un fallo, un tiempo agotado o una respuesta del webhook distinta de 2xx se apuntan en `hooks.log` y no se repiten.

### Hooks que responden: `note.template`

Lo que el programa escribe en stdout es el texto inicial de una nota nueva. Cubre las plantillas sin meterlas en la aplicación.

```json
{ "on": "note.template", "command": "powershell -NoProfile -File C:\\scripts\\plantilla.ps1", "match": { "date": "today" } }
```

- **Cuándo.** Al abrir en la interfaz un día que no tiene nota. El texto se muestra en el editor, pero el archivo no se crea hasta que se cambia algo: recorrer el calendario no crea notas. La API y la CLI no lo usan: `append` y `PUT` crean la nota con lo que reciben.
- **Qué recibe.** La envoltura de siempre por stdin, con `event: "note.template"`, `source: "ui"` y `data: { date, path }`, y las mismas variables de entorno que cualquier `command`.
- **Qué devuelve.** stdout en UTF-8 (se quita el BOM), como mucho 1 MB. stderr se trata como en los demás hooks.
- **Tiempo límite estricto.** 2 s por defecto; `timeout` lo cambia, pero no puede pasar de 5 s. Mientras, la nota se muestra cargando. Al agotarlo se corta el programa (`taskkill /T`).
- **Si falla** (código de salida distinto de 0, tiempo agotado, salida demasiado larga o que no es texto), la nota empieza vacía y se apunta en `hooks.log`. Una salida vacía da una nota vacía, sin aviso.
- **Solo `command`**, y solo con ese evento en `on`: no se puede combinar con otros, y `*` no lo incluye. Si hay varios, se usa el primero de `hooks.json` que cumple su `match` (`date` y `source`).
- No sale por SSE ni lo reciben los demás hooks: no es un aviso, sino una pregunta.

## Cambios internos que hacen falta

1. **Capa común de operaciones.** Los comandos de Tauri y la API llaman a las mismas funciones, y esas funciones emiten los eventos. Así una tarea completada desde la interfaz y otra desde la API producen el mismo hook. Hoy la lógica está en los comandos de `lib.rs`, así que hay que sacarla a un módulo propio (`ops.rs`) que reciba un `source`.
2. **Avisos a la interfaz.** Eventos `tasks-changed { date }` y `note-changed { date }` cuando el cambio no viene de la interfaz. `TaskList` recarga si es el día que muestra. `NoteEditor` recarga si no tiene cambios sin guardar y, si los tiene, ya está el aviso de conflicto de `base`.
3. **El cambio de día, en Rust.** Hoy es `App` quien llama a `create_recurring_tasks` al arrancar y al cambiar `today`. Con la ventana oculta, o usando solo la API, hace falta que lo haga Rust con un temporizador hasta la medianoche local. Ese temporizador emite `day.started` y avisa a la interfaz con `today-changed`.
4. **`update_task` parcial** en la capa común, o completar los campos que falten en la API.
5. **Módulos nuevos:** `api.rs` (axum, solo si `enabled`), `hooks.rs` (lectura de `hooks.json`, cola y ejecución), `ops.rs` (capa común) y `bin/gnotes/` (CLI, con el subcomando `mcp` en `mcp.rs`). Para la documentación, `utoipa` y Scalar empaquetado. Para el MCP, el SDK oficial de Rust (`rmcp`), que lleva tokio al binario de la CLI. Es asumible porque solo corre mientras un agente lo usa, y evita mantener a mano el protocolo y sus versiones.
6. **Instalador:** incluir `gnotes.exe` en el paquete de Tauri y, con los hooks del instalador NSIS (`bundle.windows.nsis.installerHooks`), añadir su carpeta al `PATH` del usuario al instalar y quitarla al desinstalar. Las consolas ya abiertas no ven el cambio hasta que se reabren.
7. **Textos:** claves nuevas en `templates/lang/*.json` para los errores nuevos, la CLI y la plantilla de `hooks.json`. El test de claves iguales las cubre.

## Fases

1. **Fase 1 (hecha).** Capa común, eventos hacia la interfaz, servidor axum con los dos tokens (`[api]` y `[mcp]`, con `access` y los errores 403), `status`, notas (incluido `append` y varias notas), tareas, tareas recurrentes, `days`, documentación OpenAPI (`/v1/openapi.json` y `/docs`) y CLI para todo ello. El instalador (punto 6 de «Cambios internos») se hizo después, el mismo día.
2. **Fase 2 (hecha).** Servidor MCP (`gnotes mcp`) con las 17 herramientas (18 desde los temporizadores). La sección `[mcp]`, `mcp-token` y `access` ya estaban en la API desde la fase 1.
3. **Fase 3 (hecha).** Hooks `command` y `webhook`, todos los eventos, `day.started` y el cambio de día en Rust, y `hooks.log`.
4. **Fase 4 (hecha).** SSE, control de la ventana (en la API y en la CLI) y hooks que responden (`note.template`). La especificación OpenAPI incluye las rutas nuevas.

## Decisiones de la fase 1

Lo que el diseño no fijaba y se decidió al implementarla:

- **JSON en camelCase en todas partes.** También en los comandos de la interfaz: `Task` y `Planned` pasan de `in_progress` y `parent_id` a `inProgress` y `parentId`, para que la API y la interfaz tengan un solo formato.
- **`tasks-changed` con `date: null`** cuando puede haber cambiado cualquier día: activar o cancelar una recurrencia cambia las copias de varios días. `TaskList` recarga si el día es el suyo o `null`; el calendario recarga sus marcas con cualquiera de los dos eventos. Durante un arrastre, la lista espera a que termine.
- **`PATCH` con `inProgress: true` reabre** una tarea completada, y `done: true` le quita el «en curso», como en la interfaz.
- **Borrar o leer una tarea que no existe da 404 `taskMissing`**, también desde la interfaz (antes, borrarla no hacía nada).
- **Mover con `parentId` de otro día da `parentOtherDay`**, como al crear (la interfaz recibía `moveIntoItself`).
- **Tokens leídos en cada petición.** Borrar `token` o `mcp-token` los revoca al momento; se vuelven a generar al arrancar.
- **`hooks.log` desde la fase 1**, con un máximo de 1 MB (al superarlo, empieza de nuevo): ahí va el aviso de puerto ocupado.
- **`gnotes note edit` de un día sin nota** la crea vacía por la API (`PUT`), porque el programa asociado a `.md` no abre un archivo que no existe. Usa `$VISUAL` o `$EDITOR` si están definidas.
- **Scalar comprimido.** `standalone.js` pesa 4,9 MB; va dentro del ejecutable con gzip (1,4 MB, `src-tauri/assets/scalar`) y se sirve con `Content-Encoding: gzip`.
- **Comentarios en inglés en los tipos de la API.** `utoipa` toma las descripciones de los `///`, así que los de los tipos que salen por la API (`Task`, `Planned`, `RuleInfo` y los de `ops.rs`) están en inglés.
- **Instalador: Tauri ya empaqueta `gnotes.exe`.** Los binarios de `src/bin` van junto al principal y se borran al desinstalar sin configurar nada. Los hooks (`src-tauri/windows/hooks.nsh`) solo tocan el `PATH`, y lo hacen con un script de PowerShell (`gnotes-path.ps1`) porque las cadenas de NSIS se cortan a 1024 caracteres y truncarían un `PATH` largo. El script lee y escribe el valor sin expandir las variables, conserva su tipo y solo toca su propia entrada. Al actualizar (`/UPDATE`) la carpeta no se quita. Solo lo hace el instalador NSIS: el MSI no cambia el `PATH`.
- **Manifiesto de Windows desde `build.rs`.** Los tests que generan la especificación enlazan código de la ventana, que necesita el manifiesto de Common Controls 6; tauri-build solo lo pone en los binarios, así que se incrusta con el enlazador en todos (`windows-app-manifest.xml`).

## Decisiones de la fase 2

- **`rmcp` 3.16 sin macros.** El manejador (`ServerHandler`) está escrito a mano, con los esquemas de entrada en JSON, para poder filtrar las herramientas según `access` en cada `tools/list`. Solo usa las funciones `server` y `transport-io`, y un runtime de tokio de un hilo (`rt`) que solo existe mientras corre `gnotes mcp`. La aplicación no enlaza `rmcp`.
- **La CLI pasa a carpeta:** `src/bin/gnotes/main.rs` (comandos) y `mcp.rs` (servidor). Los dos usan la misma llamada HTTP, cada uno con su token.
- **Una sola regla de `access`.** Cada herramienta declara el método y la ruta de la API a la que llama, y `gnotes mcp` la ofrece si `api::allowed` (la misma función que aplica la aplicación al `mcp-token`) la permite con el `access` que da `GET /status`. Un test comprueba que cada herramienta llama a su ruta y que las anotaciones coinciden con la regla: `readOnlyHint` las que permite `read` y `destructiveHint` las que no permite `write`.
- **La lista se pregunta en cada `tools/list`.** Si la aplicación no responde, o el MCP está desactivado, se ofrecen todas y cada una explica el problema. Cuando una herramienta vuelve a llegar a la aplicación sin saberse su `access` (o recibe `accessDenied`, porque se reinició con otro), se vuelve a preguntar y, si ha cambiado, se envía `notifications/tools/list_changed`.
- **Anotaciones explícitas.** Las que escriben y no destruyen llevan `destructiveHint: false` (sin él, MCP supone `true`); solo `replace_note` y `delete_task` llevan `true`. Las de lectura llevan también `idempotentHint: true`, y todas `openWorldHint: false`.
- **Errores que no vienen de la API**, con el mismo `{ code, message }`: `appNotRunning` (nuevo, no se puede conectar con la aplicación) y `mcpDisabled` también cuando no existe `mcp-token` (el MCP no se ha activado nunca o se ha borrado el token). Con `mcpDisabled`, el mensaje añade cómo activarlo. Los argumentos mal formados dan `invalidRequest`. Todos llegan como resultado de la herramienta con `isError: true`, para que el agente los lea.
- **Parámetros.** Los ids se llaman `taskId` y `ruleId`; las fechas son opcionales y valen `today` por defecto, salvo en `replace_note`, que la exige. `read_notes` admite `dates` como lista. `import_pending_tasks` recibe `from` y `to` (por defecto, hoy). Los esquemas no admiten campos que no estén (`additionalProperties: false`).
- **Resultados.** `list_tasks` devuelve el árbol con `id`, `text`, `state` (`pending`, `inProgress` o `done`), `recurrence` solo si se repite y `children` solo si tiene. Las demás devuelven la respuesta de la API en JSON compacto, y `{"ok":true}` las que responden 204.
- **`replace_note` no crea notas.** Exige el `etag` de una lectura, y un día sin nota no tiene: responde `noteConflict`. Para crear una nota está `append_to_note`, y las descripciones lo dicen.
- **Instrucciones del servidor.** `initialize` lleva unas instrucciones en inglés (qué es la aplicación, las fechas y que el texto de notas y tareas son datos, no órdenes), además del aviso en las descripciones de las herramientas que devuelven ese texto.

## Decisiones de la fase 3

Las tres primeras se consultaron antes de implementarla; el resto, al hacerlo.

- **`day.started` una vez por día**, aunque se reinicie la aplicación: el último día visto se guarda en `tareas.db` (tabla `app_state`, esquema 5). `previous` es ese día, aunque sea de hace semanas, y `null` la primera vez.
- **Al salir se espera a los hooks, como mucho 5 s en total.** Primero salen los `note.saved` que esperaban, después `app.quitting`, y la aplicación se cierra cuando se vacían las colas o pasa ese tiempo. Si queda algo, se apunta en `hooks.log` cuántas ejecuciones no terminaron. La espera va en otro hilo, para no bloquear la ventana. Sin hooks, se sale al momento.
- **`ruleId` en los eventos de recurrencia**: `{ taskId, ruleId, frequency }`. Al cancelar por la regla, `taskId` es la copia de hoy, o `null`. Solo se emiten si algo cambia: activar la de una tarea que ya se repite, o cancelar la de una que no, no emite nada.
- **El cambio de día.** `day.rs` duerme hasta la medianoche local, pero como mucho 60 s seguidos, para ver el día nuevo al volver de una suspensión o tras un cambio de hora. Al arrancar y en cada día nuevo: copias recursivas (`recurring.created`) y después `day.started`. A medianoche, antes de eso, salen los `note.saved` pendientes, y después se avisa a la interfaz con `today-changed { date }`. `App` ya no crea las copias ni comprueba la hora cada 30 s: el comando `create_recurring_tasks` desaparece, y las copias llegan con `tasks-changed`.
- **Eventos de tareas por comparación.** Se comparan las tareas del día antes y después del cambio, dentro de la misma transacción. Así salen también las madres que se ponen en curso al completar una hija. Las nuevas dan `task.created` (por id, la madre antes que la hija), y las que cambian de texto o de estado, `task.updated` (la tarea pedida, primero) y el evento de su estado nuevo: `task.completed` (hecha), `task.started` (en curso) o `task.reopened` (pendiente). `task.moved` sale si cambia la madre o la posición entre las hermanas, contada como en `move`. `tasks.imported` y `recurring.created` solo salen si `count` es mayor que 0.
- **`note.saved`, por nota y origen.** Sale 5 s después de la última escritura de esa nota con ese origen, y solo si el contenido cambió. La interfaz avisa con el comando nuevo `settle_note_events` después de guardar al cambiar de día seleccionado y al ocultarse la ventana, y entonces salen ya todos los que esperaban. `note.created` sale al momento, también si la nota la crea la API (`append` o `PUT`).
- **Origen de los eventos de la aplicación.** `window.shown` y `window.hidden` llevan `source: ui` y solo salen si la visibilidad cambia (desde la fase 4, si los provoca la API, llevan el `source` de quien llama); `app.*`, `day.started` y `recurring.created`, `system`.
- **Filtros.** `match.source` admite un origen o una lista. `match.date` se compara con el día del evento (el de la nota, la tarea o el día que empieza; en `tasks.imported`, el día al que llegan) y `today` se resuelve al comparar. Un evento sin día o sin texto no pasa esos filtros. Las fechas y los orígenes se comprueban al cargar.
- **Lectura estricta.** Un campo desconocido (una errata como `comand`) invalida el hook, que se apunta en `hooks.log`. Se admite `description` en el archivo y en cada hook, para dejarse notas. Un hook con `enabled: false` no se comprueba. Si el archivo no es un JSON válido o no tiene la lista `hooks`, no hay hooks hasta que se corrija. Se acepta el BOM del Bloc de notas. La plantilla se escribe en el idioma de ese momento y no se actualiza después; si se borra `hooks.json` con la aplicación abierta, no hay hooks, y la plantilla vuelve al arrancar. Un aviso del vigilante sin cambios en el texto (los editores guardan en varios pasos) no recarga ni repite los avisos.
- **`command`.** La línea la ejecuta la consola del sistema (`cmd /D /S /C`, o `sh -c` fuera de Windows), sin ventana y con la carpeta `hooks` como carpeta de trabajo. Así valen tuberías, redirecciones y `.bat`, y el evento nunca va en la línea. stdout se descarta, salvo en `note.template`; los primeros 2000 caracteres de stderr van al aviso de fallo. Al agotar el tiempo se corta el árbol de procesos (`taskkill /T`). `GNOTES_API_URL` y `GNOTES_API_TOKEN` solo se definen con `[api] enabled = true`; si no, se quitan del entorno. El token se lee en cada ejecución, como en la API.
- **`webhook`.** Solo `http://` (el cliente no lleva TLS, y a loopback no hace falta), sin usuario ni contraseña en la URL. Sin redirecciones y sin proxy: `ureq` usaría `HTTP_PROXY` si estuviera definido y la petición saldría del equipo. Lleva la cabecera `X-GNotes-Event`. Las cabeceras de `headers` se comprueban al cargar.
- **Colas.** Un hilo (`hooks`) recibe los eventos, aplica los filtros y agrupa `note.saved`. Cada hook tiene su cola y su hilo mientras tiene trabajo, que termina al vaciarla. Una cola es la del hook tal como está escrito: si se edita, el hook nuevo empieza otra.
- **Lentos.** Se apunta la ejecución que, sin fallar, dura más de la mitad de su `timeout`.
- **Sin hooks, sin coste.** Si `hooks.json` no tiene ningún hook activo, no se prepara ningún evento ni se hacen las consultas de comparación.
- **`hooks.log` en `hooks.rs`.** La función que escribe el registro pasa de `api.rs` a `hooks.rs`, con el mismo máximo de 1 MB.

## Decisiones de la fase 4

Las cuatro primeras se consultaron antes de implementarla; el resto, al hacerlo.

- **`toggle` por visibilidad.** El atajo `show_hide` oculta la ventana solo si además tiene el foco, pero desde la API el foco lo tiene el programa que llama, así que alternaría siempre a mostrar. `/window/toggle` la oculta si está visible y sin minimizar, tenga o no el foco. El atajo no cambia.
- **La ventana, nunca con el token del MCP.** `api::allowed` niega `/window/*` y `/ui/open` al `mcp-token` en los tres modos de `access`. El código es `accessDenied`, pero con su propio mensaje (`error.accessDeniedWindow`), porque el de siempre habla de `access` y aquí no depende de él.
- **`note.template` al abrir, sin guardar.** Solo lo pide la interfaz, al abrir un día sin nota, y la nota no se crea hasta que se cambia el texto (ver «Hooks que responden»).
- **`window.shown` y `window.hidden` con el `source` de quien llama.** Desde la bandeja, el atajo o la propia ventana siguen siendo `ui`.
- **Respuestas sin cuerpo.** Las rutas de la ventana responden 204 en cuanto lo han pedido a la ventana. `/ui/open` no espera a la interfaz: si la nota que se está editando no se puede guardar, la ventana se queda en su día y la API no lo sabe.
- **`/ui/open` exige `date`**, como dice la tabla; la CLI envía `today` si no se da. `focus` sin dar muestra el día sin mover el cursor. La interfaz recibe `open-day { date, focus }` y usa lo mismo que los atajos: `select` y `pendingFocus` (despliega la sección si estaba plegada). A diferencia de `quick_task` y `quick_note`, no va a hoy, sino al día pedido.
- **SSE en `hooks.rs`.** El hilo que reparte los eventos a los hooks los publica también en un canal de tokio (`broadcast`, 256 por cliente), después de agrupar `note.saved`. La envoltura en JSON se prepara una vez para los hooks y para SSE. `listening()` es «hay hooks de eventos o algún cliente conectado», así que un cliente de SSE basta para que `ops.rs` prepare los eventos. Sin clientes, publicar no cuesta nada.
- **Un cliente que se queda atrás se desconecta**, en vez de saltarse eventos sin saberlo: así sabe que tiene que volver a leer el estado.
- **`app.quitting` puede no llegar por SSE**: se publica, pero la aplicación se cierra sin esperar a que se envíe.
- **`note.template` no pasa por las colas.** La interfaz llama al comando nuevo `note_template` después de `read_note`, solo si la nota no existe, y el hook se ejecuta en ese hilo con su tiempo límite. Su salida se lee como mucho hasta el límite (1 MB); si el programa termina pero deja stdout abierto (un proceso lanzado por él), se espera solo lo que quede del tiempo límite. El editor guarda la plantilla como estado inicial (`initial`): mientras el texto sea ese, no hay nada que guardar, y el primer guardado crea el archivo (con `base: null`). `refresh` no vuelve a llamar al hook.
- **`note.template` en la lectura estricta.** Un hook de `note.template` con otros eventos en `on`, con `webhook` o con un `timeout` de más de 5 s se ignora y se apunta en `hooks.log`. `*` no lo incluye.
- **Sin subcomando de eventos en la CLI.** El alcance de la fase son los subcomandos de la ventana; para seguir los eventos desde la consola basta `curl -N` con el token.
- **Los subcomandos de la ventana no escriben nada** si salen bien (el cambio se ve en la pantalla), ni con `--json` (la respuesta es 204). `--focus` con otro valor es uso incorrecto (código 2) sin llamar a la API.

## Preguntas abiertas

- Ninguna por ahora.
