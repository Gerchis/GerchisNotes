//! Tareas por día, en SQLite.
//!
//! **Temporizadores** (`docs/etiquetas.md`, «Datos»). Lo transcurrido hasta el último evento
//! está escrito en el texto (`[30m>12m3s]`) y `timer_started_at` dice desde cuándo corre, en ms
//! desde epoch; `NULL` si está parado. Un temporizador en marcha implica una tarea en curso, y
//! solo hay uno. Todo lo que saca una tarea de «en curso» tiene que pasar por `pause_timer`.
//! Las funciones que dependen de la hora la reciben (`now`), para poder probarlas.

use std::{path::Path, time::Duration};

use chrono::{Local, SecondsFormat, TimeZone, Utc};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Serialize;

use crate::tags::{self, Tags};

// Los `///` de los tipos que salen por la API van en inglés: son sus descripciones en la
// especificación OpenAPI (`docs/openapi.json`).
/// A task of a day.
#[derive(Serialize, Debug, PartialEq, Clone, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub text: String,
    /// `text` without its bracketed tags; empty if there is nothing else. Links, categories and people (`@Ana`) stay.
    pub title: String,
    /// What the tags in `text` say; `{}` without tags.
    pub tags: Tags,
    pub done: bool,
    /// In progress. Never together with `done`.
    pub in_progress: bool,
    /// Parent task, of the same day; `null` at the top level.
    pub parent_id: Option<i64>,
    /// Order among its siblings (same `parentId`), ascending.
    pub position: i64,
    /// How often it repeats (`daily`, `weekly`, `monthly`; see `recurrence.rs`), or `null`.
    pub recurrence: Option<String>,
    /// How its timer is going; `null` without a timer tag.
    pub timer: Option<TimerStatus>,
}

/// How the timer of a task is going, at the time of the answer.
#[derive(Serialize, Debug, PartialEq, Clone, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimerStatus {
    pub state: TimerState,
    /// Seconds.
    pub elapsed: i64,
    /// Seconds left of a countdown, negative past zero. Not in a stopwatch.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub remaining: Option<i64>,
    /// Only while running: when it would have started without pauses, so now minus it is what
    /// has elapsed. RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub running_since: Option<String>,
}

/// `idle` is stopped with nothing elapsed; `paused`, stopped with something.
#[derive(Serialize, Debug, PartialEq, Clone, Copy, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimerState {
    Idle,
    Running,
    Paused,
}

impl Task {
    pub fn timer_state(&self) -> Option<TimerState> {
        self.timer.as_ref().map(|t| t.state)
    }
}

/// Ahora, como se guarda en `timer_started_at`.
pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// Segundos enteros desde `started`; 0 si el reloj se ha atrasado.
fn seconds_since(started: i64, now: i64) -> i64 {
    ((now - started) / 1000).max(0)
}

fn timer_status(tags: &Tags, written: u32, started: Option<i64>, now: i64) -> Option<TimerStatus> {
    let timer = tags.timer.as_ref()?;
    let elapsed = i64::from(written) + started.map_or(0, |s| seconds_since(s, now));
    let elapsed = elapsed.min(tags::MAX_ELAPSED.into());
    Some(TimerStatus {
        state: match (started, elapsed) {
            (Some(_), _) => TimerState::Running,
            (None, 0) => TimerState::Idle,
            (None, _) => TimerState::Paused,
        },
        elapsed,
        remaining: timer.duration.map(|d| i64::from(d) - elapsed),
        // Con milisegundos: sin ellos, la cuenta de la interfaz iría hasta un segundo adelantada.
        running_since: started
            .and_then(|s| Local.timestamp_millis_opt(s - i64::from(written) * 1000).single())
            .map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, false)),
    })
}

pub struct DayCount {
    pub date: String,
    pub pending: i64,
    pub done: i64,
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    migrate(&conn)?;
    Ok(conn)
}

/// Cada versión futura del esquema añade aquí su paso, según `user_version`.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS tasks (
                 id         INTEGER PRIMARY KEY AUTOINCREMENT,
                 date       TEXT    NOT NULL,
                 text       TEXT    NOT NULL CHECK (length(text) > 0),
                 done       INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
                 created_at TEXT    NOT NULL DEFAULT (datetime('now'))
             );
             CREATE INDEX IF NOT EXISTS tasks_date ON tasks (date);
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE tasks ADD COLUMN in_progress INTEGER NOT NULL DEFAULT 0
                 CHECK (in_progress IN (0, 1));
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        // Las tareas que ya existían conservan su orden de creación.
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE tasks ADD COLUMN parent_id INTEGER;
             ALTER TABLE tasks ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
             UPDATE tasks SET position = id;
             CREATE INDEX IF NOT EXISTS tasks_parent ON tasks (parent_id);
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        // Reglas de las tareas recursivas (`recurrence.rs`), en árbol como las tareas.
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS recurrences (
                 id        INTEGER PRIMARY KEY AUTOINCREMENT,
                 parent_id INTEGER,
                 text      TEXT    NOT NULL,
                 frequency TEXT    NOT NULL CHECK (frequency IN ('daily', 'weekly', 'monthly')),
                 explicit  INTEGER NOT NULL CHECK (explicit IN (0, 1)),
                 anchor    TEXT    NOT NULL,
                 position  INTEGER NOT NULL DEFAULT 0,
                 last_date TEXT    NOT NULL
             );
             ALTER TABLE tasks ADD COLUMN recurrence_id INTEGER;
             CREATE INDEX IF NOT EXISTS tasks_recurrence ON tasks (recurrence_id);
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        // Estado de la aplicación que no es de ninguna tarea: el último día visto (`day.started`).
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS app_state (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        // Desde cuándo corre el temporizador; lo transcurrido antes está en el texto.
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE tasks ADD COLUMN timer_started_at INTEGER;
             CREATE INDEX IF NOT EXISTS tasks_timer ON tasks (timer_started_at)
                 WHERE timer_started_at IS NOT NULL;
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    Ok(())
}

/// Un valor de `app_state`.
pub fn state(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM app_state WHERE key = ?1", [key], |r| r.get(0)).optional()
}

