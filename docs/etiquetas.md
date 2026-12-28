# Etiquetas en las tareas

> **Estado: las 4 fases, implementadas** (2026-12-23, sobre la 0.5.0): hora, tramo, prioridad y enlaces; temporizadores; avisos; categorías y personas. Lo que se decidió al implementar cada una está en «Decisiones de la fase N», como en [`api.md`](api.md).

Objetivo: escribir información adicional dentro del texto de una tarea, para que la aplicación la muestre aparte y, en algunos casos, haga algo con ella. `Reunión con cliente [15:00-16:00]` se resalta al acercarse la hora, y `Revisar informe [30m]` tiene una cuenta atrás de 30 minutos, que deja apuntado en el texto el tiempo dedicado: `[30m>12m3s]`.

## Resumen

| Se escribe | Qué es | Qué hace | Fase |
|---|---|---|---|
| `[15:00]` | Hora límite | Se resalta cuando se acerca y cuando ha pasado | 1 |
| `[15:00-16:00]` | Tramo | Además, se marca mientras dura | 1 |
| `[!]`, `[!!]` | Prioridad alta, urgente | Marca visible | 1 |
| `https://…` | Enlace | Se muestra corto y se abre con un clic | 1 |
| `[30m]`, `[2h]`, `[1h30m]` | Cuenta atrás | **Temporizador** que baja, sigue en negativo al pasar de cero y suma al total pendiente del día | 2 |
| `[>]` | Cronómetro | **Temporizador** que empieza en 0 y sube, para medir el tiempo de una tarea | 2 |
| `[30m>12m3s]`, `[>12m3s]` | Tiempo transcurrido | Lo escribe la aplicación al pausar, al llegar a cero y al completar | 2 |
| `[30m!]` | Cuenta atrás con aviso | **Aviso** de Windows al llegar a cero | 3 |
| `[15:00!]`, `[15:00 !10m]` | Hora con aviso | **Aviso** de Windows a la hora, o 10 minutos antes | 3 |
| `#trabajo` | Categoría | Color, y **filtro** de la lista al pulsarla | 4 |
| `[@Ana]` | Persona | Se ve como `@Ana` en su sitio de la frase, y **filtra** al pulsarla | 4 |

Se pueden combinar: `Reunión con cliente [15:00-16:00] [!] https://meet.google.com/abc`.

## Decisiones

**Aprobadas por el usuario** (2026-12-23):

- Las etiquetas forman parte del texto. Al editar se ve el texto tal cual.
- La hora no reordena la lista: el orden sigue siendo el que se pone a mano.
- Al importar pendientes a otro día, la hora se conserva en el texto.
- Primero solo resaltado. Los avisos de Windows llegan después, y **solo los da una etiqueta con `!`**.
- Una duración añade una cuenta atrás. Al pasar de cero sigue en negativo.
- El tiempo transcurrido queda escrito en la etiqueta (`[30m>12m3s]`) cuando ocurre algo: al pausar, al llegar a cero o al completar la tarea.
- El temporizador se puede reiniciar al tiempo original.
- Otra etiqueta crea un cronómetro, que empieza en 0 y avanza.
- Solo un temporizador en marcha a la vez, sea cuenta atrás o cronómetro: iniciar uno pausa el otro.
- Sigue contando con la aplicación cerrada o el equipo suspendido: cuenta tiempo real.
- Llegar a cero no completa la tarea.
- El aviso de Windows no lleva el texto de la tarea si «Ocultar al compartir pantalla» está activado.
- De la fase 4:
  - La persona se queda en su sitio de la frase, y también en el título: `Llamar a [@Ana]` es «Llamar a @Ana».
  - Una tarea puede tener varias personas.
  - Pulsar una persona filtra, igual que una categoría.
  - El filtro muestra las tareas que coinciden, sus antecesoras y sus subtareas.
  - Al añadir una tarea con un filtro puesto, se le añade la categoría o la persona si sin ella no se vería.
  - `#trabajo/cliente` es una categoría, con ese nombre completo y sin jerarquía.

**Tomadas en este diseño:**

- **El texto es la única fuente.** La hora, la prioridad, la duración y el tiempo transcurrido se deducen de `text` al leer. Por eso funcionan sin cambios al crear tareas desde la CLI, la API o el MCP. En la base de datos solo se guarda lo que no está en el texto: desde cuándo corre el temporizador.
- **Un solo analizador, en Rust** (`tags.rs`), que también escribe el tiempo transcurrido. La interfaz recibe el resultado ya hecho y no analiza corchetes. Con otro en TypeScript habría que mantener dos gramáticas iguales.
- **Lo que no se reconoce se queda como texto.** `[borrador]` o `[25:00]` no son errores: se ven como se escribieron.
- **El cronómetro se escribe `[>]`.** En todas las etiquetas de tiempo, lo que va detrás de `>` es lo transcurrido: `[30m>12m3s]` es «12 m 3 s de 30 m» y `[>12m3s]`, «12 m 3 s» sin objetivo.
- **El tiempo transcurrido no cuenta para comparar textos.** `Informe [30m]` e `Informe [30m>12m3s]` son la misma tarea (ver «Texto de comparación»).
- **No hay un interruptor general de avisos.** El `!` ya es la forma de pedirlos, uno a uno, y Windows permite silenciar los de una aplicación.

## Gramática

Reglas generales:

- Una etiqueta entre corchetes solo cuenta si está **suelta**: delante tiene el principio del texto, un espacio u otra etiqueta; detrás, el final, un espacio u otra etiqueta. Así `lista[30m]` y `[30m](https://…)` siguen siendo texto.
- Pueden ir en cualquier parte del texto y en cualquier orden. No distinguen mayúsculas (`[30M]` = `[30m]`) y admiten espacios junto a los corchetes (`[ 15:00 ]`).
- **Una de cada tipo**, salvo las personas y las categorías, que pueden ser varias. Si hay dos del mismo tipo, vale la primera y la otra se queda como texto, para que se vea que no cuenta. La cuenta atrás y el cronómetro son del mismo tipo: una tarea tiene un solo temporizador.
- Lo que corresponde a una fase posterior es texto hasta que esa fase se implementa.
- La sintaxis no depende del idioma. Lo que se muestra, sí.

| Tipo | Formato | Límites |
|---|---|---|
| Hora | `[H:MM]` o `[HH:MM]` | 24 horas siempre, de `0:00` a `23:59`. Se muestra según el formato del reloj (12 o 24 h) |
| Tramo | `[H:MM-H:MM]`, con `-` o `–` y espacios opcionales | El final tiene que ser posterior al principio. No cruza la medianoche: si no cumple, es texto |
| Prioridad | `[!]` o `[!!]` | — |
| *tiempo* (parte de las siguientes) | Uno o más de `<n>h`, `<n>m` y `<n>s`, en ese orden y sin espacios: `90m`, `1h30m`, `12m3s` | La primera unidad puede pasar de 59; las siguientes, no |
| Cuenta atrás (fase 2) | `[<tiempo>]` o `[<tiempo>><transcurrido>]` | La duración, de 1 segundo a 24 horas; el transcurrido, menos de 100 horas |
| Cronómetro (fase 2) | `[>]` o `[><transcurrido>]` | El transcurrido, menos de 100 horas |
| Aviso de la cuenta atrás (fase 3) | `!` tras la duración: `[30m!]`, `[30m!>12m3s]` | También se acepta al final (`[30m>12m3s!]`) y con un espacio delante. El cronómetro no lo admite: `[>!]` es texto |
| Aviso de la hora (fase 3) | `!` tras la hora o el tramo, con antelación opcional: `[15:00!]`, `[15:00 !10m]` | Antelación de hasta 24 horas |
| Persona (fase 4) | `[@nombre]` | De 1 a 40 caracteres, con alguna letra o cifra y sin corchetes ni enlaces; admite espacios. Puede haber varias. Detrás admite también puntuación: `[@Ana],` |
| Enlace | `http://` o `https://` hasta el siguiente espacio | Se quita la puntuación final (`.,;:!?` y un `)` sin su `(`). Puede haber varios |
| Categoría (fase 4) | `#nombre`, tras un espacio o al principio | Empieza por letra (cualquier alfabeto) y sigue con letras, cifras, `-`, `_` o `/`, sin acabar en `/`. Detrás solo puede ir un espacio, el final o puntuación (`.,;:!?…)`). `#12`, `(#login)` y `#c++` son texto. Puede haber varias |

Un `[` o un `#` dentro de un enlace no abre ninguna etiqueta: los enlaces se reconocen primero. Un `#` dentro de una etiqueta entre corchetes tampoco: `[@Ana #jefa]` es solo una persona.

### Título