pub fn set_state(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO app_state (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

const SELECT: &str = "SELECT t.id, t.date, t.text, t.done, t.in_progress, t.parent_id, t.position, r.frequency, t.timer_started_at
     FROM tasks t LEFT JOIN recurrences r ON r.id = t.recurrence_id";

fn row(r: &rusqlite::Row, now: i64) -> rusqlite::Result<Task> {
    let text: String = r.get(2)?;
    let tags::Parsed { title, tags, elapsed } = tags::parse(&text);
    let timer = timer_status(&tags, elapsed, r.get(8)?, now);
    Ok(Task {
        id: r.get(0)?,
        date: r.get(1)?,
        text,
        title,
        tags,
        done: r.get(3)?,
        in_progress: r.get(4)?,
        parent_id: r.get(5)?,
        position: r.get(6)?,
        recurrence: r.get(7)?,
        timer,
    })
}

/// Todas las tareas del día, de cualquier nivel, ordenadas por `position`.
/// La interfaz arma el árbol con `parent_id`.
pub fn list(conn: &Connection, date: &str) -> rusqlite::Result<Vec<Task>> {
    conn.prepare(&format!("{SELECT} WHERE t.date = ?1 ORDER BY t.position, t.id"))?
        .query_map([date], |r| row(r, now_ms()))?
        .collect()
}

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Task>> {
    get_at(conn, id, now_ms())
}

pub fn get_at(conn: &Connection, id: i64, now: i64) -> rusqlite::Result<Option<Task>> {
    conn.query_row(&format!("{SELECT} WHERE t.id = ?1"), [id], |r| row(r, now)).optional()
}

/// Texto y `timer_started_at` de una tarea.
fn timer_row(conn: &Connection, id: i64) -> rusqlite::Result<Option<(String, Option<i64>)>> {
    conn.query_row("SELECT text, timer_started_at FROM tasks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

fn write_timer(conn: &Connection, id: i64, text: &str, started: Option<i64>) -> rusqlite::Result<()> {
    conn.execute("UPDATE tasks SET text = ?2, timer_started_at = ?3 WHERE id = ?1", params![id, text, started])?;
    Ok(())
}

/// Las tareas con el temporizador en marcha: una como mucho.
pub fn running_timers(conn: &Connection) -> rusqlite::Result<Vec<i64>> {
    conn.prepare("SELECT id FROM tasks WHERE timer_started_at IS NOT NULL ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// Inicia el temporizador donde estaba, pausa el que hubiera en marcha y pone la tarea en curso
/// (si estaba completada, la reabre). `false` si ya corría. La tarea tiene que tener temporizador.
pub fn start_timer(conn: &Connection, id: i64, now: i64) -> rusqlite::Result<bool> {
    if timer_row(conn, id)?.is_none_or(|(_, started)| started.is_some()) {
        return Ok(false);
    }
    for other in running_timers(conn)? {
        pause_timer(conn, other, now)?;
    }
    conn.execute("UPDATE tasks SET timer_started_at = ?2, done = 0, in_progress = 1 WHERE id = ?1", [id, now])?;
    Ok(true)
}

/// Para el temporizador y escribe en el texto lo transcurrido. `false` si no corría. No pasa por
/// la comprobación de duplicados ni toca la regla recursiva: el texto de comparación no cambia.
pub fn pause_timer(conn: &Connection, id: i64, now: i64) -> rusqlite::Result<bool> {
    let Some((text, Some(started))) = timer_row(conn, id)? else { return Ok(false) };
    let elapsed = i64::from(tags::elapsed(&text).unwrap_or(0)) + seconds_since(started, now);
    let elapsed = u32::try_from(elapsed).unwrap_or(tags::MAX_ELAPSED);
    write_timer(conn, id, &tags::with_elapsed(&text, elapsed), None)?;
    Ok(true)
}

/// Para el temporizador y quita del texto lo transcurrido. No cambia el estado de la tarea.
/// `false` si no había nada que reiniciar.
pub fn reset_timer(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let Some((text, started)) = timer_row(conn, id)? else { return Ok(false) };
    if started.is_none() && tags::elapsed(&text).unwrap_or(0) == 0 {
        return Ok(false);
    }
    write_timer(conn, id, &tags::identity(&text), None)?;
    Ok(true)
}

/// Las cuentas atrás en marcha que aún no han llegado a cero, o cuyo cero no se ha tratado: el
/// id, la duración y el instante del cero. Que se ha tratado se sabe por el texto: lo escrito
/// es igual o mayor que la duración.
fn pending_zeros(conn: &Connection) -> rusqlite::Result<Vec<(i64, u32, i64)>> {
    let mut zeros = Vec::new();
    for id in running_timers(conn)? {
        let Some((text, Some(started))) = timer_row(conn, id)? else { continue };
        let parsed = tags::parse(&text);
        if let Some(duration) = parsed.tags.timer.and_then(|t| t.duration)
            && parsed.elapsed < duration
        {
            zeros.push((id, duration, started + i64::from(duration - parsed.elapsed) * 1000));
        }
    }
    Ok(zeros)
}

/// Cuándo llega a cero la cuenta atrás en marcha, si falta por tratar.
pub fn next_zero(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    Ok(pending_zeros(conn)?.into_iter().map(|(_, _, zero)| zero).min())
}

/// Escribe `[30m>30m]` en las cuentas atrás que han llegado a cero, que siguen en marcha desde
/// ese instante exacto: no se pierde nada aunque se trate tarde. Devuelve cuáles y cuándo fue.
pub fn expire_timers(conn: &Connection, now: i64) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut expired = Vec::new();
    for (id, duration, zero) in pending_zeros(conn)? {
        if zero > now {
            continue;
        }
        if let Some((text, _)) = timer_row(conn, id)? {
            write_timer(conn, id, &tags::with_elapsed(&text, duration), Some(zero))?;
            expired.push((id, zero));
        }
    }
    Ok(expired)
}

/// La tarea `id` y sus descendientes.
pub fn subtree(conn: &Connection, id: i64) -> rusqlite::Result<Vec<i64>> {
    conn.prepare(
        "WITH RECURSIVE sub(id) AS (
             SELECT ?1 UNION ALL SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id
         )
         SELECT id FROM sub",
    )?
    .query_map([id], |r| r.get(0))?
    .collect()
}

/// Tarea del día, de cualquier nivel y sin contar `except`, con el mismo texto que
/// `text` sin distinguir mayúsculas ni el tiempo transcurrido (`tags::identity`). En un día no
/// puede haber dos.
/// Se compara en Rust: `lower()` de SQLite solo entiende ASCII («Á» y «á»).
pub(crate) fn same_text(conn: &Connection, date: &str, text: &str, except: Option<i64>) -> rusqlite::Result<Option<i64>> {
    let key = |text: &str| tags::identity(text).to_lowercase();
    let wanted = key(text);
    let mut stmt = conn.prepare("SELECT id, text FROM tasks WHERE date = ?1 ORDER BY position, id")?;
    let mut rows = stmt.query([date])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if Some(id) != except && key(&r.get::<_, String>(1)?) == wanted {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Las tareas nuevas van al final de las hijas de `parent`, o del primer nivel si es `None`.
/// La madre tiene que existir y ser del mismo día, y el texto no puede estar ya en el día.
pub fn add(conn: &Connection, date: &str, text: &str, parent: Option<i64>) -> Result<Task, MoveError> {
    if let Some(p) = parent {
        let parent_date: String = conn
            .query_row("SELECT date FROM tasks WHERE id = ?1", [p], |r| r.get(0))
            .optional()?
            .ok_or(MoveError::NotFound)?;
        if parent_date != date {
            return Err(MoveError::Invalid);
        }
    }
    if same_text(conn, date, text, None)?.is_some() {
        return Err(MoveError::Duplicate);
    }
    let position = next_position(conn, date, parent)?;
    conn.execute(
        "INSERT INTO tasks (date, text, parent_id, position) VALUES (?1, ?2, ?3, ?4)",
        params![date, text, parent, position],
    )?;
    let tags::Parsed { title, tags, elapsed } = tags::parse(text);
    let timer = timer_status(&tags, elapsed, None, 0);
    Ok(Task {
        id: conn.last_insert_rowid(),
        date: date.into(),
        text: text.into(),
        title,
        tags,
        done: false,
        in_progress: false,
        parent_id: parent,
        position,
        recurrence: None,
        timer,
    })
}

/// Posición al final de las hijas de `parent` (`None`, primer nivel) en el día `date`.
pub(crate) fn next_position(conn: &Connection, date: &str, parent: Option<i64>) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT coalesce(max(position) + 1, 0) FROM tasks WHERE date = ?1 AND parent_id IS ?2",
        params![date, parent],
        |r| r.get(0),
    )
}

#[derive(Debug, PartialEq)]
pub enum MoveError {
    /// La tarea o la nueva madre no existen.
    NotFound,
    /// La nueva madre es la propia tarea o una de sus descendientes, o es de otro día.
    Invalid,
    /// Ya hay en el día otra tarea con ese texto.
    Duplicate,
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for MoveError {
    fn from(e: rusqlite::Error) -> Self {
        MoveError::Db(e)
    }
}

/// Coloca la tarea (con sus descendientes) como hija de `parent` en la posición
/// `index` entre sus hermanas, contadas sin ella. `None` es el primer nivel.
/// Las hermanas se renumeran de 0 en adelante.
/// Solo la usan los tests: la aplicación mueve con `move_in`, dentro de la transacción de `ops`.
#[cfg(test)]
pub fn move_to(
    conn: &mut Connection,
    id: i64,
    parent: Option<i64>,
    index: usize,
) -> Result<(), MoveError> {
    let tx = conn.transaction()?;
    move_in(&tx, id, parent, index)?;
    tx.commit()?;
    Ok(())
}

/// Como `move_to`, dentro de una transacción que ya está abierta.
pub fn move_in(tx: &Transaction, id: i64, parent: Option<i64>, index: usize) -> Result<(), MoveError> {
    let date: String = tx
        .query_row("SELECT date FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(MoveError::NotFound)?;

    if let Some(p) = parent {
        let parent_date: String = tx
            .query_row("SELECT date FROM tasks WHERE id = ?1", [p], |r| r.get(0))
            .optional()?
            .ok_or(MoveError::NotFound)?;
        // La madre no puede estar dentro del subárbol que se mueve.
        let inside: bool = tx.query_row(
            "WITH RECURSIVE sub(id) AS (
                 SELECT ?1 UNION ALL SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id
             )
             SELECT EXISTS (SELECT 1 FROM sub WHERE id = ?2)",
            [id, p],
            |r| r.get(0),
        )?;
        if inside || parent_date != date {
            return Err(MoveError::Invalid);
        }
    }

    let mut siblings: Vec<i64> = tx
        .prepare(
            "SELECT id FROM tasks WHERE date = ?1 AND parent_id IS ?2 AND id <> ?3
             ORDER BY position, id",
        )?
        .query_map(params![date, parent, id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    siblings.insert(index.min(siblings.len()), id);

    {
        let mut set = tx.prepare("UPDATE tasks SET parent_id = ?2, position = ?3 WHERE id = ?1")?;
        for (pos, sibling) in siblings.iter().enumerate() {
            set.execute(params![sibling, parent, pos as i64])?;
        }
    }
    crate::recurrence::follow_move(tx, id, parent, index.min(siblings.len() - 1))?;
    Ok(())
}

/// Lo que se guarda al editar una tarea: el texto y el estado, enteros.
#[derive(Debug, Clone, Copy)]
pub struct Edit<'a> {
    pub text: &'a str,
    /// El texto que había al empezar a editar. Si lo transcurrido en `text` es lo mismo, el
    /// usuario no lo tocó, y se conserva lo que haya guardado: puede haberse escrito mientras.
    pub base_text: Option<&'a str>,
    pub done: bool,
    pub in_progress: bool,
}

/// Para los tests: `update_in` en su propia transacción, sin `base_text` y con la hora actual.
#[cfg(test)]
pub fn update(conn: &Connection, id: i64, text: &str, done: bool, in_progress: bool) -> Result<(), MoveError> {
    let tx = conn.unchecked_transaction()?;
    update_in(&tx, id, Edit { text, base_text: None, done, in_progress }, now_ms())?;
    Ok(tx.commit()?)
}

/// Completar una tarea le quita el «en curso» y pone «en curso» a sus antecesoras
/// sin completar, subiendo hasta la primera que esté completada.
/// Solo al pasar a completada: guardar otra vez una tarea ya hecha no toca a las madres.
/// Un texto nuevo no puede estar ya en otra tarea del día; si no cambia (o solo cambia el
/// tiempo transcurrido), no se comprueba, para no bloquear repetidas que ya existieran. Si la
/// tarea es recursiva, las próximas copias saldrán con el texto nuevo, sin lo transcurrido.
///
/// Si deja de estar en curso, su temporizador se pausa, después de aplicar el texto. Con el
/// temporizador en marcha, cambiar lo transcurrido hace que siga contando desde ese valor, y
/// quitar la etiqueta lo para.
pub fn update_in(tx: &Connection, id: i64, edit: Edit, now: i64) -> Result<(), MoveError> {
    let Edit { text, base_text, done, in_progress } = edit;
    let in_progress = in_progress && !done;
    let (was_done, date, old_text, started): (bool, String, String, Option<i64>) = tx
        .query_row("SELECT done, date, text, timer_started_at FROM tasks WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?
        .ok_or(MoveError::NotFound)?;
    let saved = tags::elapsed(&old_text);
    let sent = tags::elapsed(text);
    let kept = match (sent, saved) {
        (Some(sent), Some(saved)) if sent != saved && base_text.and_then(tags::elapsed) == Some(sent) => {
            Some(tags::with_elapsed(text, saved))
        }
        _ => None,
    };
    let text = kept.as_deref().unwrap_or(text);
    let elapsed = tags::elapsed(text);

    let (identity, old_identity) = (tags::identity(text), tags::identity(&old_text));
    if identity != old_identity && same_text(tx, &date, text, Some(id))?.is_some() {
        return Err(MoveError::Duplicate);
    }
    let started = match started {
        Some(_) if elapsed.is_none() => None,
        Some(_) if elapsed != saved => Some(now),
        started => started,
    };
    tx.execute(
        "UPDATE tasks SET text = ?2, done = ?3, in_progress = ?4, timer_started_at = ?5 WHERE id = ?1",
        params![id, text, done, in_progress, started],
    )?;
    if identity != old_identity {
        tx.execute(
            "UPDATE recurrences SET text = ?2 WHERE id = (SELECT recurrence_id FROM tasks WHERE id = ?1)",
            params![id, identity],
        )?;
    }
    if !in_progress {
        pause_timer(tx, id, now)?;
    }
    if done && !was_done {
        tx.execute(
            "WITH RECURSIVE up(id) AS (
                 SELECT p.id FROM tasks c JOIN tasks p ON p.id = c.parent_id
                 WHERE c.id = ?1 AND p.done = 0
                 UNION ALL
                 SELECT p.id FROM up JOIN tasks c ON c.id = up.id JOIN tasks p ON p.id = c.parent_id
                 WHERE p.done = 0
             )
             UPDATE tasks SET in_progress = 1 WHERE id IN up",
            [id],
        )?;
    }
    Ok(())
}

/// Elimina la tarea y todas sus descendientes.
pub fn delete(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "WITH RECURSIVE sub(id) AS (
             SELECT ?1 UNION ALL SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id
         )
         DELETE FROM tasks WHERE id IN sub",
        [id],
    )?;
    Ok(())
}

/// Lleva al día `to` las tareas sin completar del día `from` y devuelve cuántas
/// tareas pendientes ha llevado (movidas o copiadas). Regla, por cada tarea:
///
/// - Si en su árbol (ella y sus descendientes) no hay ninguna completada, se mueve
///   entera a `to`.
/// - Si en su árbol están todas completadas, se queda en `from`.
/// - Si hay de las dos, se queda en `from` para dar contexto a las completadas,
///   marcada como completada, y en `to` se crea una copia (con el estado que tenía) a
///   la que se aplica la regla con cada hija. Así, una madre pendiente con todas las
///   hijas hechas llega sola, y una madre hecha llega hecha, agrupando sus hijas
///   pendientes. Al terminar, en `from` no queda nada pendiente.
///
/// En `to` no se repite una tarea: si ya hay una con el mismo texto (sin distinguir
/// mayúsculas), a cualquier nivel, se usa esa donde está (y una que se iba a mover se
/// fusiona con ella: sus hijas pasan a la que ya estaba), y se queda con
/// el estado menos avanzado de las dos: pendiente antes que en curso, y cualquiera
/// de las dos antes que completada. Lo que llega se añade al final de las hijas de
/// su madre, en el orden que tenía.
///
/// Una tarea que se mueve se lleva su temporizador, que sigue si estaba en marcha. Al copiarla
/// o fusionarla se pausan los de las dos, y la de `to` se queda con el mayor tiempo de ambas.
pub fn import_pending(conn: &mut Connection, from: &str, to: &str, now: i64) -> rusqlite::Result<Imported> {
    if from == to {
        return Ok(Imported::default());
    }
    let tx = conn.transaction()?;
    let day = list(&tx, from)?;
    let ids: std::collections::HashSet<i64> = day.iter().map(|t| t.id).collect();
    // Una tarea cuya madre ya no está en `from` cuenta como de primer nivel.
    let mut children: std::collections::HashMap<Option<i64>, Vec<&Task>> = Default::default();
    for t in &day {
        children.entry(t.parent_id.filter(|p| ids.contains(p))).or_default().push(t);
    }
    let mut importer = Importer { tx: &tx, to, children: &children, now, result: Imported::default() };
    for t in children.get(&None).into_iter().flatten() {
        importer.import(t, None)?;
    }
    let imported = importer.result;
    tx.commit()?;
    Ok(imported)
}

#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    /// Tareas pendientes llevadas.
    pub count: usize,
    /// La tarea cuyo temporizador se ha pausado al importar, si lo había en marcha. Si se ha
    /// fusionado con otra, la que queda.
    pub paused: Option<i64>,
}

struct Importer<'a> {
    tx: &'a rusqlite::Transaction<'a>,
    to: &'a str,
    /// Hijas de cada tarea de `from`, en orden de lista; `None` es el primer nivel.
    children: &'a std::collections::HashMap<Option<i64>, Vec<&'a Task>>,
    now: i64,
    result: Imported,
}

impl<'a> Importer<'a> {
    fn kids(&self, id: i64) -> &'a [&'a Task] {
        self.children.get(&Some(id)).map_or(&[], Vec::as_slice)
    }

    /// `(alguna completada, alguna pendiente)` en el árbol de `t`.
    fn mix(&self, t: &Task) -> (bool, bool) {
        self.kids(t.id).iter().fold((t.done, !t.done), |(d, p), c| {
            let (cd, cp) = self.mix(c);
            (d || cd, p || cp)
        })
    }

    fn import(&mut self, t: &Task, parent: Option<i64>) -> rusqlite::Result<()> {
        let (any_done, any_pending) = self.mix(t);
        if !any_pending {
            return Ok(());
        }
        // Si ya está en `to`, a cualquier nivel, se usa esa sin moverla.
        let existing = same_text(self.tx, self.to, &t.text, None)?;
        // Al copiar o fusionar, después de pausar hay que usar el texto nuevo, no el de `t`, que
        // se leyó al principio.
        let mut text = t.text.clone();
        if any_done || existing.is_some() {
            if pause_timer(self.tx, t.id, self.now)? {
                self.result.paused = Some(t.id);
            }
            if let Some((current, _)) = timer_row(self.tx, t.id)? {
                text = current;
            }
        }
        if let Some(target) = existing {
            if pause_timer(self.tx, target, self.now)? || (!any_done && self.result.paused == Some(t.id)) {
                self.result.paused = Some(target);
            }
            self.keep_most_elapsed(target, &text)?;
            self.keep_least_done(target, t)?;
        }
        if !any_done {
            // Se mueve tarea a tarea, y no el árbol de golpe, para que cada
            // descendiente también se fusione si su texto ya está en `to`.
            let target = match existing {
                Some(target) => target,
                None => {
                    let position = self.next_position(parent)?;
                    self.tx.execute(
                        "UPDATE tasks SET date = ?2, parent_id = ?3, position = ?4 WHERE id = ?1",
                        params![t.id, self.to, parent, position],
                    )?;
                    t.id
                }
            };
            self.result.count += 1;
            for c in self.kids(t.id) {
                self.import(c, Some(target))?;
            }
            if existing.is_some() {
                // Sus hijas ya se han ido con las de la que estaba; ella sobra.
                self.tx.execute("DELETE FROM tasks WHERE id = ?1", [t.id])?;
            }
            return Ok(());
        }
        let target = match existing {
            Some(id) => id,
            None => {
                let position = self.next_position(parent)?;
                self.tx.execute(
                    "INSERT INTO tasks (date, text, done, in_progress, parent_id, position)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![self.to, text, t.done, t.in_progress, parent, position],
                )?;
                if !t.done {
                    self.result.count += 1;
                }
                self.tx.last_insert_rowid()
            }
        };
        for c in self.kids(t.id) {
            self.import(c, Some(target))?;
        }
        // La original queda en `from` solo como contexto: se da por completada.
        if !t.done {
            self.tx.execute("UPDATE tasks SET done = 1, in_progress = 0 WHERE id = ?1", [t.id])?;
        }
        Ok(())
    }

    /// Deja a `target` el mayor tiempo transcurrido entre el suyo y el de `text`. Los dos
    /// temporizadores están parados.
    fn keep_most_elapsed(&self, target: i64, text: &str) -> rusqlite::Result<()> {
        let Some((current, _)) = timer_row(self.tx, target)? else { return Ok(()) };
        if let Some(elapsed) = tags::elapsed(text).filter(|e| Some(*e) > tags::elapsed(&current)) {
            write_timer(self.tx, target, &tags::with_elapsed(&current, elapsed), None)?;
        }
        Ok(())
    }

    /// Deja a `target` el estado menos avanzado entre el suyo y el de `t`:
    /// pendiente gana a en curso, y las dos a completada. Su temporizador ya está pausado.
    fn keep_least_done(&self, target: i64, t: &Task) -> rusqlite::Result<()> {
        let rank = |done: bool, in_progress: bool| match (done, in_progress) {
            (true, _) => 0,
            (false, true) => 1,
            (false, false) => 2,
        };
        let current: i32 = self.tx.query_row(
            "SELECT done, in_progress FROM tasks WHERE id = ?1",
            [target],
            |r| Ok(rank(r.get(0)?, r.get(1)?)),
        )?;
        let wanted = current.max(rank(t.done, t.in_progress));
        if wanted != current {
            self.tx.execute(
                "UPDATE tasks SET done = ?2, in_progress = ?3 WHERE id = ?1",
                params![target, wanted == 0, wanted == 1],
            )?;
        }
        Ok(())
    }

    fn next_position(&self, parent: Option<i64>) -> rusqlite::Result<i64> {
        next_position(self.tx, self.to, parent)
    }
}

pub fn counts(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<DayCount>> {
    conn.prepare(
        "SELECT date, sum(done = 0), sum(done) FROM tasks
         WHERE date BETWEEN ?1 AND ?2 GROUP BY date",
    )?
    .query_map([from, to], |r| {
        Ok(DayCount {
            date: r.get(0)?,
            pending: r.get(1)?,
            done: r.get(2)?,
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Importa con la hora actual y devuelve solo cuántas.
    fn import_pending(conn: &mut Connection, from: &str, to: &str) -> rusqlite::Result<usize> {
        super::import_pending(conn, from, to, now_ms()).map(|i| i.count)
    }

    #[test]
    fn lifecycle_and_counts() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("t.db");
        let conn = open(&path).unwrap();
        let a = add(&conn, "2026-11-25", "Llamar", None).unwrap();
        add(&conn, "2026-11-26", "Otra", None).unwrap();
        let b = add(&conn, "2026-11-25", "Comprar pan", None).unwrap();
        update(&conn, a.id, "Llamar a Ana", true, false).unwrap();
        update(&conn, b.id, "Comprar pan", false, true).unwrap();

        let day = list(&conn, "2026-11-25").unwrap();
        assert_eq!(day.len(), 2);
        assert_eq!((day[0].text.as_str(), day[0].done), ("Llamar a Ana", true));
        assert!(day[1].in_progress && !day[1].done);
        // Completar una tarea en curso le quita el «en curso».
        update(&conn, b.id, "Comprar pan", true, true).unwrap();
        let day = list(&conn, "2026-11-25").unwrap();
        assert!(day[1].done && !day[1].in_progress);
        update(&conn, b.id, "Comprar pan", false, false).unwrap();
        let c = counts(&conn, "2026-11-25", "2026-11-25").unwrap();
        assert_eq!((c.len(), c[0].pending, c[0].done), (1, 1, 1));

        delete(&conn, a.id).unwrap();
        assert!(update(&conn, a.id, "x", false, false).is_err());
        drop(conn);
        // Reabrir no repite la migración ni pierde datos.
        assert_eq!(list(&open(&path).unwrap(), "2026-11-25").unwrap().len(), 1);
    }

    #[test]
    fn title_and_tags_come_from_the_text() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let (day, next) = ("2026-12-23", "2026-12-24");
        let a = add(&conn, day, "Reunión [15:00] [!]", None).unwrap();
        assert_eq!((a.title.as_str(), a.tags.priority), ("Reunión", Some(1)));
        assert_eq!(get(&conn, a.id).unwrap(), Some(a.clone()));
        // Con otra hora es otra tarea; con la misma, no.
        add(&conn, day, "Reunión [17:00] [!]", None).unwrap();
        assert!(matches!(add(&conn, day, "reunión [15:00] [!]", None), Err(MoveError::Duplicate)));
        update(&conn, a.id, "Reunión [16:00-17:00]", false, false).unwrap();
        let a = get(&conn, a.id).unwrap().unwrap();
        assert_eq!((a.title.as_str(), a.tags.priority), ("Reunión", None));
        assert_eq!(a.tags.time.as_ref().unwrap().end.as_deref(), Some("17:00"));
        // Al importar, la hora se conserva.
        import_pending(&mut conn, day, next).unwrap();
        let moved = get(&conn, a.id).unwrap().unwrap();
        assert_eq!((moved.date.as_str(), moved.text, moved.tags), (next, a.text, a.tags));
    }

    #[test]
    fn import_pending_moves_unfinished_tasks() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let (from, to) = ("2026-12-01", "2026-12-02");
        let existing = add(&conn, to, "Ya estaba", None).unwrap().id;
        // A ☐ > [B ✔ > C ☐, D ☐]; E ✔ > F ☐; G ✔; H ☐ > I ✔; J ☐ > K ☐; «Ya estaba» ☐ > M ☐
        let a = add(&conn, from, "A", None).unwrap().id;
        let b = add(&conn, from, "B", Some(a)).unwrap().id;
        let c = add(&conn, from, "C", Some(b)).unwrap().id;
        let dd = add(&conn, from, "D", Some(a)).unwrap().id;
        let e = add(&conn, from, "E", None).unwrap().id;
        let f = add(&conn, from, "F", Some(e)).unwrap().id;
        let g = add(&conn, from, "G", None).unwrap().id;
        let h = add(&conn, from, "H", None).unwrap().id;
        let i = add(&conn, from, "I", Some(h)).unwrap().id;
        let j = add(&conn, from, "J", None).unwrap().id;
        let k = add(&conn, from, "K", Some(j)).unwrap().id;
        let l = add(&conn, from, "Ya estaba", None).unwrap().id;
        let m = add(&conn, from, "M", Some(l)).unwrap().id;
        for (id, text) in [(b, "B"), (e, "E"), (g, "G"), (i, "I")] {
            update(&conn, id, text, true, false).unwrap();
        }
        update(&conn, f, "F", false, true).unwrap();

        // Pendientes llevadas: copias de A y H, C, D, F, J, K y M, más «Ya estaba» fusionada.
        assert_eq!(import_pending(&mut conn, from, to).unwrap(), 9);

        // En `from` quedan las completadas con sus madres como contexto.
        let mut left = shape(&conn, from);
        left.sort();
        assert_eq!(left, [(a, None), (b, Some(a)), (e, None), (g, None), (h, None), (i, Some(h))]);
        // Las madres originales pasan a completadas: en `from` no queda nada pendiente.
        assert!(list(&conn, from).unwrap().iter().all(|t| t.done && !t.in_progress));

        let day = list(&conn, to).unwrap();
        let find = |text: &str| day.iter().find(|t| t.text == text).unwrap();
        let children = |p: Option<i64>| -> Vec<&str> {
            day.iter().filter(|t| t.parent_id == p).map(|t| t.text.as_str()).collect()
        };
        let (a2, b2, e2, h2) = (find("A"), find("B"), find("E"), find("H"));
        // Las madres con hijas de los dos tipos se duplican, con su estado.
        assert!(![a, b, e, h].contains(&a2.id) && ![a, b, e, h].contains(&b2.id));
        assert_eq!((a2.done, b2.done, e2.done, h2.done), (false, true, true, false));
        assert_eq!(children(None), ["Ya estaba", "A", "E", "H", "J"]);
        assert_eq!(children(Some(a2.id)), ["B", "D"]);
        assert_eq!(children(Some(b2.id)), ["C"]);
        assert_eq!(children(Some(e2.id)), ["F"]);
        assert!(children(Some(h2.id)).is_empty());
        // Las que no tenían ninguna completada se mueven, sin copiar.
        assert_eq!((find("C").id, find("D").id, find("F").id, find("J").id), (c, dd, f, j));
        assert_eq!((children(Some(j)), find("K").id), (vec!["K"], k));
        assert!(find("F").in_progress);
        assert_eq!(children(Some(existing)), ["M"]);
        assert_eq!(find("M").id, m);

        // Importar otra vez no duplica nada; al mismo día, no hace nada.
        let before = shape(&conn, to);
        assert_eq!(import_pending(&mut conn, from, to).unwrap(), 0);
        assert_eq!(shape(&conn, to), before);
        assert_eq!(import_pending(&mut conn, to, to).unwrap(), 0);
    }

    #[test]
    fn import_pending_keeps_least_done_state() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let (from, to) = ("2026-12-01", "2026-12-02");
        // (texto, estado en `to`, estado en `from`, esperado); estado = (done, in_progress)
        let (done, doing, todo) = ((true, false), (false, true), (false, false));
        let cases = [
            ("N", done, doing, doing),
            ("P", doing, todo, todo),
            ("Q", done, todo, todo),
            ("R", todo, doing, todo),
        ];
        for (text, there, here, _) in cases {
            let a = add(&conn, to, text, None).unwrap().id;
            update(&conn, a, text, there.0, there.1).unwrap();
            let b = add(&conn, from, text, None).unwrap().id;
            update(&conn, b, text, here.0, here.1).unwrap();
        }
        // Madre hecha con una hija pendiente, sobre una madre pendiente que ya estaba.
        let s = add(&conn, to, "S", None).unwrap().id;
        let s_from = add(&conn, from, "S", None).unwrap().id;
        let child = add(&conn, from, "Hija", Some(s_from)).unwrap().id;
        update(&conn, s_from, "S", true, false).unwrap();

        import_pending(&mut conn, from, to).unwrap();
        let day = list(&conn, to).unwrap();
        let state = |text: &str| {
            let t = day.iter().find(|t| t.text == text && t.parent_id.is_none()).unwrap();
            (t.done, t.in_progress)
        };
        for (text, _, _, expected) in cases {
            assert_eq!(state(text), expected, "{text}");
        }
        assert_eq!(state("S"), todo);
        assert_eq!(day.iter().filter(|t| t.parent_id.is_none()).count(), 5);
        assert_eq!(day.iter().find(|t| t.id == child).unwrap().parent_id, Some(s));
    }

    #[test]
    fn text_is_unique_per_day() {
        let d = tempfile::tempdir().unwrap();
        let conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-01";
        let pan = add(&conn, day, "Comprar pan", None).unwrap().id;
        let hija = add(&conn, day, "Hija", Some(pan)).unwrap().id;
        add(&conn, day, "Ácido", None).unwrap();
        // Sin distinguir mayúsculas (tildes incluidas) y a cualquier nivel.
        assert!(matches!(add(&conn, day, "comprar PAN", None), Err(MoveError::Duplicate)));
        assert!(matches!(add(&conn, day, "hija", None), Err(MoveError::Duplicate)));
        assert!(matches!(add(&conn, day, "Comprar pan", Some(hija)), Err(MoveError::Duplicate)));
        assert!(matches!(add(&conn, day, "ácido", None), Err(MoveError::Duplicate)));
        // En otro día, sí.
        add(&conn, "2026-12-02", "Comprar pan", None).unwrap();

        // Renombrar a un texto que ya está, no; cambiar las mayúsculas de la propia, sí.
        assert_eq!(update(&conn, hija, "COMPRAR pan", false, false), Err(MoveError::Duplicate));
        update(&conn, pan, "Comprar Pan", true, false).unwrap();
        assert_eq!(update(&conn, 999, "X", false, false), Err(MoveError::NotFound));

        // Las repetidas que ya existieran se pueden seguir completando.
        conn.execute("INSERT INTO tasks (date, text) VALUES (?1, 'hija')", [day]).unwrap();
        update(&conn, hija, "Hija", true, false).unwrap();
    }

    #[test]
    fn import_reuses_same_text_at_any_level() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let (from, to) = ("2026-12-01", "2026-12-02");
        // En `to`: f ✔; Z > G; k
        let f_to = add(&conn, to, "f", None).unwrap().id;
        update(&conn, f_to, "f", true, false).unwrap();
        let z = add(&conn, to, "Z", None).unwrap().id;
        let g_to = add(&conn, to, "g", Some(z)).unwrap().id;
        let k_to = add(&conn, to, "k", None).unwrap().id;
        // En `from`: E ✔ > F ☐ > G ☐; J ☐ > K ☐
        let e = add(&conn, from, "E", None).unwrap().id;
        let f = add(&conn, from, "F", Some(e)).unwrap().id;
        let g = add(&conn, from, "G", Some(f)).unwrap().id;
        let j = add(&conn, from, "J", None).unwrap().id;
        let k = add(&conn, from, "K", Some(j)).unwrap().id;
        update(&conn, e, "E", true, false).unwrap();

        import_pending(&mut conn, from, to).unwrap();
        let day = list(&conn, to).unwrap();
        let get = |id| day.iter().find(|t| t.id == id).unwrap();
        // F y G se fusionan con las que ya estaban, que no se mueven; F vuelve a pendiente.
        assert_eq!((get(f_to).parent_id, get(f_to).done), (None, false));
        assert_eq!(get(g_to).parent_id, Some(z));
        // J se mueve, pero K se fusiona con la «k» del primer nivel.
        assert_eq!(get(j).parent_id, None);
        assert_eq!(get(k_to).parent_id, None);
        let e2 = day.iter().find(|t| t.text == "E").unwrap();
        assert!(day.iter().all(|t| t.parent_id != Some(e2.id) && t.parent_id != Some(j)));
        for id in [f, g, k] {
            assert!(day.iter().chain(&list(&conn, from).unwrap()).all(|t| t.id != id));
        }
        // Y el día queda sin textos repetidos.
        let mut texts: Vec<_> = day.iter().map(|t| t.text.to_lowercase()).collect();
        texts.sort();
        texts.dedup();
        assert_eq!(texts.len(), day.len());
    }

    /// `(id, parent_id)` en el orden en que llegan, que es el de `position`.
    fn shape(conn: &Connection, date: &str) -> Vec<(i64, Option<i64>)> {
        list(conn, date).unwrap().iter().map(|t| (t.id, t.parent_id)).collect()
    }

    #[test]
    fn move_reorder_and_nest() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-01";
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", None).unwrap().id;
        let c = add(&conn, day, "C", None).unwrap().id;
        let other = add(&conn, "2026-12-02", "Otro día", None).unwrap().id;

        // Reordenar: C al principio.
        move_to(&mut conn, c, None, 0).unwrap();
        assert_eq!(shape(&conn, day), [(c, None), (a, None), (b, None)]);

        // Anidar: B dentro de A, y C detrás de B.
        move_to(&mut conn, b, Some(a), 0).unwrap();
        move_to(&mut conn, c, Some(a), 1).unwrap();
        let tasks = list(&conn, day).unwrap();
        let kids: Vec<_> = tasks.iter().filter(|t| t.parent_id == Some(a)).map(|t| t.id).collect();
        assert_eq!(kids, [b, c]);
        // Una tarea nueva va al final del primer nivel.
        let e = add(&conn, day, "E", None).unwrap();
        let roots: Vec<_> = shape(&conn, day).into_iter().filter(|s| s.1.is_none()).collect();
        assert_eq!(roots, [(a, None), (e.id, None)]);

        // Una subtarea nueva va al final de las hijas de su madre, del mismo día.
        let f = add(&conn, day, "F", Some(a)).unwrap();
        assert_eq!((f.parent_id, f.position), (Some(a), 2));
        let kids: Vec<_> = shape(&conn, day).into_iter().filter(|s| s.1 == Some(a)).map(|s| s.0).collect();
        assert_eq!(kids, [b, c, f.id]);
        assert!(matches!(add(&conn, day, "X", Some(other)), Err(MoveError::Invalid)));
        assert!(matches!(add(&conn, day, "X", Some(999)), Err(MoveError::NotFound)));
        delete(&conn, f.id).unwrap();

        // No se puede meter una tarea dentro de sí misma, de una descendiente ni en otro día.
        assert_eq!(move_to(&mut conn, a, Some(a), 0), Err(MoveError::Invalid));
        assert_eq!(move_to(&mut conn, a, Some(b), 0), Err(MoveError::Invalid));
        assert_eq!(move_to(&mut conn, a, Some(other), 0), Err(MoveError::Invalid));
        assert_eq!(move_to(&mut conn, 999, None, 0), Err(MoveError::NotFound));

        // Sacar B al primer nivel; un índice demasiado grande va al final.
        move_to(&mut conn, b, None, 99).unwrap();
        assert_eq!(list(&conn, day).unwrap().iter().find(|t| t.id == b).unwrap().parent_id, None);

        // Completar una subtarea pone en curso a su madre sin completar.
        move_to(&mut conn, b, Some(e.id), 0).unwrap();
        move_to(&mut conn, e.id, Some(a), 0).unwrap(); // A > E > B
        let state = |conn: &Connection, id| {
            let t = list(conn, day).unwrap().into_iter().find(|t| t.id == id).unwrap();
            (t.done, t.in_progress)
        };
        update(&conn, b, "B", true, false).unwrap();
        assert_eq!(state(&conn, e.id), (false, true));
        assert_eq!(state(&conn, a), (false, true));
        // Si la madre ya está hecha, no cambia ni se sigue subiendo.
        update(&conn, e.id, "E", false, false).unwrap();
        update(&conn, a, "A", false, false).unwrap();
        update(&conn, b, "B", false, false).unwrap();
        update(&conn, e.id, "E", true, false).unwrap(); // A pasa a en curso
        update(&conn, a, "A", false, false).unwrap();
        update(&conn, b, "B", true, false).unwrap();
        assert_eq!(state(&conn, e.id), (true, false));
        assert_eq!(state(&conn, a), (false, false));
        // Guardar de nuevo una tarea ya hecha no toca a la madre.
        update(&conn, e.id, "E", false, false).unwrap();
        update(&conn, b, "B editada", true, false).unwrap();
        assert_eq!(state(&conn, e.id), (false, false));
        move_to(&mut conn, e.id, None, 0).unwrap();
        move_to(&mut conn, b, None, 99).unwrap();

        // Eliminar A se lleva a C, su hija.
        delete(&conn, a).unwrap();
        let left: Vec<_> = shape(&conn, day).iter().map(|s| s.0).collect();
        assert_eq!(left, [e.id, b]);
    }

    const DAY: &str = "2026-12-23";
    /// Un instante cualquiera, y sus segundos siguientes.
    const T0: i64 = 1_800_000_000_000;
    const SEC: i64 = 1000;
    const MIN: i64 = 60 * SEC;

    fn memory() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn
    }

    fn at(conn: &Connection, id: i64, now: i64) -> Task {
        get_at(conn, id, now).unwrap().unwrap()
    }

    fn text(conn: &Connection, id: i64) -> String {
        at(conn, id, T0).text
    }

    fn started(conn: &Connection, id: i64) -> Option<i64> {
        timer_row(conn, id).unwrap().unwrap().1
    }

    /// `(estado, transcurrido, lo que queda)`.
    fn timer(conn: &Connection, id: i64, now: i64) -> (TimerState, i64, Option<i64>) {
        let t = at(conn, id, now).timer.unwrap();
        (t.state, t.elapsed, t.remaining)
    }

    fn edit(conn: &Connection, id: i64, text: &str, base: Option<&str>, done: bool, in_progress: bool, now: i64) {
        update_in(conn, id, Edit { text, base_text: base, done, in_progress }, now).unwrap();
    }

    /// Crea la tarea e inicia su temporizador en `T0`.
    fn started_task(conn: &Connection, text: &str) -> i64 {
        let id = add(conn, DAY, text, None).unwrap().id;
        assert!(start_timer(conn, id, T0).unwrap());
        id
    }

    /// Una base de datos como las de la 0.5.0 (v5), con tareas, reglas y estado: la migración a
    /// v6 no cambia nada de lo que hay.
    #[test]
    fn migrates_v5_to_v6() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("t.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, date TEXT NOT NULL, text TEXT NOT NULL CHECK (length(text) > 0),
                 done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)), created_at TEXT NOT NULL DEFAULT (datetime('now')));
             CREATE INDEX tasks_date ON tasks (date);
             ALTER TABLE tasks ADD COLUMN in_progress INTEGER NOT NULL DEFAULT 0 CHECK (in_progress IN (0, 1));
             ALTER TABLE tasks ADD COLUMN parent_id INTEGER;
             ALTER TABLE tasks ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
             CREATE INDEX tasks_parent ON tasks (parent_id);
             CREATE TABLE recurrences (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, parent_id INTEGER, text TEXT NOT NULL,
                 frequency TEXT NOT NULL CHECK (frequency IN ('daily', 'weekly', 'monthly')),
                 explicit INTEGER NOT NULL CHECK (explicit IN (0, 1)), anchor TEXT NOT NULL,
                 position INTEGER NOT NULL DEFAULT 0, last_date TEXT NOT NULL);
             ALTER TABLE tasks ADD COLUMN recurrence_id INTEGER;
             CREATE INDEX tasks_recurrence ON tasks (recurrence_id);
             CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO app_state VALUES ('lastDay', '2026-12-22');
             INSERT INTO recurrences (text, frequency, explicit, anchor, last_date) VALUES ('Regar [30m]', 'daily', 1, '2026-12-23', '2026-12-23');
             INSERT INTO tasks (date, text, in_progress, position, recurrence_id) VALUES ('2026-12-23', 'Regar [30m]', 1, 0, 1);
             INSERT INTO tasks (date, text, done, parent_id, position) VALUES ('2026-12-23', 'Sin etiquetas', 1, 1, 1);
             INSERT INTO tasks (date, text, position) VALUES ('2026-12-23', 'Regar [30m>5m]', 2);
             PRAGMA user_version = 5;",
        )
        .unwrap();
        drop(conn);

        let conn = open(&path).unwrap();
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 6);
        assert_eq!(state(&conn, "lastDay").unwrap().as_deref(), Some("2026-12-22"));
        let day = list(&conn, DAY).unwrap();
        assert_eq!(day.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Regar [30m]", "Sin etiquetas", "Regar [30m>5m]"]);
        assert_eq!((day[0].in_progress, day[0].recurrence.as_deref(), day[0].timer_state()), (true, Some("daily"), Some(TimerState::Idle)));
        assert_eq!((day[1].done, day[1].parent_id, day[1].timer.as_ref()), (true, Some(1), None));
        assert_eq!(day[2].timer_state(), Some(TimerState::Paused));
        assert!(running_timers(&conn).unwrap().is_empty());
        // Dos que en la 0.5.0 eran distintas y ahora son la misma se siguen pudiendo usar.
        update(&conn, day[0].id, "Regar [30m]", true, false).unwrap();
        assert!(start_timer(&conn, day[2].id, T0).unwrap());
        assert!(pause_timer(&conn, day[2].id, T0 + MIN).unwrap());
        assert_eq!(text(&conn, day[2].id), "Regar [30m>6m]");
        drop(conn);
        // Reabrir no repite la migración.
        assert_eq!(list(&open(&path).unwrap(), DAY).unwrap().len(), 3);
    }

    /// La tabla «Cuándo se escribe el tiempo en el texto» del diseño, fila a fila.
    #[test]
    fn when_the_time_is_written() {
        // Iniciar no escribe nada; pausar, sí.
        let conn = memory();
        let a = started_task(&conn, "A [30m]");
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m]", Some(T0)));
        assert!(pause_timer(&conn, a, T0 + 723 * SEC).unwrap());
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m>12m3s]", None));
        assert!(at(&conn, a, T0).in_progress, "pausar no quita «en curso»");

        // Iniciar otro escribe el tiempo en el que se pausa, aunque sea de otro día.
        assert!(start_timer(&conn, a, T0).unwrap());
        let b = add(&conn, "2026-12-01", "B [>]", None).unwrap().id;
        assert!(start_timer(&conn, b, T0 + 60 * SEC).unwrap());
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m>13m3s]", None));
        assert_eq!((text(&conn, b).as_str(), running_timers(&conn).unwrap()), ("B [>]", vec![b]));

        // Completar, y quitar «en curso».
        for (done, in_progress) in [(true, false), (true, true), (false, false)] {
            let conn = memory();
            let a = started_task(&conn, "A [30m]");
            edit(&conn, a, "A [30m]", None, done, in_progress, T0 + 723 * SEC);
            assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m>12m3s]", None));
            assert_eq!(at(&conn, a, T0).done, done);
        }

        // Llegar a cero: sigue en marcha, en negativo, desde el instante exacto.
        let conn = memory();
        let a = started_task(&conn, "A [30m]");
        assert_eq!(next_zero(&conn).unwrap(), Some(T0 + 30 * MIN));
        assert!(expire_timers(&conn, T0 + 30 * MIN - 1).unwrap().is_empty());
        assert_eq!(expire_timers(&conn, T0 + 32 * MIN).unwrap(), [(a, T0 + 30 * MIN)]);
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m>30m]", Some(T0 + 30 * MIN)));
        assert_eq!(timer(&conn, a, T0 + 32 * MIN), (TimerState::Running, 1920, Some(-120)));
        // Una sola vez.
        assert_eq!(next_zero(&conn).unwrap(), None);
        assert!(expire_timers(&conn, T0 + 60 * MIN).unwrap().is_empty());

        // Pausar o completar tras pasar de cero.
        assert!(pause_timer(&conn, a, T0 + 35 * MIN + 10 * SEC).unwrap());
        assert_eq!(text(&conn, a), "A [30m>35m10s]");
        assert_eq!(timer(&conn, a, T0), (TimerState::Paused, 2110, Some(-310)));
        let conn = memory();
        let a = started_task(&conn, "A [1m]");
        expire_timers(&conn, T0 + MIN).unwrap();
        edit(&conn, a, "A [1m>1m]", None, true, false, T0 + 100 * SEC);
        assert_eq!(text(&conn, a), "A [1m>1m40s]");
        // Igual si el cero aún no se había tratado.
        let conn = memory();
        let a = started_task(&conn, "A [1m]");
        edit(&conn, a, "A [1m]", None, true, false, T0 + 100 * SEC);
        assert_eq!(text(&conn, a), "A [1m>1m40s]");

        // Reiniciar, desde cualquier estado; no cambia el de la tarea.
        let conn = memory();
        let a = started_task(&conn, "A [30m>5m]");
        assert!(reset_timer(&conn, a).unwrap());
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A [30m]", None));
        assert!(at(&conn, a, T0).in_progress);
        assert!(!reset_timer(&conn, a).unwrap());
        edit(&conn, a, "A [30m>5m]", None, true, false, T0);
        assert!(reset_timer(&conn, a).unwrap());
        assert_eq!((text(&conn, a).as_str(), at(&conn, a, T0).done), ("A [30m]", true));
    }

    #[test]
    fn stopwatch_and_idempotent_actions() {
        let conn = memory();
        let a = add(&conn, DAY, "A [>]", None).unwrap();
        assert_eq!(a.timer, Some(TimerStatus { state: TimerState::Idle, elapsed: 0, remaining: None, running_since: None }));
        let a = a.id;
        assert!(!pause_timer(&conn, a, T0).unwrap() && !reset_timer(&conn, a).unwrap());
        assert!(start_timer(&conn, a, T0).unwrap());
        assert!(!start_timer(&conn, a, T0 + MIN).unwrap());
        assert_eq!((started(&conn, a), next_zero(&conn).unwrap()), (Some(T0), None));
        assert_eq!(timer(&conn, a, T0 + 90 * SEC), (TimerState::Running, 90, None));
        assert!(pause_timer(&conn, a, T0 + 90 * SEC + 999).unwrap());
        assert_eq!(text(&conn, a), "A [>1m30s]");
        // Sigue donde estaba.
        assert!(start_timer(&conn, a, T0 + 10 * MIN).unwrap());
        assert_eq!(timer(&conn, a, T0 + 11 * MIN).1, 150);
        edit(&conn, a, "A [>1m30s]", None, true, false, T0 + 11 * MIN);
        assert_eq!(text(&conn, a), "A [>2m30s]");
        // Iniciar reabre una completada.
        assert!(start_timer(&conn, a, T0).unwrap());
        assert!(!at(&conn, a, T0).done && at(&conn, a, T0).in_progress);
        // Con el reloj atrasado no resta, y el tope es 99h59m59s.
        assert_eq!(timer(&conn, a, T0 - MIN).1, 150);
        assert_eq!(timer(&conn, a, T0 + 6000 * MIN * 60).1, 359_999);
        assert!(pause_timer(&conn, a, T0 + 6000 * MIN * 60).unwrap());
        assert_eq!(text(&conn, a), "A [>99h59m59s]");
    }

    /// `runningSince` es cuándo habría empezado sin pausas, no `timer_started_at`.
    #[test]
    fn running_since() {
        let conn = memory();
        let a = started_task(&conn, "A [30m>5m]");
        let status = at(&conn, a, T0 + MIN).timer.unwrap();
        let since = chrono::DateTime::parse_from_rfc3339(status.running_since.as_deref().unwrap()).unwrap();
        assert_eq!(since.timestamp_millis(), T0 - 5 * MIN);
        assert_eq!((status.elapsed, status.remaining), (360, Some(1440)));
        let json = serde_json::to_value(at(&conn, a, T0 + MIN)).unwrap();
        assert_eq!(json["timer"]["state"], "running");
        assert!(json["timer"]["runningSince"].is_string());
        pause_timer(&conn, a, T0 + MIN).unwrap();
        let json = serde_json::to_value(at(&conn, a, T0)).unwrap();
        assert_eq!(json["timer"], serde_json::json!({ "state": "paused", "elapsed": 360, "remaining": 1440 }));
        let plain = add(&conn, DAY, "Sin", None).unwrap();
        assert!(serde_json::to_value(plain).unwrap()["timer"].is_null());
    }

    /// Los cambios en el texto con el temporizador en marcha.
    #[test]
    fn editing_while_running() {
        let conn = memory();
        let a = started_task(&conn, "A [30m]");
        // La duración, u otra cosa: sigue igual.
        edit(&conn, a, "A2 [45m]", None, false, true, T0 + 12 * MIN);
        assert_eq!(timer(&conn, a, T0 + 12 * MIN), (TimerState::Running, 720, Some(33 * 60)));
        // Pasada de cero, alargarla la vuelve a positivo, y llega a cero otra vez.
        expire_timers(&conn, T0 + 50 * MIN).unwrap();
        edit(&conn, a, "A2 [1h>45m]", None, false, true, T0 + 50 * MIN);
        assert_eq!(timer(&conn, a, T0 + 50 * MIN), (TimerState::Running, 3000, Some(600)));
        assert_eq!(expire_timers(&conn, T0 + 61 * MIN).unwrap(), [(a, T0 + 60 * MIN)]);
        assert_eq!(text(&conn, a), "A2 [1h>1h]");
        // Lo transcurrido, a mano: sigue desde ese valor.
        edit(&conn, a, "A2 [1h>10m]", None, false, true, T0 + 70 * MIN);
        assert_eq!((started(&conn, a), timer(&conn, a, T0 + 71 * MIN).1), (Some(T0 + 70 * MIN), 660));
        // Y si a la vez se completa, vale lo escrito.
        edit(&conn, a, "A2 [1h>20m]", None, true, false, T0 + 80 * MIN);
        assert_eq!(text(&conn, a), "A2 [1h>20m]");
        // Quitar la etiqueta lo para, y lo transcurrido se pierde.
        start_timer(&conn, a, T0).unwrap();
        edit(&conn, a, "A2", None, false, true, T0 + MIN);
        assert_eq!((text(&conn, a).as_str(), started(&conn, a), at(&conn, a, T0).timer), ("A2", None, None));
        assert!(at(&conn, a, T0).in_progress);
        // Ponerla no lo inicia, aunque la tarea esté en curso.
        edit(&conn, a, "A2 [>]", None, false, true, T0);
        assert_eq!(started(&conn, a), None);
    }

    /// `base_text`: una edición que empezó antes no borra el tiempo que se ha escrito mientras.
    #[test]
    fn base_text_keeps_the_time_written_meanwhile() {
        let conn = memory();
        let a = started_task(&conn, "A [1m]");
        expire_timers(&conn, T0 + MIN).unwrap();
        // Llegó a cero durante la edición: se conservan lo escrito por los dos y la cuenta.
        edit(&conn, a, "A editada [1m]", Some("A [1m]"), false, true, T0 + 70 * SEC);
        assert_eq!((text(&conn, a).as_str(), started(&conn, a)), ("A editada [1m>1m]", Some(T0 + MIN)));
        // Y también al completarla a la vez.
        edit(&conn, a, "A editada [2m]", Some("A editada [1m]"), true, false, T0 + 100 * SEC);
        assert_eq!(text(&conn, a), "A editada [2m>1m40s]");
        // El usuario lo cambió: vale lo suyo, también si lo quita.
        edit(&conn, a, "A editada [2m>5s]", Some("A editada [2m]"), false, false, T0);
        assert_eq!(text(&conn, a), "A editada [2m>5s]");
        edit(&conn, a, "A editada [2m]", Some("A editada [2m>5s]"), false, false, T0);
        assert_eq!(text(&conn, a), "A editada [2m]");
        // Reiniciado mientras se editaba: sigue reiniciado.
        edit(&conn, a, "B [2m>5s]", Some("A editada [2m>5s]"), false, false, T0);
        assert_eq!(text(&conn, a), "B [2m]");
        // Con la etiqueta quitada mientras, la que envía el usuario es nueva.
        edit(&conn, a, "B", None, false, false, T0);
        edit(&conn, a, "B [2m>5s]", Some("B [2m>5s]"), false, false, T0);
        assert_eq!(text(&conn, a), "B [2m>5s]");
        // Sin `base_text` (la API), el que llega es el que se guarda.
        edit(&conn, a, "B [2m]", None, false, false, T0);
        assert_eq!(text(&conn, a), "B [2m]");
    }

    /// El tiempo transcurrido no hace distinta a una tarea.
    #[test]
    fn duplicates_ignore_elapsed() {
        let conn = memory();
        let a = started_task(&conn, "Informe [30m]");
        pause_timer(&conn, a, T0 + 5 * MIN).unwrap();
        for text in ["informe [30m]", "Informe [30m>5m]", "Informe [30m>1h]", "Informe [ 30M ]"] {
            assert_eq!(add(&conn, DAY, text, None), Err(MoveError::Duplicate), "{text}");
            assert_eq!(same_text(&conn, DAY, text, None).unwrap(), Some(a));
        }
        // Con otra duración u otro temporizador, sí es otra.
        let b = add(&conn, DAY, "Informe [45m]", None).unwrap().id;
        add(&conn, DAY, "Informe [>]", None).unwrap();
        let edit = |text| update_in(&conn, b, Edit { text, base_text: None, done: false, in_progress: false }, T0);
        assert_eq!(edit("Informe [30m>2m]"), Err(MoveError::Duplicate));
        assert_eq!(edit("Informe [>9m]"), Err(MoveError::Duplicate));
        assert_eq!(edit("Informe [45m>2m]"), Ok(()));
    }

    /// Mover al importar: el temporizador se va con la tarea y sigue en marcha.
    #[test]
    fn import_moves_a_running_timer() {
        let mut conn = memory();
        let to = "2026-12-24";
        let p = add(&conn, DAY, "P", None).unwrap().id;
        let a = add(&conn, DAY, "A [30m>5m]", Some(p)).unwrap().id;
        start_timer(&conn, a, T0).unwrap();
        let imported = super::import_pending(&mut conn, DAY, to, T0 + MIN).unwrap();
        assert_eq!(imported, Imported { count: 2, paused: None });
        let moved = at(&conn, a, T0 + MIN);
        assert_eq!((moved.date.as_str(), moved.text.as_str(), moved.in_progress), (to, "A [30m>5m]", true));
        assert_eq!((started(&conn, a), timer(&conn, a, T0 + MIN).1), (Some(T0), 360));
    }

    /// Copiar al importar (una madre con hijas hechas): se pausa antes, y la copia lleva el tiempo.
    #[test]
    fn import_copies_a_paused_timer() {
        let mut conn = memory();
        let to = "2026-12-24";
        let a = started_task(&conn, "A [30m]");
        let kid = add(&conn, DAY, "Hecha", Some(a)).unwrap().id;
        update(&conn, kid, "Hecha", true, false).unwrap();
        let imported = super::import_pending(&mut conn, DAY, to, T0 + 723 * SEC).unwrap();
        assert_eq!(imported, Imported { count: 1, paused: Some(a) });
        let original = at(&conn, a, T0);
        assert_eq!((original.text.as_str(), original.done, original.date.as_str()), ("A [30m>12m3s]", true, DAY));
        let copy = &list(&conn, to).unwrap()[0];
        assert_eq!((copy.text.as_str(), copy.done, copy.in_progress), ("A [30m>12m3s]", false, true));
        assert_eq!(copy.timer_state(), Some(TimerState::Paused));
        assert!(running_timers(&conn).unwrap().is_empty());
    }

    /// Fusionar al importar: se pausan las dos y queda el mayor tiempo, esté donde esté.
    #[test]
    fn import_merges_timers() {
        let to = "2026-12-24";
        // (en `to`, en `from`, cuál corre, esperado): corre 10 minutos.
        for (there, here, running, expected) in [
            ("a [30m>20m]", "A [30m]", Some("here"), "a [30m>20m]"),
            ("a [30m>5m]", "A [30m]", Some("here"), "a [30m>10m]"),
            ("a [30m]", "A [30m>5m]", Some("there"), "a [30m>10m]"),
            ("a [30m]", "A [30m>15m]", Some("there"), "a [30m>15m]"),
            ("a [>1m]", "A [>2m]", None, "a [>2m]"),
            ("a [>2m]", "A [>1m]", None, "a [>2m]"),
            ("a [>]", "A [>]", None, "a [>]"),
        ] {
            for with_done_kid in [false, true] {
                let mut conn = memory();
                let target = add(&conn, to, there, None).unwrap().id;
                let source = add(&conn, DAY, here, None).unwrap().id;
                if with_done_kid {
                    let kid = add(&conn, DAY, "Hecha", Some(source)).unwrap().id;
                    update(&conn, kid, "Hecha", true, false).unwrap();
                }
                if let Some(which) = running {
                    start_timer(&conn, if which == "here" { source } else { target }, T0).unwrap();
                }
                let imported = super::import_pending(&mut conn, DAY, to, T0 + 10 * MIN).unwrap();
                assert_eq!(text(&conn, target), expected, "{there} + {here}");
                assert!(running_timers(&conn).unwrap().is_empty());
                let paused = match running {
                    // La original sigue en `from`, como contexto: es ella la que se ha pausado.
                    Some("here") if with_done_kid => Some(source),
                    Some(_) => Some(target),
                    None => None,
                };
                assert_eq!(imported.paused, paused, "{there} + {here}");
                assert_eq!(list(&conn, to).unwrap().iter().filter(|t| t.text.starts_with(['a', 'A'])).count(), 1);
            }
        }
    }

    /// Que una hija completada ponga en curso a su madre no toca el temporizador de la madre.
    #[test]
    fn a_done_child_does_not_touch_its_parents_timer() {
        let conn = memory();
        let a = add(&conn, DAY, "A [30m]", None).unwrap().id;
        let b = add(&conn, DAY, "B [30m]", Some(a)).unwrap().id;
        start_timer(&conn, b, T0).unwrap();
        edit(&conn, b, "B [30m]", None, true, false, T0 + MIN);
        assert!(at(&conn, a, T0).in_progress && started(&conn, a).is_none());
        let c = add(&conn, DAY, "C", Some(a)).unwrap().id;
        start_timer(&conn, a, T0).unwrap();
        edit(&conn, c, "C", None, true, false, T0 + MIN);
        assert_eq!((started(&conn, a), text(&conn, a).as_str()), (Some(T0), "A [30m]"));
        // Eliminar la que corre no deja nada en marcha.
        delete(&conn, a).unwrap();
        assert!(running_timers(&conn).unwrap().is_empty());
    }
}