El **título** es el texto sin las etiquetas entre corchetes reconocidas, con los espacios sobrantes quitados. Los enlaces, las categorías y las personas **se quedan en el título**, porque suelen formar parte de la frase («arreglar #login», «responder a https://…», «llamar a @Ana»), y se decoran en su sitio. Las personas pierden los corchetes.

| Texto | Título | Etiquetas |
|---|---|---|
| `Reunión [15:00-16:00] con Ana [!]` | `Reunión con Ana` | tramo, prioridad 1 |
| `[30m]` | *(vacío)* | cuenta atrás de 30 min |
| `Informe [30m>12m3s]` | `Informe` | cuenta atrás de 30 min, 12 min 3 s transcurridos |
| `Llamada [>]` | `Llamada` | cronómetro a cero |
| `Leer [borrador] [10:00] [11:00]` | `Leer [borrador] [11:00]` | hora 10:00 |
| `Ver https://a.com/x.` | `Ver https://a.com/x.` | enlace `https://a.com/x` |
| `Cena [23:00-01:00]` | `Cena [23:00-01:00]` | ninguna |
| `Llamar a [@Ana] [15:00] #ventas` | `Llamar a @Ana #ventas` | persona, hora, categoría |

Una tarea puede ser solo etiquetas. Los textos accesibles («Completar: …») usan siempre `text`, no el título, para no quedarse vacíos.

### Tiempo transcurrido

Al escribirlo, la aplicación cambia **solo esa etiqueta** y deja el resto del texto como estaba. Lo escribe siempre igual: `[30m>12m3s]` o, con aviso, `[30m!>12m3s]`; sin unidades a cero (`1h5s`), sin decimales y sin `>` si no hay nada transcurrido (`[30m]`, `[>]`). La duración se conserva como la puso el usuario (`[90m]` no pasa a `[1h30m]`).

El usuario puede cambiarlo o borrarlo a mano, como cualquier texto: `[30m>10m]` deja 10 minutos transcurridos, y quitar `>10m` equivale a reiniciar.

### Texto de comparación

`tags::identity(text)` es el texto **sin el tiempo transcurrido** (`Informe [30m>12m3s]` → `Informe [30m]`, `Llamada [>5m]` → `Llamada [>]`). Lo demás no cambia: ni la hora, ni la duración, ni `!`. Sin esto, pausar un temporizador daría una tarea «distinta» para todo lo que hoy compara textos. Se usa en:

- `tasks::same_text`, en los dos lados de la comparación. Por ahí pasan los duplicados, `parentText`, la importación, la creación de copias recursivas y la vista previa.
- El texto de las reglas recursivas: `create_rule` y la actualización de `recurrences` en `update_in` guardan el texto de comparación, para que cada copia nueva empiece de cero.

## Qué hace cada etiqueta

### Hora y tramo

El estado se calcula en la interfaz, al minuto, y **solo en las tareas de hoy sin completar**. En otros días y en las completadas, la hora se ve en tono neutro.

| Estado | Con `[15:00]` | Con `[15:00-16:00]` |
|---|---|---|
| `later` | Faltan más de 15 min | Igual, hasta el principio |
| `soon` | Faltan 15 min o menos | Igual, hasta el principio |
| `now` | — | Desde el principio hasta antes del final |
| `overdue` | Desde las 15:00 | Desde las 16:00 |

- En `soon` se ve también lo que falta: `15:00 · 12 min`.
- «En curso» no cambia el estado de la hora: una tarea empezada también se puede pasar de hora.
- `[15:00]` es una hora **límite**, así que a las 15:00 ya ha pasado. Para una reunión encaja mejor un tramo; hay que decirlo en el README.
- Los 15 minutos son una constante (`SOON_MINUTES`), no un ajuste.

### Prioridad

Solo visual: `!` o `!!`. No reordena.

### Enlaces

Se muestran con el dominio, sin `www.`, y la dirección completa en `title`. Al pulsarlos se abren en el navegador con `openUrl`, como en la nota (`livePreview.ts`). Si `new URL()` falla, se quedan como texto.

### Temporizadores (fase 2)

La cuenta atrás y el cronómetro funcionan igual, salvo en lo que muestran. La etiqueta se ve como un botón: pulsarlo inicia, y pulsarlo otra vez pausa. En cuanto hay tiempo transcurrido aparece al lado otro botón, **Reiniciar** (↺), que vuelve al tiempo original: `[30m>12m3s]` → `[30m]`, `[>12m3s]` → `[>]`.

```mermaid
stateDiagram-v2
  [*] --> idle
  idle --> running: iniciar
  running --> paused: pausar, o la tarea deja de estar en curso
  paused --> running: iniciar (sigue donde estaba)
  running --> idle: reiniciar
  paused --> idle: reiniciar
```

Llegar a cero no es un estado: la cuenta sigue en marcha, ya en negativo.

| Estado | Cuenta atrás `[30m]` | Cronómetro `[>]` |
|---|---|---|
| `idle` | ▷ `30:00` | ▷ `0:00` |
| `running` | ⏸ `17:57`, cada segundo | ⏸ `12:03`, cada segundo |
| `running`, pasado de cero | ⏸ `−5:10`, con el color de aviso | — |
| `paused` | ▷ `17:57` o `−5:10` ↺ | ▷ `12:03` ↺ |
| Tarea completada | `35:10 / 30:00`, sin botones | `12:03`, sin botones |

**Cuándo se escribe el tiempo en el texto.** No cada segundo, solo cuando ocurre algo:

| Qué ocurre | Texto | ¿Sigue en marcha? |
|---|---|---|
| Pausar, con el botón | `[30m>12m3s]` | No |
| Iniciar otro temporizador | Se escribe en el que se pausa | No |
| Completar la tarea o quitarle «en curso» | `[30m>12m3s]` | No |
| Llegar a cero | `[30m>30m]` | **Sí**, en negativo |
| Pausar o completar tras pasar de cero | `[30m>35m10s]` | No |
| Reiniciar | `[30m]` | No |

Iniciar no escribe nada. Mientras corre, el texto lleva lo del último evento, y lo transcurrido de verdad está en `timer` (ver «Contrato»).

**Relación con el estado de la tarea.** Hay una sola regla: *un temporizador en marcha implica una tarea en curso*.

- Iniciarlo pone la tarea en curso. Por la API, si estaba completada la reabre, como ya hace `patch_task` con `inProgress`; en la interfaz, las completadas no tienen botón.
- Al revés no: marcar «en curso» no lo inicia, y pausarlo no quita «en curso».
- Que una subtarea completada ponga en curso a su madre no inicia el temporizador de la madre.
- Reiniciar no cambia el estado de la tarea.

**Cambios en el texto con el temporizador en marcha:**

- Cambiar la duración (`[30m]` → `[45m]`) no toca lo transcurrido: quedan 15 minutos más. Si ya había pasado de cero, vuelve a positivo y puede llegar a cero otra vez.
- Cambiar a mano lo transcurrido hace que siga contando desde ese valor.
- Quitar la etiqueta lo para, y lo transcurrido se pierde.

**Editar mientras la aplicación escribe.** El temporizador puede llegar a cero, o pausarse desde la CLI, con el usuario escribiendo en esa misma tarea. Ni se le puede cambiar el texto bajo el cursor, ni su versión, que empezó antes, debe borrar el tiempo recién escrito:

- La fila no sustituye el texto del `<textarea>` mientras tiene el foco.
- `update_task` recibe `baseText`, el texto que había al empezar a editar. Si lo transcurrido en `text` es igual que en `baseText`, el usuario no lo tocó, y Rust conserva el que haya en la base de datos. Si es distinto, vale el del usuario.

**Total del día.** Con alguna cuenta atrás pendiente, la cabecera añade el total: `3 pendientes · 1 h 20 min`. Suma lo que queda de cada tarea sin completar, con dos salvedades: una pasada de cero suma 0, y si una tarea tiene una antecesora con cuenta atrás propia no se suma, porque la de la antecesora ya la incluye. Los cronómetros no suman.

### Avisos (fase 3)

- **Solo avisa una etiqueta con `!`.** `[30m!]` avisa al llegar a cero; `[15:00!]`, a la hora; `[15:00 !10m]`, 10 minutos antes. En un tramo cuenta el principio. `[30m]` y `[15:00]` nunca avisan.
- Una hora avisa solo en las tareas **de hoy sin completar**. Una cuenta atrás, sea del día que sea.
- Las etiquetas con `!` llevan una campana pequeña, para que se vea que avisarán.
- **Privacidad.** La ventana está protegida de las capturas, pero un aviso de Windows no. Con `contentProtected` activado, el aviso no lleva el texto de la tarea: «Tienes una tarea a las 15:00», «Ha terminado un temporizador de 30 min». Con la protección desactivada, muestra el título.
- Pulsar el aviso muestra la ventana en ese día, como `tray::open_day`. Solo mientras está en pantalla (ver «Decisiones de la fase 3»).
- Los eventos para los hooks no dependen del `!` (ver «Eventos»).

### Categorías y personas (fase 4)

- Pulsar `#trabajo` o `@Ana` filtra la lista del día. Solo hay un filtro a la vez: pulsar otra lo cambia, y pulsar la misma lo quita. Sin distinguir mayúsculas, pero sí acentos.
- **Se ven** las tareas que coinciden, sus subtareas y sus antecesoras. También las completadas y las previstas.
- Las antecesoras que solo dan contexto salen atenuadas y sin ✕: eliminarlas borraría también subtareas ocultas.
- Sobre la lista, una barra dice qué filtro hay, con su propio recuento (`#trabajo · 2 pendientes · 45 min`), y permite quitarlo. La cabecera sigue contando todo el día.
- **Esc** también lo quita, salvo al escribir o arrastrar. Con «Añadir tarea» vacío, sí.
- Al **añadir** una tarea que no se vería, se le añade al final la categoría o la persona. El campo lo dice: «Añadir tarea en #trabajo…». Una subtarea de una tarea que coincide ya se ve, y no se le añade nada.
- Con un filtro activo no se arrastra ni se mueve con el teclado: las posiciones calculadas sobre una lista parcial serían erróneas.
- La fila que se edita no se oculta hasta terminar, aunque deje de coincidir.
- El filtro no se guarda. Se quita al cambiar de día (`TaskList` se monta con `key={date}`) y cuando ya no coincide ninguna tarea.
- El color de una categoría sale de su nombre en minúsculas: uno de 8 tonos, girando el de `--accent-text`, para que valga en todas las paletas. Dos categorías pueden coincidir en color, pero el nombre siempre se lee. «Tinta», que es monocroma, sale sin color por sí sola. Las personas no llevan color.

## Interacción con lo que ya existe

| Función | Qué pasa |
|---|---|
| Texto único por día | Se compara el texto con sus etiquetas, salvo lo transcurrido: `Reunión [15:00]` y `Reunión [17:00]` pueden convivir; `Informe [30m]` e `Informe [30m>5m]`, no. `parentText` de la API compara igual |
| Tareas recursivas | Las copias salen con el texto de la regla, así que heredan las etiquetas, y con el temporizador a cero: la regla no guarda lo transcurrido. Pausar no cambia la regla. **Cambiar la hora en la copia de hoy la cambia en las próximas**, como cualquier edición de texto |
| Previstas | Muestran las etiquetas, sin acciones ni resaltado. Los enlaces sí se abren |
| Importar pendientes | La hora se conserva. Si la tarea se **mueve** entera, su temporizador se va con ella y sigue si estaba en marcha. Si se **duplica** o se **fusiona** con otra del mismo texto, se pausan las dos, y la de destino se queda con el mayor tiempo transcurrido de ambas |
| Tareas existentes | Si ya tenían algo como `[30m]`, pasa a verse como etiqueta. No se toca la base de datos |
| Nota del día | No cambia: las etiquetas son solo de las tareas |

## Datos

Solo hace falta en la fase 2. Migración a v6 en `tasks.rs`:

```sql
ALTER TABLE tasks ADD COLUMN timer_started_at INTEGER;  -- ms desde epoch (UTC); NULL si no corre
CREATE INDEX IF NOT EXISTS tasks_timer ON tasks (timer_started_at) WHERE timer_started_at IS NOT NULL;
PRAGMA user_version = 6;
```

Lo transcurrido hasta el último evento está en el texto. Con eso:

```text
transcurrido = lo escrito en el texto + max(0, ahora − timer_started_at)   (el segundo término, solo si corre)
queda        = duración − transcurrido                                     (cuenta atrás; puede ser negativo)
estado       = running si timer_started_at; si no, paused si transcurrido > 0; si no, idle
```

**Pausar** es escribir lo transcurrido en el texto, con tope en `99h59m59s`, y poner `timer_started_at` a `NULL`. Va en una sola función, `pause_timer(conn, id, now)`, y tienen que usarla todos los sitios que sacan una tarea de «en curso». Hoy son estos:

- `tasks::update_in`: al completar y al quitar «en curso». Primero se aplica el texto nuevo, con la regla de `baseText`, y después se pausa.
- `Importer::import`: al duplicar o fusionar, antes de copiar. **Ojo:** el importador trabaja con las tareas leídas al principio, y después de pausar hay que usar el texto nuevo.
- `Importer::keep_least_done`: si la de destino deja de estar en curso.

En `update_in`, si el texto nuevo ya no tiene temporizador, `timer_started_at` pasa a `NULL`; si el usuario cambió lo transcurrido con el temporizador en marcha, `timer_started_at` pasa a ahora.

**Llegar a cero** es escribir `[30m>30m]` y poner en `timer_started_at` el instante exacto del cero: así no se pierde ni un segundo aunque se trate tarde. Que ya se ha tratado se sabe por el propio texto (lo escrito es igual o mayor que la duración), así que no hace falta otra columna.

Escribir lo transcurrido no pasa por la comprobación de duplicados ni toca `recurrences`: el texto de comparación no cambia. La subida de «en curso» a las madres no pausa nada. `Generator::place` (`recurrence.rs`) inserta con los valores por defecto, así que no necesita cambios.

Las funciones reciben `now` como parámetro en vez de leer el reloj, para poder probarlas.

## Contrato

### Tarea

`Task` gana tres campos, en los comandos de Tauri, la API y los eventos de los hooks. `Planned` y `RuleInfo`, solo `title` y `tags`. Son campos nuevos: no rompen a los clientes actuales.

```json
{
  "id": 12,
  "text": "Reunión con cliente [15:00-16:00] [!] [30m>5m] https://meet.google.com/abc",
  "title": "Reunión con cliente https://meet.google.com/abc",
  "tags": {
    "time": { "start": "15:00", "end": "16:00" },
    "priority": 1,
    "timer": { "kind": "countdown", "duration": 1800 },
    "links": ["https://meet.google.com/abc"]
  },
  "timer": { "state": "running", "elapsed": 723, "remaining": 1077, "runningSince": "2026-12-23T14:47:57.412+01:00" }
}
```

- `tags` es siempre un objeto y solo lleva lo que hay: `{}` si no hay nada. `time.end` falta con una hora suelta. `priority` es 1 o 2.
- `tags.links` lleva las direcciones tal y como aparecen en el título y en su orden: la interfaz las localiza buscándolas, sin posiciones. Las posiciones no valdrían igual en Rust (bytes) y en JavaScript (UTF-16).
- `tags.timer` (fase 2) es lo que dice la etiqueta: `kind` es `countdown` o `stopwatch`, y `duration`, en segundos, falta en el cronómetro.
- `timer` (fase 2) es cómo va, y es `null` sin etiqueta. `elapsed` y `remaining` son segundos en el momento de la respuesta; `remaining` es negativo al pasar de cero y falta en el cronómetro. `state` es `idle`, `running` o `paused`.
- `timer.runningSince` solo está con `running`. Es el instante en que habría empezado sin pausas: ahora − `runningSince` = transcurrido. Con eso cuenta la interfaz, sin sumar tramos. Lleva milisegundos. No es la columna `timer_started_at`.
- Fase 3: `tags.timer.notify` (`true` con `!`) y `tags.time.notifyBefore`, en minutos (0 con `[15:00!]`; falta sin `!`). Fase 4: `tags.categories` y `tags.people`, dos listas de nombres, sin `#` ni `@`, en su orden y sin repetir (sin distinguir mayúsculas; vale como se escribió la primera vez). Faltan si no hay.
- `title` y `tags` se calculan en `tasks::row` con `tags::parse`. Es una pasada por un texto corto; no se guarda en caché.

### Comandos, API, CLI y MCP

| Pieza | Fase 1 | Fase 2 |
|---|---|---|
| Comandos de Tauri | `update_task` devuelve la `Task` guardada, en vez de nada | `set_timer(id, action)` devuelve la `Task`; `update_task` recibe `baseText` (opcional) |
| API | Campos nuevos | `POST /tasks/{id}/timer` con `{ "action": "start" \| "pause" \| "reset" }` → tarea (200) |
| CLI | Sin cambios: muestra `text`. Con `--json` salen los campos nuevos | `gnotes timer start\|pause\|reset <id>` |
| MCP | `compact_tasks` añade `tags` si no está vacío, y no `title`, para no gastar contexto. `create_task` y `update_task` explican la sintaxis en su descripción | Herramienta `control_timer` (escribe, no destruye); `compact_tasks` añade `timer` si no es `null` ni `idle` |

- Las acciones son idempotentes: iniciar uno en marcha o pausar uno parado no hace nada y responde 200.
- Errores nuevos, con su clave `error.*`: 400 `noTimer` (la tarea no tiene etiqueta de temporizador) y 400 `invalidTimerAction`. `taskMissing` ya existe.
- `POST …/timer` necesita `access` `write` en el MCP: hay que comprobarlo en `cli::access_allows` y añadirlo a sus tests.
- `reset` quita lo transcurrido del texto y lo para. No cambia el estado de la tarea.
- `PATCH /tasks/{id}` no tiene `baseText`: el texto que llega es el que se guarda. Un cliente que solo quiera controlar el temporizador usa `…/timer`, no el texto.
- Hay que regenerar `docs/openapi.json` y actualizar las tablas de `api.md`.

### Eventos

| Evento | Cuándo | `data` | Fase |
|---|---|---|---|
| `task.timerStarted` / `task.timerPaused` / `task.timerReset` | Al cambiar el temporizador, también si se pausa por completar la tarea o por iniciar otro | `{ task }` | 2 |
| `task.timerExpired` | Cuando una cuenta atrás llega a cero, lleve o no `!`. `source` es `system` | `{ task }` | 2 |
| `task.due` | A la hora de una tarea de hoy sin completar, lleve o no `!`, o antes con `!10m`. `source` es `system` | `{ task, at, minutesBefore }` | 3 |

- Se añaden a `hooks::EVENTS`, y así valen en `hooks.json` y salen por SSE.
- Escribir lo transcurrido cambia `text`, así que sale también `task.updated`, antes que el del temporizador.
- Si iniciar el temporizador pone la tarea en curso, salen antes `task.updated` y `task.started`.
- No hay evento por segundo ni por minuto.

## Planificador en Rust (`reminders.rs`)

La cuenta atrás tiene que llegar a cero a su hora con la ventana oculta, y WebView2 ralentiza los temporizadores de una ventana oculta. Por eso la interfaz solo pinta la cuenta y quien decide es Rust, como con el cambio de día (`day.rs`).

- Un hilo con un canal: duerme con `recv_timeout` hasta lo próximo que toque, 60 s como mucho, para notar una suspensión o un cambio de hora. **Si no hay nada programado, espera sin límite** y no gasta nada.
- Lo próximo es el cero de la cuenta atrás en marcha, si aún no se ha tratado (un cronómetro no programa nada), y, en la fase 3, la próxima hora de aviso de hoy.
- Se le despierta tras cada cambio de tareas, venga de donde venga, y al cambiar el día. `Ops::announce` no sirve, porque se salta los cambios de la interfaz: hace falta un método nuevo en `Notify`, por ejemplo `tasks_written()`, con implementación vacía por defecto para los tests.
- Al llegar a cero: transacción que escribe `[30m>30m]` y ajusta `timer_started_at` (ver «Datos»), `tasks-changed`, `task.updated` y `task.timerExpired`. Vuelve a comprobar el estado dentro de la transacción, por si se acaba de pausar.
- No se emite nada ni se avisa con la base de datos bloqueada (`Store::db`).
- **Lo que pasó hace tiempo.** Si la aplicación estaba cerrada o el equipo suspendido, el cero se escribe igualmente en el texto, pero `task.timerExpired`, `task.due` y los avisos solo salen si fue hace 5 minutos o menos.
- **No repetir avisos (fase 3).** `app_state` guarda `remindedUntil`, el instante hasta el que ya se ha mirado. Cada pasada trata las horas entre `remindedUntil` y ahora, y lo adelanta. Así no se repite un aviso al reiniciar, cambiar la hora de una tarea vuelve a avisar, y crear una tarea cuya hora de aviso ya pasó no avisa. Si el reloj se atrasa, `remindedUntil` se baja a ahora.
- Las horas son locales. Una que no existe por el cambio de hora se omite; de una repetida vale la primera (`earliest`, como en `day.rs`).

## Interfaz

### Fila de una tarea

Hoy el texto es siempre un `<textarea>`. Con etiquetas o enlaces hacen falta dos vistas:

```text
Sin foco    ⠿ ○  Reunión con cliente  meet.google.com   [! ] [15:00–16:00 ]  ⟳  ✕
Editando    ⠿ ○  Reunión con cliente [15:00-16:00] [!] https://meet.google.com/abc  ✕
```

- Las tareas **sin** etiquetas ni enlaces se quedan como están: solo el `<textarea>`.
- En las demás, título y etiquetas se pintan en una capa, y el `<textarea>` sigue en el DOM encima, transparente (`opacity: 0`, `position: absolute`), hasta que recibe el foco. No se desmonta: el tabulador, `closeSubtask` y el `blur` que guarda antes de arrastrar dependen de él.
- Los botones y enlaces de la capa van por encima del `<textarea>` (`z-index`), para que pulsarlos no abra la edición.
- Al entrar con el ratón, el cursor va al final del texto: el punto pulsado no corresponde al mismo carácter en las dos vistas.
- La parte de la capa que repite el texto lleva `aria-hidden`; los botones y los enlaces, no.
- Orden fijo de las etiquetas, estén donde estén en el texto: prioridad, hora, temporizador. Van a la derecha del título y, si no caben, saltan debajo (`flex-wrap`). La ventana puede tener 220 px.
- Entrar y salir de la edición cambia el alto de la fila, y el `ResizeObserver` de la lista no lo ve: hay que volver a llamar a `pin.current()` para las madres fijadas.
- `SubtaskDraft` y «Añadir tarea» no cambian: ahí se escribe texto.

**Tras editar.** La interfaz aplica los cambios al momento, pero no sabe analizar el texto. Mientras no llega la respuesta de `update_task` pinta `text` tal cual; al llegar, sustituye la tarea solo si los `text`, `done` e `inProgress` que tiene siguen siendo los que envió. La respuesta puede traer otro `text`: al completar, Rust escribe lo transcurrido. Si no, hay otro cambio en camino, y será su respuesta la que valga. Tras `set_timer` se recarga la lista (`load`), porque puede haber pausado otra tarea.

### Reloj

- **Minutos:** el tic de `useClock` se saca a un `useMinute()` en `clock.ts` que usan el reloj y la lista. No se crea otro temporizador.
- **Segundos:** solo el botón del temporizador en marcha se repinta cada segundo, en su propio componente, calculando desde `runningSince`. Se para con `window-hidden` y sigue al recuperar el foco (`focus`). Cifras tabulares, para que no baile el ancho.

### Estilo

- Etiquetas como píldoras de 12 px, con `--radius-pill`: así cada estilo les da su forma.
- **Solo tokens que ya existen.** Los tokens son un contrato público y el CSS del usuario no recibe los nuevos.

| Elemento | Color |
|---|---|
| Neutro, `later`, `idle`, `paused` sin pasar de cero | `--muted` sobre `--hover` |
| `soon` | `--accent-text`, con borde |
| `now`, `running` | `--on-accent` sobre `--accent` |
| `overdue` y cuenta atrás en negativo | `--alert-text` sobre `--alert-bg` |
| Prioridad | `--text`, en negrita, con borde de `--task` |

- **No depender solo del color.** `soon` lleva el tiempo que falta; `overdue`, un icono; la cuenta en negativo, su signo `−`; la prioridad, los suyos. Cada etiqueta tiene su texto completo en `aria-label` y `title` («Límite a las 15:00, ha pasado hace 5 minutos»).
- Los cambios de estado de la hora no se anuncian a los lectores de pantalla. Que una cuenta atrás llegue a cero, sí, una vez, en la zona `aria-live` que ya existe. La cuenta de cada segundo no se anuncia: el botón lleva en `aria-label` la acción y la duración, no el tiempo.
- Sin parpadeos ni animaciones en bucle. Comprobar `forced-colors` y el contraste en las 9 paletas, en claro y en oscuro.

### Menú contextual

- Fase 2: sobre una tarea con tiempo transcurrido, **Reiniciar temporizador** (evento `timer-reset-requested`), además del botón ↺. La página deja en `window.__contextTimer` si hay algo que reiniciar, como las demás claves `__context*`.

### Textos

Todo texto nuevo lleva su clave en `templates/lang/en.json` y `es.json` (un test comprueba que coinciden). Las horas se muestran con `formatTime` y las duraciones y tiempos relativos con `Intl`, no con texto propio.

## Fases

Cada fase se puede publicar por separado.

### Fase 1: hora, prioridad y enlaces (hecha el 2026-12-23)

Lo decidido al implementarla está en «Decisiones de la fase 1».

1. `tags.rs`: `parse(text) -> Parsed { title, tags }`, sin dependencias nuevas (nada de `regex`), con tests de todas las filas de «Gramática» y «Título».
2. `title` y `tags` en `Task`, `Planned` y `RuleInfo`; `update_task` devuelve la tarea.
3. `src/lib/taskTime.ts`: estado de la hora como función pura (`timeState(time, now)`), con tests en `tests/`.
4. `useMinute()` y la fila con dos vistas en `TaskList.tsx`. Conviene sacar `TaskRow` a su propio archivo: `TaskList.tsx` ya tiene más de 800 líneas.
5. MCP (`compact_tasks` y descripciones), `openapi.json` y textos.

Hecha cuando (comprobado en Edge sin ventana, con la interfaz compilada y los comandos de Rust simulados; falta verlo en la ventana real, ver «Pendiente» en [`arquitectura.md`](arquitectura.md)):
- [x] `Reunión [15:00]` pasa por `later`, `soon` y `overdue` sin recargar, y vuelve a neutra al completarla.
- [x] Un tramo pasa además por `now`.
- [x] En ayer y mañana no se resalta nada. (Comprobado en mañana; en ayer vale la misma condición.)
- [x] Pulsar el título edita el texto entero; Esc lo recupera; Intro guarda y se ven las etiquetas nuevas.
- [x] Pulsar un enlace lo abre y no entra a editar. (Comprobado que llama a `openUrl`, no que se abra el navegador.)
- [x] Arrastrar, mover con el teclado, crear subtareas y las madres fijadas funcionan igual con filas con etiquetas.
- [x] Se ve bien a 220 px de ancho y en los 6 estilos.

### Fase 2: temporizadores (hecha el 2026-12-23)

Es la más grande. Se puede repartir en dos sesiones, pero se publica entera.

**2A. Motor (Rust, API, CLI y MCP), hecha el 2026-12-23.** Lo decidido está en «Decisiones de la fase 2».

1. `tags.rs`: cuenta atrás y cronómetro, escribir lo transcurrido (`with_elapsed`) y `identity`, con tests, también de ida y vuelta.
2. `same_text` y las reglas recursivas con el texto de comparación, con tests de duplicados, recurrencia e importación.
3. Migración a v6, `pause_timer` y el estado en `tasks.rs`, con tests de todas las transiciones y de la tabla «Cuándo se escribe el tiempo en el texto».
4. `Ops::set_timer`, `baseText`, eventos y `Notify::tasks_written`.
5. `reminders.rs`, solo con la llegada a cero.
6. API, CLI, MCP y `openapi.json`.

**2B. Interfaz, hecha el 2026-12-23:**

1. Botón del temporizador, Reiniciar y cuenta cada segundo.
2. Edición con `baseText`, sin cambiar el texto bajo el cursor.
3. Total en la cabecera (función pura, con tests) y «Reiniciar temporizador» en el menú contextual.
4. Volver a mostrar como píldoras las etiquetas de las tareas con temporizador: quitar la condición de `hasTags` (`taskTags.ts`).

Hecha cuando (comprobado con la aplicación real, con otro identificador y carpetas temporales, manejando los botones, la casilla y el teclado con eventos de entrada; lo que se indica entre paréntesis, solo en el motor):
- [x] Pausar `[30m]` a los 12 min 3 s deja `[30m>12m3s]`, e iniciar sigue desde ahí.
- [x] (En el motor.) Una cuenta de `[1m]` llega a cero a su hora con la ventana oculta, deja `[1m>1m]`, sigue en negativo, y `task.timerExpired` sale una sola vez. (Con `[5s]` y la aplicación en marcha: 42 y 34 ms de retraso en dos pruebas.)
- [x] Completar la tarea pasada de cero deja el tiempo total (`[1m>1m40s]`), desde la interfaz y desde la CLI.
- [x] Reiniciar vuelve a `[1m]` desde cualquier estado.
- [x] `[>]` empieza en 0, sube, y se pausa y se completa igual.
- [x] (En el motor.) Cerrar y abrir la aplicación con uno en marcha conserva la cuenta.
- [x] Iniciar otro pausa el primero y escribe su tiempo, también si es de otro día.
- [x] (En el motor.) Una tarea recursiva con tiempo transcurrido crea mañana una copia a cero, y no se duplica hoy. (La copia, con tests; en la aplicación, la regla y la prevista de mañana.)
- [x] Si la cuenta llega a cero mientras se edita esa tarea, no se pierde ni lo escrito ni el tiempo. (También guardando entre 60 ms antes y 120 ms después del cero. El texto, el cursor y el foco no cambian.)
- [x] RAM y CPU medidas con un temporizador en marcha, con la ventana visible y oculta (ver «Memoria» en [`arquitectura.md`](arquitectura.md)): se repinta cada segundo sobre un fondo acrílico.

### Fase 3: avisos (hecha el 2026-12-23)

Lo decidido al implementarla está en «Decisiones de la fase 3».

1. `!` en `tags.rs`, para la cuenta atrás y la hora, y `notify` y `notifyBefore` en el contrato.
2. `task.due` y `remindedUntil` en `reminders.rs`.
3. Avisos de Windows, con `tauri-plugin-notification`.
4. Campana en las etiquetas con `!`.

Hecha cuando (comprobado con una build de release, otro identificador y carpetas temporales, leyendo los avisos del centro de notificaciones de Windows; lo que falta por ver está en «Pendiente» de [`arquitectura.md`](arquitectura.md)):
- [x] `[1m!]` avisa al llegar a cero con la ventana oculta, una sola vez; `[1m]` no avisa. (Con `[6s!]` y `[3s]`.)
- [x] `[15:00!]` y `[15:00 !10m]` avisan cuando toca; `[15:00]` no, pero sí emite `task.due`.
- [x] Un aviso no se repite al reiniciar la aplicación, y sí sale al cambiar la hora de la tarea a una posterior. (Lo segundo, con tests.)
- [x] Con «Ocultar al compartir pantalla» activado, el aviso no lleva el texto de la tarea.
- [x] Al volver de una suspensión larga no salen los avisos atrasados. (Con tests, sin suspender el equipo.)
- [x] Pausar o llegar a cero conserva el `!`: `[30m!>12m3s]`.

### Fase 4: categorías y personas (hecha el 2026-12-23)

Revisada con el usuario antes de empezar. Lo decidido al implementarla está en «Decisiones de la fase 4».

1. `tags.rs`: `#trabajo` y `[@Ana]`, con `categories` y `people` en el contrato.
2. `src/lib/taskFilter.ts`: qué filas se ven con un filtro y qué se añade a una tarea nueva, como funciones puras, con tests.
3. Categorías y personas en el título, y filtro en `TaskList.tsx`.
4. MCP (descripciones), `openapi.json` y textos.

Hecha cuando (comprobado en Edge sin ventana, con la interfaz compilada, los comandos de Rust simulados y ratón y teclado reales; falta verlo en la ventana, ver «Pendiente» en [`arquitectura.md`](arquitectura.md)):
- [x] Pulsar una categoría o una persona filtra sin entrar a editar, y se ven las subtareas y las antecesoras.
- [x] El filtro se quita con la barra, con Esc, al pulsar la misma, al cambiar de día y cuando no queda ninguna.
- [x] Una tarea nueva lleva la categoría, y una subtarea solo si sin ella no se vería.
- [x] Al editar con un filtro, la fila no desaparece ni parpadea, tampoco si la lista se recarga.
- [x] Las previstas se filtran.
- [x] Nada se sale a 220 px en los 6 estilos, y el contraste de los 8 tonos es de 4,8 o más en todas las paletas, en claro y en oscuro.

### Al terminar cada fase

- `pnpm test`, `pnpm build` y `cargo test`.
- README (uso, para el usuario), `arquitectura.md` (comandos, base de datos, código, «Pendiente»), `api.md` (campos, rutas, eventos) y `DESIGN.md` (etiquetas).
- La ventana está protegida y no se deja capturar: lo que solo se vea en ella tiene que probarlo el usuario. Lo que no se haya probado se apunta en «Pendiente».

## Decisiones de la fase 1

**Analizador (`tags.rs`):**

- **Etiquetas pegadas.** Varias seguidas (`[!][15:00]`) cuentan si el grupo entero está suelto. En `[!][15:00]x` no cuenta ninguna. Una etiqueta de una fase posterior es texto también para esto: `[15:00][30m]` se queda entero como texto hasta la fase 2.
- **Horas con dos cifras.** `tags.time` da siempre `HH:MM` (`[9:05]` → `09:05`), para que se pueda ordenar y comparar como texto.
- **Espacios del título.** Todos los seguidos quedan en uno, no solo los que deja una etiqueta al quitarla.
- **Enlaces.** `HTTPS://` también vale. `https://` sin nada detrás es texto.

**Interfaz:**

- **Respuesta de `update_task`.** Se aplican solo `title` y `tags`, si el texto sigue siendo el enviado, en vez de sustituir la tarea si coinciden texto y estado. Completar una hija pone en curso a la madre en pantalla: si justo antes se había editado el texto de la madre, su respuesta no coincidiría en el estado, no llegaría otra y sus etiquetas no saldrían. En la fase 2 la respuesta puede traer otro `text`, y habrá que aplicarlo también.
- **Salir de la edición con el ratón.** La fila vuelve a la vista con etiquetas al soltar el botón (`press.ts`), no al pulsarlo: si encogiera antes, lo que hay debajo se movería y el clic se perdería. El texto sí se guarda al pulsar.
- **Enlaces como botones** con `role="link"`, y no `<a href>`: con Ctrl o la rueda, WebView2 abriría una ventana propia. Se ve también el puerto, si lo lleva (`localhost:3000`).
- **Las etiquetas quedan por encima del campo transparente**, como los enlaces, para que se vea su `title`. Pulsarlas entra a editar.
- **Tiempo pasado.** Desde una hora se dice en horas («hace 2 horas»), y en el primer minuto, «ahora».
- **Formato del reloj.** `useClock` se divide en `useMinute` y `useClockFormat`, porque la lista necesita los dos. `useMinute` tiene un solo temporizador, compartido.
- **Esquinas.** La etiqueta usa `--radius-pill` con un tope de 10 px: con una línea sigue siendo una píldora, y con varias (a 220 px) las esquinas no cortan el texto.

**MCP:**

- **`title` y `tags` vacío se quitan de todas las respuestas**, no solo de `compact_tasks`: `create_task`, `update_task` y las de recurrencias también devuelven tareas o reglas, y `title` repite el texto.

## Decisiones de la fase 2

Lo que el diseño no fijaba, o no encajaba con el código.

### Parte 2A

**Texto y comparación:**

- **Etiqueta normalizada.** `identity` escribe el temporizador sin espacios (`[ 30m ]` → `[30m]`), porque así queda al pausar. Si no, la misma tarea dejaría de ser igual a sí misma.
- **Alrededor de `>` no hay espacios.** `[30m > 5m]` y `[30m>]` son texto. `[30m>0s]` vale como nada transcurrido.
- **Duplicados.** Solo se comprueban si cambia el texto de comparación, y lo mismo la actualización de la regla. Así, dos tareas que ya convivían en la v5 (`Informe [30m]` e `Informe [30m>5m]`) se pueden seguir completando y pausando.
- **Reglas antiguas.** `Rules::load` quita lo transcurrido de una regla guardada antes de la v6, en vez de reescribirla en la migración.
- **`match.text` de los hooks** coincide con el texto tal cual o sin lo transcurrido, para que un filtro `Informe [30m] urgente` no falle después de pausar.

**Tiempo:**

- **Segundos enteros al pausar.** La fracción se pierde: pausar antes de un segundo no escribe nada.
- **`runningSince` con milisegundos.** Sin ellos, la cuenta de la interfaz iría hasta un segundo adelantada.
- **Pausar justo después del cero.** Si se pausa o completa antes de que el planificador lo trate (por ejemplo, al volver de una suspensión), el tiempo queda bien, pero no sale `task.timerExpired`.

**Eventos:**

- Quitar la etiqueta con el temporizador en marcha emite `task.timerPaused`, con `timer: null`. Borrar lo transcurrido de uno pausado, `task.timerReset`.
- Pausar antes de un segundo emite `task.timerPaused` sin `task.updated`, porque el texto no cambia.
- Al importar, `task.timerPaused` sale después de `tasks.imported`, con la tarea que queda: la de destino si se fusionan, la original si se duplica. Mover una tarea entera no emite nada del temporizador.
- Un cero de hace más de 5 minutos da `task.updated`, sin `task.timerExpired`.

**Rust:**

- **`tasks_written` se llama desde `announce`**, que ya recibe todos los cambios de tareas, también los de la interfaz (solo se salta el aviso a la ventana). El cambio de día no despierta al planificador: solo hará falta en la fase 3, con las horas.
- **Fallos del planificador.** Van a `hooks.log`, sin repetir el mismo, y se reintenta cada minuto.
- **`set_timer` avisa de los dos días** si el temporizador que pausa es de otro.

**MCP:** `timer` se quita de todas las respuestas si es `null`; `idle`, solo de `list_tasks`.

### Parte 2B

**Edición:**

- **La fila guarda un borrador** mientras tiene el foco, y no mira el texto que llega. Al salir guarda solo si el borrador es distinto del texto del principio, no del que haya ahora: si no se ha escrito nada, no se envía nada.
- **Esc vuelve al texto del principio**, no al de ahora, aunque la cuenta haya llegado a cero entre medias. El nuevo se ve al salir.
- **`baseText` se envía siempre**, también al completar o cambiar «en curso» con la casilla.
- **Una lista leída antes de un cambio se descarta** y se vuelve a pedir. Si se guardaba un texto justo al llegar a cero, la lista podía volver al anterior en pantalla (en la base de datos estaba bien).

**Botones:**

- **Reiniciar sale también en marcha**, desde el principio. El texto del diseño lo pedía y su tabla no lo ponía; esperar al primer segundo movería lo que hay al lado.
- **Pausada y pasada de cero** lleva también el color de aviso.
- **Completada:** `35:10 / 30:00`; sin tiempo dedicado, solo `30:00`. Las completadas y las previstas llevan un cronómetro, porque `[15m]` se ve `15:00`, igual que una hora.
- **Reiniciar en el menú contextual sale también en una completada.** No la reabre.
- **Al reiniciar, el foco pasa al botón de iniciar**, porque el de reiniciar desaparece.
- **Al completar**, la cuenta se para en pantalla sin esperar a Rust.

**Cuenta de cada segundo:**

- **Se para también si la página deja de ser visible**, además de con `window-hidden`. Se sabe desde el arranque, para no pintar uno que se inicie desde la CLI con la ventana oculta.
- **La llegada a cero se anuncia comparando** la lista anterior con la que llega de Rust, no desde el botón, que no existe mientras se edita.

**Total del día:**

- **En minutos, hacia arriba**, y se actualiza cada minuto con el reloj. Si es 0, no se muestra.
- **Una antecesora completada no cuenta** para excluir a sus subtareas: ella ya no suma, y su tiempo se perdería.
- **No se anuncia** a los lectores de pantalla: bajaría cada minuto.

## Decisiones de la fase 3

**Complemento: `tauri-plugin-notification` (2.8.1).** Consultados su documentación y su código:

- **En desarrollo** los avisos salen, pero con el nombre y el icono de PowerShell: Windows solo muestra avisos de una aplicación con un identificador registrado, y el complemento usa el de PowerShell si el ejecutable está en `target\debug` o `target\release`. Instalada, usa `local.notasdiarias.app`, que el instalador NSIS pone en el acceso directo del menú Inicio. Copiar el ejecutable a otra carpeta, sin instalar, no vale.
- **El clic se atiende desde Rust** (`on_action`), aunque la página de la documentación diga que las acciones son solo de móvil: el código de escritorio las tiene. Windows solo lo comunica **mientras el aviso está en pantalla**; desde el centro de notificaciones no hace nada. Atenderlo también ahí exige registrar un activador COM, que no compensa.
- **Los fallos al mostrar un aviso no se saben:** el complemento los descarta.
- **Sin permisos para la página.** Solo lo usa Rust, así que `capabilities` no cambia.
- **Con sonido**, el normal de Windows. Hay que pedirlo: sin `sound`, el complemento lo muestra en silencio.
- **Peso:** 0,3 MB más de ejecutable (de 10,5 a 10,8 MB) y ninguna diferencia de RAM en reposo (7,1–7,2 MB el proceso de Rust, con y sin él). Cuatro avisos seguidos suben el proceso 1 MB. Cada aviso ocupa un hilo hasta que se cierra; si Windows no lo enseña en pantalla («No molestar»), el hilo se queda esperando, sin hacer nada.

**Gramática:**

- La antelación va pegada al `!`: `[15:00 ! 10m]` es texto. Son minutos enteros: `!120s` vale y `!90s` no. `!0m` es lo mismo que `!`.
- El `!` va una sola vez: `[30m!>5m!]` es texto. La aplicación lo escribe siempre detrás de la duración.
- `Informe [30m]` e `Informe [30m!]` son tareas distintas, como dice «Texto de comparación».

**Cuándo toca:**

- **`remindedUntil` no basta con la espera sin límite.** Sin nada programado no hay pasadas, así que puede ser de hace horas, y una tarea creada a las 10:02 con `[10:00!]` avisaría. Por eso el planificador recuerda también la próxima hora que esperaba: si aún no ha llegado, lo que aparezca ya pasado es de una tarea recién creada, cambiada o reabierta, y no avisa. `remindedUntil` se usa al arrancar y al empezar el día.
- **`remindedUntil` se guarda solo si ha pasado alguna hora**, ha cambiado el día o se ha atrasado el reloj, no en cada pasada.
- **El aviso no se adelanta al día de la tarea.** `[0:05 !10m]` tocaría la víspera, cuando la tarea aún no es de hoy: sale a las 0:00.
- **Las horas esperan a que empiece el día** (`lastDay`). Si no, a medianoche el planificador podía pasar antes de que existieran las copias recursivas y darlas por miradas. `start_day` lo despierta al terminar.
- **`task.due` sale de todas las horas**, así que una hora sin `!` también se programa: mientras quede alguna hoy, hay una pasada por minuto.
- **En `task.due`, `at` es la hora de la tarea**, no la del aviso, y `minutesBefore`, lo que falta para ella de verdad (5 en el caso de `[0:05 !10m]`).

**Privacidad:**

- El texto lo decide una sola función (`notices::message`), con un test: con «Ocultar al compartir pantalla» activado sale solo la frase genérica. Se mira en el momento de avisar, y si no se sabe, se toma como activado.
- **Un aviso ya mostrado no cambia.** Si salió con la protección desactivada, su título sigue en el centro de notificaciones aunque se active después: el complemento no puede retirarlo.
- La hora se escribe en 24 horas, como en la etiqueta: el formato de 12 horas solo lo conoce la interfaz. Las duraciones usan los símbolos de las unidades (`1 h 30 min`).
- Una tarea que es solo etiquetas no tiene título: lleva la frase genérica.

**Interfaz:**

- La campana va detrás del texto. Las completadas no la llevan, porque ya no avisan; las previstas, sí.
- El `aria-label` dice «con aviso» o «con aviso 10 minutos antes».

## Decisiones de la fase 4

**Analizador:**

- **Puntuación detrás de una persona.** `Llamar a [@Ana], urgente` cuenta, aunque las demás etiquetas exijan un espacio: es parte de la frase. En `[@Ana][!].` no cuenta ninguna, porque la última no es una persona.
- **Una persona repetida** se ve en los dos sitios del título, y una sola vez en `people`.
- **El título lleva siempre un espacio delante de la persona**, aunque en el texto fuera pegada a otra etiqueta.

**Interfaz:**

- **La interfaz busca los nombres en el título**, como los enlaces, pero mirando qué tienen al lado: en `C#dev #dev` solo cuenta el segundo. Si dos personas empiezan igual, vale el nombre más largo.
- **Mientras Rust analiza un texto recién cambiado**, la tarea conserva las categorías y personas que tenía. Sin eso, con un filtro, desaparecería y volvería.
- **`withMark` mira si el texto nuevo ya lleva la etiqueta** antes de añadirla. Es la única vez que la interfaz busca `[@…]`; si se equivocara, la etiqueta saldría repetida, sin más efecto.
- **El recuento de la barra** no incluye las antecesoras de contexto. Sin tareas que coincidan (solo previstas), la barra no lleva recuento.
- **Al quitar el filtro con la ✕** de la barra, el foco pasa a «Añadir tarea», porque el botón desaparece.
- **El anillo de la categoría activa** es del color del texto, y lleva `aria-pressed`.

## Fuera de este diseño

- **`[?]` (por confirmar), `[2/5]` (progreso) y `[>2026-12-28]` (fecha límite).** Descartadas (la última, además, chocaría con el cronómetro `[>]`): cargan una ventana estrecha, y las subtareas y el calendario ya cubren parte.
- Ordenar por hora, y tramos que crucen la medianoche.
- Horas con `am`/`pm` al escribir (`[3pm]`). Tiene sentido por el alcance internacional; se puede añadir a la gramática sin romper nada.
- Elegir el color de cada categoría, combinar filtros, filtrar varios días a la vez, y filtros por etiqueta en la API o los hooks: las tareas ya llegan con las suyas.
- Ayuda al escribir (autocompletar etiquetas o insertarlas desde el menú).
- Hora de la tarea en las marcas del calendario.
- Historial de tramos (a qué hora se inició y se pausó cada vez): el texto solo guarda el total. Se puede hacer fuera con los eventos del temporizador.
- Escribir en el cronómetro un objetivo, o avisar en él.
- Pausar solo al cerrar la aplicación o suspender el equipo. Como cuenta tiempo real, un temporizador olvidado por la noche suma esas horas; se corrige editando lo transcurrido.
