//! Capa común de operaciones: la usan los comandos de la interfaz (`lib.rs`) y la API
//! (`api.rs`), para que un cambio haga lo mismo venga de donde venga.
//!
//! Cada operación recibe su origen (`Source`). Si el cambio no viene de la interfaz, se le
//! avisa (`tasks-changed` y `note-changed`, con `{ date }`) para que recargue el día que
//! muestra; `date: null` en `tasks-changed` es que puede haber cambiado cualquier día (al
//! activar o cancelar una recurrencia cambian las copias de varios días).
//!
//! Las operaciones también emiten los eventos de los hooks (`hooks.rs`), vengan de donde
//! vengan, con su `source`. Solo se preparan si hay algún hook (`Notify::listening`).
//!
//! Tras cada cambio de tareas, también de la interfaz, se despierta al planificador de los
//! temporizadores y las horas (`Notify::tasks_written`, ver `reminders.rs`).

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Mutex, MutexGuard},
};

use chrono::{Days, Local, NaiveDate, NaiveTime, TimeZone};
use rusqlite::{Connection, Transaction};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    hooks::{Event, Hooks},
    i18n::I18n,
    notes,
    notices::{self, Notice, Reason},
    recurrence::{self, Frequency},
    reminders::Reminders,
    tags,
    tasks::{self, MoveError, Task, TimerState},
};

/// Como mucho, días de un rango o de una lista de fechas (notas, marcas, previstas).
pub const MAX_DAYS: u64 = 92;
/// Caracteres de contenido por respuesta de `notes`, salvo que se pidan menos.
pub const MAX_NOTE_CHARS: usize = 200_000;
/// Clave de `app_state` en `tareas.db`: el último día que ha visto la aplicación.
const LAST_DAY: &str = "lastDay";
/// Clave de `app_state`: el instante, en ms desde epoch, hasta el que ya se han mirado las horas
/// de las tareas (`due_tasks`).
const REMINDED_UNTIL: &str = "remindedUntil";
/// Un cero de hace más se escribe igual, pero sin `task.timerExpired`, y una hora de hace más no
/// da `task.due`; tampoco avisan. La aplicación estaba cerrada o el equipo suspendido.
const LATE: i64 = 5 * 60 * 1000;

pub struct Store {
    pub notes: notes::NoteFiles,
    pub db: Mutex<Connection>,
    /// Comprobar y escribir una nota debe ser indivisible.
    pub notes_lock: Mutex<()>,
}

impl Store {
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn notes_guard(&self) -> MutexGuard<'_, ()> {
        self.notes_lock.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// Los `///` de los tipos que salen por la API van en inglés: son sus descripciones en la
// especificación OpenAPI (`docs/openapi.json`).
/// An error. `message` is in the app's language; `code` tells what happened without
/// depending on the text (it's also the key of the text, `error.<code>`).
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct Error {
    /// `taskMissing`, `duplicateTask`, `noteConflict`…
    #[schema(value_type = String)]
    pub code: &'static str,
    pub message: String,
}

pub type Res<T> = Result<T, Error>;

/// De dónde viene un cambio: lo reciben los hooks en `source`.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Ui,
    Api,
    Mcp,
    /// Lo que hace la aplicación por sí sola, como las tareas recursivas o el cambio de día.
    System,
    /// Un hook que llama a la API con `X-GNotes-Source: hook`.
    Hook,
}

impl Source {
    /// Como se escribe en `match.source` de `hooks.json`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ui" => Some(Self::Ui),
            "api" => Some(Self::Api),
            "mcp" => Some(Self::Mcp),
            "system" => Some(Self::System),
            "hook" => Some(Self::Hook),
            _ => None,
        }
    }
}

/// Qué ha cambiado fuera de la interfaz.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Tareas del día; `None`, de cualquier día.
    Tasks(Option<String>),
    Note(String),
}

pub trait Notify {
    fn changed(&self, change: Change);
    /// Si hay algún hook: si no, no se preparan los eventos.
    fn listening(&self) -> bool {
        false
    }
    fn event(&self, _event: Event) {}
    /// Se han escrito tareas, venga el cambio de donde venga.
    fn tasks_written(&self) {}
    /// Toca un aviso de Windows.
    fn notice(&self, _notice: Notice) {}
}

#[derive(Serialize, Clone)]
struct DatePayload {
    date: Option<String>,
}

impl Notify for AppHandle {
    fn changed(&self, change: Change) {
        let result = match change {
            Change::Tasks(date) => self.emit("tasks-changed", DatePayload { date }),
            Change::Note(date) => self.emit("note-changed", DatePayload { date: Some(date) }),
        };
        if let Err(e) = result {
            eprintln!("{e}");
        }
    }

    fn listening(&self) -> bool {
        self.try_state::<Hooks>().is_some_and(|h| h.listening())
    }

    fn event(&self, event: Event) {
        if let Some(hooks) = self.try_state::<Hooks>() {
            hooks.emit(event);
        }
    }

    fn tasks_written(&self) {
        if let Some(reminders) = self.try_state::<Reminders>() {
            reminders.wake();
        }
    }

    fn notice(&self, notice: Notice) {
        notices::show(self, &notice);
    }
}

/// Lo que se le pide al temporizador de una tarea.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimerAction {
    Start,
    Pause,
    Reset,
}

/// La madre de una tarea, al crearla o moverla.
#[derive(Debug, Clone, PartialEq)]
pub enum ParentRef {
    /// Primer nivel.
    Root,
    Id(i64),
    /// Por su texto, único en el día; si no existe, se crea.
    Text(String),
}

/// The parent of a task, and whether it was created for it (by `parentText`).
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct ParentResult {
    pub task: Task,
    pub created: bool,
}

#[derive(Debug, Default)]
pub struct NewTask {
    pub text: String,
    pub parent: Option<ParentRef>,
    pub frequency: Option<Frequency>,
}

/// Cambio parcial de una tarea: lo que es `None` se queda como está.
#[derive(Debug, Default)]
pub struct TaskPatch {
    pub text: Option<String>,
    pub done: Option<bool>,
    pub in_progress: Option<bool>,
    pub parent: Option<ParentRef>,
}

/// The new task and its parent (`null` at the top level).
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Created {
    pub task: Task,
    pub parent: Option<ParentResult>,
}

/// The changed task.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Patched {
    pub task: Task,
    /// Only if `parentId` or `parentText` was sent; `null` is the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<ParentResult>)]
    pub parent: Option<Option<ParentResult>>,
}

/// A task with its subtasks, in nested lists.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct TaskNode {
    #[serde(flatten)]
    pub task: Task,
    #[schema(no_recursion)]
    pub children: Vec<TaskNode>,
}

/// What a day has.
#[derive(Serialize, Debug, Default, utoipa::ToSchema)]
pub struct DayMark {
    pub pending: i64,
    pub done: i64,
    /// It has a non-empty note.
    pub note: bool,
    /// Recurring tasks planned (only on days after today).
    pub planned: usize,
}

/// The note of a day.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Note {
    pub date: String,
    pub content: String,
    /// Hash of the content, for `If-Match`.
    pub etag: String,
}

/// Qué días pide `notes`.
pub enum Dates {
    Range(String, String),
    List(Vec<String>),
}

/// Several notes, by ascending date.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct NotesPage {
    pub notes: Vec<Note>,
    /// Days of the request without a note (before `next`).
    pub missing: Vec<String>,
    /// Where to go on from if not all of them fit; `null` when done.
    pub next: Option<String>,
}

/// La fecha local de un instante en ms desde epoch.
fn date_at(ms: i64) -> Option<String> {
    Local.timestamp_millis_opt(ms).earliest().map(|t| t.date_naive().to_string())
}

/// La hora de una tarea y cuándo toca avisar de ella, en ms desde epoch.
struct Due {
    time: i64,
    notice: i64,
}

/// Horas locales, y en un tramo la del principio. Una que no existe por el cambio de hora se
/// omite; de una repetida vale la primera. El aviso no se adelanta al día de la tarea: el de
/// `[0:05 !10m]` sale a las 0:00.
fn due(date: &str, time: &tags::Time) -> Option<Due> {
    let date: NaiveDate = date.parse().ok()?;
    let at = |time: NaiveTime| Local.from_local_datetime(&date.and_time(time)).earliest().map(|t| t.timestamp_millis());
    let start = at(NaiveTime::parse_from_str(&time.start, "%H:%M").ok()?)?;
    let early = start - i64::from(time.notify_before.unwrap_or(0)) * 60_000;
    Some(Due { time: start, notice: at(NaiveTime::MIN).map_or(early, |midnight| early.max(midnight)) })
}

/// Hoy, con la fecha local.
pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Lista en árbol a partir de la plana. Una tarea cuya madre no está va al primer nivel.
pub fn task_tree(list: Vec<Task>) -> Vec<TaskNode> {
    let ids: std::collections::HashSet<i64> = list.iter().map(|t| t.id).collect();
    let mut children: HashMap<Option<i64>, Vec<Task>> = HashMap::new();
    for t in list {
        children.entry(t.parent_id.filter(|p| ids.contains(p))).or_default().push(t);
    }
    fn build(parent: Option<i64>, children: &mut HashMap<Option<i64>, Vec<Task>>) -> Vec<TaskNode> {
        let kids = children.remove(&parent).unwrap_or_default();
        kids.into_iter()
            .map(|task| {
                let id = task.id;
                TaskNode { task, children: build(Some(id), children) }
            })
            .collect()
    }
    build(None, &mut children)
}

pub struct Ops<'a> {
    store: &'a Store,
    i18n: &'a I18n,
    notify: &'a dyn Notify,
    source: Source,
}

impl<'a> Ops<'a> {
    pub fn new(store: &'a Store, i18n: &'a I18n, notify: &'a dyn Notify, source: Source) -> Self {
        Self { store, i18n, notify, source }
    }

    /// La interfaz ya se actualiza sola con lo que hace ella.
    fn announce(&self, change: Change) {
        if matches!(change, Change::Tasks(_)) {
            self.notify.tasks_written();
        }
        if self.source != Source::Ui {
            self.notify.changed(change);
        }
    }

    // --- Eventos de los hooks ---

    fn listening(&self) -> bool {
        self.notify.listening()
    }

    /// Emite un evento con el origen de la operación.
    fn emit(&self, name: &'static str, data: Value) {
        if self.listening() {
            self.notify.event(Event::new(name, self.source, data));
        }
    }

    /// Las tareas del día, para comparar antes y después de un cambio; `None` sin hooks.
    fn snapshot(&self, conn: &Connection, date: &str) -> Res<Option<Vec<Task>>> {
        if !self.listening() {
            return Ok(None);
        }
        tasks::list(conn, date).map(Some).map_err(|e| self.db_err(e))
    }

    /// Lo que ha cambiado en las tareas de un día: `task.created` de las nuevas (por id, así
    /// que la madre va antes que la hija) y `task.updated` de las que han cambiado de texto o
    /// de estado, empezando por `first`. Así salen también las madres que se ponen en curso
    /// al completar una hija.
    fn task_events(&self, before: &[Task], after: &[Task], first: Option<i64>) {
        let old: HashMap<i64, &Task> = before.iter().map(|t| (t.id, t)).collect();
        let mut created: Vec<&Task> = after.iter().filter(|t| !old.contains_key(&t.id)).collect();
        created.sort_by_key(|t| t.id);
        for task in created {
            self.emit("task.created", json!({ "task": task }));
        }
        let mut changed: Vec<(&Task, &Task)> = after.iter().filter_map(|t| old.get(&t.id).map(|o| (*o, t))).collect();
        changed.sort_by_key(|(_, t)| Some(t.id) != first);
        for (old, new) in changed {
            self.task_changed(old, new, false);
        }
    }

    /// `task_updated` y, si ha cambiado, el evento del temporizador. `reset`: se ha pedido
    /// reiniciarlo, que con uno en marcha no se distingue de pausarlo.
    fn task_changed(&self, old: &Task, new: &Task, reset: bool) {
        self.task_updated(old, new);
        let (was, is) = (old.timer_state(), new.timer_state());
        let running = Some(TimerState::Running);
        let name = match (was == running, is == running) {
            (false, true) => "task.timerStarted",
            (true, false) if !reset => "task.timerPaused",
            (true, false) => "task.timerReset",
            // También si se quita lo transcurrido editando el texto.
            (false, false) if was == Some(TimerState::Paused) && is == Some(TimerState::Idle) => "task.timerReset",
            _ => return,
        };
        self.emit(name, json!({ "task": new }));
    }

    /// `task.updated` con lo que ha cambiado y, si cambió el estado, el evento del estado nuevo.
    fn task_updated(&self, old: &Task, new: &Task) {
        let mut changes = serde_json::Map::new();
        if old.text != new.text {
            changes.insert("text".into(), json!([old.text, new.text]));
        }
        if old.done != new.done {
            changes.insert("done".into(), json!([old.done, new.done]));
        }
        if old.in_progress != new.in_progress {
            changes.insert("inProgress".into(), json!([old.in_progress, new.in_progress]));
        }
        if changes.is_empty() {
            return;
        }
        self.emit("task.updated", json!({ "task": new, "changes": changes }));
        let state = |t: &Task| match (t.done, t.in_progress) {
            (true, _) => "task.completed",
            (false, true) => "task.started",
            (false, false) => "task.reopened",
        };
        if state(old) != state(new) {
            self.emit(state(new), json!({ "task": new }));
        }
    }

    /// `task.moved` si la tarea ha cambiado de madre o de posición entre sus hermanas.
    fn task_moved(&self, before: &[Task], after: &[Task], id: i64) {
        let place = |list: &[Task]| -> Option<(Option<i64>, usize)> {
            let task = list.iter().find(|t| t.id == id)?;
            let index = list.iter().filter(|t| t.parent_id == task.parent_id).position(|t| t.id == id)?;
            Some((task.parent_id, index))
        };
        let (Some(from), Some(to), Some(task)) = (place(before), place(after), after.iter().find(|t| t.id == id)) else {
            return;
        };
        if from != to {
            self.emit(
                "task.moved",
                json!({
                    "task": task,
                    "from": { "parentId": from.0, "index": from.1 },
                    "to": { "parentId": to.0, "index": to.1 },
                }),
            );
        }
    }

    /// Una nota escrita con otro contenido: `note.created` si no existía, y `note.saved`,
    /// que `hooks.rs` agrupa.
    fn note_events(&self, date: &str, created: bool) {
        if !self.listening() {
            return;
        }
        let path = self.store.notes.path_for(date).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if created {
            self.emit("note.created", json!({ "date": date, "path": path }));
        }
        self.emit("note.saved", json!({ "date": date, "path": path }));
    }

    // --- Errores ---

    pub fn err(&self, code: &'static str, args: &[(&str, &str)]) -> Error {
        Error { code, message: self.i18n.tr(&format!("error.{code}"), args) }
    }

    fn db_err(&self, e: rusqlite::Error) -> Error {
        self.err("database", &[("error", &e.to_string())])
    }

    fn note_err(&self, e: notes::NoteError) -> Error {
        match e {
            notes::NoteError::InvalidDate(date) => self.err("invalidDate", &[("date", &date)]),
            notes::NoteError::Read(e) => self.err("readNote", &[("error", &e.to_string())]),
            notes::NoteError::Save(e) => self.err("saveNote", &[("error", &e.to_string())]),
        }
    }

    fn clean<'t>(&self, text: &'t str) -> Res<&'t str> {
        match text.trim() {
            "" => Err(self.err("emptyTask", &[])),
            text => Ok(text),
        }
    }

    fn duplicate(&self, text: &str) -> Error {
        self.err("duplicateTask", &[("text", text.trim())])
    }

    /// Errores de `tasks::add`: todos se refieren a la madre o al texto.
    fn add_err(&self, e: MoveError, text: &str) -> Error {
        match e {
            MoveError::NotFound => self.err("parentMissing", &[]),
            MoveError::Invalid => self.err("parentOtherDay", &[]),
            MoveError::Duplicate => self.duplicate(text),
            MoveError::Db(e) => self.db_err(e),
        }
    }

    fn update_err(&self, e: MoveError, text: &str) -> Error {
        match e {
            MoveError::NotFound => self.err("taskMissing", &[]),
            MoveError::Duplicate => self.duplicate(text),
            MoveError::Invalid => self.err("invalidChange", &[]),
            MoveError::Db(e) => self.db_err(e),
        }
    }

    fn move_err(&self, e: MoveError) -> Error {
        match e {
            MoveError::NotFound => self.err("taskMissing", &[]),
            MoveError::Invalid => self.err("moveIntoItself", &[]),
            MoveError::Duplicate => self.err("duplicateText", &[]),
            MoveError::Db(e) => self.db_err(e),
        }
    }

    fn recurrence_err(&self, e: MoveError) -> Error {
        match e {
            MoveError::Db(e) => self.db_err(e),
            MoveError::NotFound => self.err("taskMissing", &[]),
            _ => self.err("invalidChange", &[]),
        }
    }

    // --- Fechas ---

    /// `AAAA-MM-DD`, `today`, `yesterday` o `tomorrow`, como `AAAA-MM-DD`.
    pub fn date(&self, text: &str) -> Res<String> {
        let today = today();
        let day = match text {
            "today" => Some(today),
            "yesterday" => today.pred_opt(),
            "tomorrow" => today.succ_opt(),
            _ => return notes::parse_date(text).map(|d| d.to_string()).map_err(|e| self.note_err(e)),
        };
        day.map(|d| d.to_string()).ok_or_else(|| self.err("invalidDate", &[("date", text)]))
    }

    /// Las fechas de `from` a `to`, como mucho `MAX_DAYS`.
    pub fn range(&self, from: &str, to: &str) -> Res<(NaiveDate, NaiveDate)> {
        let (from, to) = (self.date(from)?, self.date(to)?);
        let (Ok(from), Ok(to)) = (notes::parse_date(&from), notes::parse_date(&to)) else {
            return Err(self.err("invalidRange", &[]));
        };
        if from > to || (to - from).num_days() as u64 >= MAX_DAYS {
            return Err(self.err("invalidRange", &[]));
        }
        Ok((from, to))
    }

    pub fn timer_action(&self, text: &str) -> Res<TimerAction> {
        match text {
            "start" => Ok(TimerAction::Start),
            "pause" => Ok(TimerAction::Pause),
            "reset" => Ok(TimerAction::Reset),
            _ => Err(self.err("invalidTimerAction", &[("action", text)])),
        }
    }

    pub fn frequency(&self, text: &str) -> Res<Frequency> {
        Frequency::parse(text).ok_or_else(|| self.err("invalidFrequency", &[("frequency", text)]))
    }

    /// `parentId` y `parentText` de una petición: una de las dos o ninguna.
    /// `parent_id` es `Some(None)` si llegó `null` (primer nivel).
    pub fn parent_ref(&self, parent_id: Option<Option<i64>>, parent_text: Option<String>) -> Res<Option<ParentRef>> {
        match (parent_id, parent_text) {
            (Some(_), Some(_)) => Err(self.err("parentConflict", &[])),
            (Some(None), None) => Ok(Some(ParentRef::Root)),
            (Some(Some(id)), None) => Ok(Some(ParentRef::Id(id))),
            (None, Some(text)) => Ok(Some(ParentRef::Text(self.clean(&text)?.to_string()))),
            (None, None) => Ok(None),
        }
    }

    // --- Notas ---

    pub fn read_note(&self, date: &str) -> Res<Option<String>> {
        self.store.notes.read(date).map_err(|e| self.note_err(e))
    }

    /// Guarda solo si el archivo sigue siendo `base`; `false` si ha cambiado.
    pub fn write_note(&self, date: &str, content: &str, base: Option<&str>) -> Res<bool> {
        let _guard = self.store.notes_guard();
        // Solo con hooks: para saber si se ha creado o si el contenido ha cambiado.
        let current = if self.listening() { Some(self.read_note(date)?) } else { None };
        let written = self.store.notes.write(date, content, base).map_err(|e| self.note_err(e))?;
        if written {
            self.announce(Change::Note(date.to_string()));
            if let Some(current) = current
                && current.as_deref() != Some(content)
            {
                self.note_events(date, current.is_none());
            }
        }
        Ok(written)
    }

    pub fn note(&self, date: &str) -> Res<Note> {
        let date = self.date(date)?;
        match self.read_note(&date)? {
            Some(content) => Ok(Note { etag: notes::etag(&content), date, content }),
            None => Err(self.err("noteMissing", &[("date", &date)])),
        }
    }

    /// Sustituye la nota. Con `if_match`, solo si su contenido actual tiene ese etag.
    pub fn replace_note(&self, date: &str, content: &str, if_match: Option<&str>) -> Res<String> {
        let date = self.date(date)?;
        let _guard = self.store.notes_guard();
        let current = self.read_note(&date)?;
        if let Some(tag) = if_match
            && current.as_deref().map(notes::etag).as_deref() != Some(tag)
        {
            return Err(self.err("noteConflict", &[("date", &date)]));
        }
        if current.as_deref() != Some(content) {
            self.store.notes.replace(&date, content).map_err(|e| self.note_err(e))?;
            self.note_events(&date, current.is_none());
            self.announce(Change::Note(date));
        }
        Ok(notes::etag(content))
    }

    /// Añade `text` al final, en una línea nueva; crea la nota si no existe.
    pub fn append_note(&self, date: &str, text: &str) -> Res<String> {
        let date = self.date(date)?;
        let _guard = self.store.notes_guard();
        let current = self.read_note(&date)?;
        let content = notes::appended(current.as_deref(), text);
        if current.as_deref() != Some(content.as_str()) {
            self.store.notes.replace(&date, &content).map_err(|e| self.note_err(e))?;
            self.note_events(&date, current.is_none());
            self.announce(Change::Note(date));
        }
        Ok(notes::etag(&content))
    }

    /// Varias notas por fecha ascendente, hasta unos `max_chars` caracteres de contenido.
    /// Una nota no se corta: si no cabe, la página termina antes y `next` dice dónde seguir.
    pub fn notes(&self, dates: Dates, max_chars: Option<usize>) -> Res<NotesPage> {
        let mut days: Vec<String> = match dates {
            Dates::Range(from, to) => {
                let (mut day, to) = self.range(&from, &to)?;
                let mut days = Vec::new();
                while day <= to {
                    days.push(day.to_string());
                    day = day + Days::new(1);
                }
                days
            }
            Dates::List(list) => {
                if list.is_empty() || list.len() as u64 > MAX_DAYS {
                    return Err(self.err("invalidRange", &[]));
                }
                list.iter().map(|d| self.date(d.trim())).collect::<Res<_>>()?
            }
        };
        days.sort();
        days.dedup();
        let max = max_chars.unwrap_or(MAX_NOTE_CHARS).min(MAX_NOTE_CHARS);
        let mut page = NotesPage { notes: Vec::new(), missing: Vec::new(), next: None };
        let mut total = 0;
        for date in days {
            let Some(content) = self.read_note(&date)? else {
                page.missing.push(date);
                continue;
            };
            let size = content.chars().count();
            if !page.notes.is_empty() && total + size > max {
                page.next = Some(date);
                break;
            }
            total += size;
            page.notes.push(Note { etag: notes::etag(&content), date, content });
        }
        Ok(page)
    }

    // --- Tareas ---

    pub fn list_tasks(&self, date: &str) -> Res<Vec<Task>> {
        let date = self.date(date)?;
        tasks::list(&self.store.db(), &date).map_err(|e| self.db_err(e))
    }

    pub fn task(&self, id: i64) -> Res<Task> {
        tasks::get(&self.store.db(), id).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]))
    }

    /// Madre de una tarea del día `date`. Por texto, si no existe se crea al final del
    /// primer nivel; si además se va a mover ahí la tarea `moving` y es recursiva, la madre
    /// nueva pasa a alojarla (`recurrence::host_for`). Devuelve la madre y si se ha creado.
    fn resolve_parent(&self, tx: &Transaction, date: &str, parent: &ParentRef, moving: Option<i64>) -> Res<(Option<i64>, bool)> {
        let inside = |id: i64| -> Res<bool> {
            match moving {
                Some(m) => Ok(tasks::subtree(tx, m).map_err(|e| self.db_err(e))?.contains(&id)),
                None => Ok(false),
            }
        };
        match parent {
            ParentRef::Root => Ok((None, false)),
            ParentRef::Id(id) => {
                let Some(p) = tasks::get(tx, *id).map_err(|e| self.db_err(e))? else {
                    return Err(self.err("parentMissing", &[]));
                };
                if p.date != date {
                    return Err(self.err("parentOtherDay", &[]));
                }
                if inside(p.id)? {
                    return Err(self.err("moveIntoItself", &[]));
                }
                Ok((Some(p.id), false))
            }
            ParentRef::Text(text) => {
                let text = self.clean(text)?;
                if let Some(id) = tasks::same_text(tx, date, text, None).map_err(|e| self.db_err(e))? {
                    if inside(id)? {
                        return Err(self.err("moveIntoItself", &[]));
                    }
                    return Ok((Some(id), false));
                }
                let created = tasks::add(tx, date, text, None).map_err(|e| self.add_err(e, text))?;
                if let Some(child) = moving {
                    recurrence::host_for(tx, created.id, child).map_err(|e| self.db_err(e))?;
                }
                Ok((Some(created.id), true))
            }
        }
    }

    fn parent_result(&self, parent: Option<(Option<i64>, bool)>) -> Res<Option<Option<ParentResult>>> {
        let Some((id, created)) = parent else { return Ok(None) };
        let Some(id) = id else { return Ok(Some(None)) };
        Ok(Some(Some(ParentResult { task: self.task(id)?, created })))
    }

    /// Crea una tarea al final del primer nivel o de las hijas de su madre. Con `frequency`
    /// la hace recursiva a la vez, como `set_recurrence` con hoy. Todo o nada.
    pub fn create_task(&self, date: &str, new: NewTask) -> Res<Created> {
        let date = self.date(date)?;
        let text = self.clean(&new.text)?;
        let today = today().to_string();
        let (id, parent, snapshots, rule) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            let before = self.snapshot(&tx, &date)?;
            let (parent, created) = self.resolve_parent(&tx, &date, new.parent.as_ref().unwrap_or(&ParentRef::Root), None)?;
            let task = tasks::add(&tx, &date, text, parent).map_err(|e| self.add_err(e, text))?;
            if let Some(frequency) = new.frequency {
                recurrence::set_in(&tx, task.id, frequency, &today).map_err(|e| self.recurrence_err(e))?;
            }
            let after = self.snapshot(&tx, &date)?;
            let rule = match new.frequency {
                Some(_) if self.listening() => recurrence::rule_of_task(&tx, task.id).map_err(|e| self.db_err(e))?,
                _ => None,
            };
            tx.commit().map_err(|e| self.db_err(e))?;
            (task.id, parent.map(|p| (Some(p), created)), before.zip(after), rule)
        };
        self.announce(Change::Tasks(Some(date.clone())));
        if new.frequency.is_some() && date != today {
            self.announce(Change::Tasks(Some(today)));
        }
        if let Some((before, after)) = &snapshots {
            self.task_events(before, after, None);
        }
        if let Some((rule, frequency)) = rule {
            self.emit("recurrence.set", json!({ "taskId": id, "ruleId": rule, "frequency": frequency }));
        }
        Ok(Created { task: self.task(id)?, parent: self.parent_result(parent)?.flatten() })
    }

    /// La de la interfaz: todos los campos, sin comprobar que `done` e `in_progress` vayan juntos.
    /// `base_text` es el texto que había al empezar a editar (ver `tasks::Edit`).
    /// Devuelve la tarea guardada: la interfaz no sabe sacar las etiquetas del texto, y puede
    /// llevar otro si al completarla se ha escrito el tiempo transcurrido.
    pub fn update_task(&self, id: i64, text: &str, base_text: Option<&str>, done: bool, in_progress: bool) -> Res<Task> {
        let text = self.clean(text)?;
        let (task, snapshots) = {
            let mut db = self.store.db();
            let db = db.transaction().map_err(|e| self.db_err(e))?;
            let date = match self.listening() {
                true => tasks::get(&db, id).map_err(|e| self.db_err(e))?.map(|t| t.date),
                false => None,
            };
            let before = match &date {
                Some(date) => self.snapshot(&db, date)?,
                None => None,
            };
            let edit = tasks::Edit { text, base_text, done, in_progress };
            tasks::update_in(&db, id, edit, tasks::now_ms()).map_err(|e| self.update_err(e, text))?;
            let task = tasks::get(&db, id).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]))?;
            let after = match &date {
                Some(date) => self.snapshot(&db, date)?,
                None => None,
            };
            db.commit().map_err(|e| self.db_err(e))?;
            (task, before.zip(after))
        };
        self.announce(Change::Tasks(None));
        if let Some((before, after)) = &snapshots {
            self.task_events(before, after, Some(id));
        }
        Ok(task)
    }

    /// Cambio parcial. Primero el texto y el estado, luego la madre (al final de sus hijas),
    /// en una sola transacción. Los eventos salen en ese orden: la madre creada, la tarea
    /// cambiada y el movimiento.
    pub fn patch_task(&self, id: i64, patch: TaskPatch) -> Res<Patched> {
        if patch.done == Some(true) && patch.in_progress == Some(true) {
            return Err(self.err("invalidChange", &[]));
        }
        let text = patch.text.as_deref().map(|t| self.clean(t)).transpose()?;
        let (date, parent, snapshots) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            let current = tasks::get(&tx, id).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]))?;
            let before = self.snapshot(&tx, &current.date)?;
            if text.is_some() || patch.done.is_some() || patch.in_progress.is_some() {
                let text = text.unwrap_or(&current.text);
                // Empezar una tarea la reabre; completarla le quita el «en curso».
                let done = patch.done.unwrap_or(current.done && patch.in_progress != Some(true));
                let in_progress = patch.in_progress.unwrap_or(current.in_progress && patch.done != Some(true));
                let edit = tasks::Edit { text, base_text: None, done, in_progress };
                tasks::update_in(&tx, id, edit, tasks::now_ms()).map_err(|e| self.update_err(e, text))?;
            }
            let parent = match &patch.parent {
                Some(parent) => {
                    let (parent, created) = self.resolve_parent(&tx, &current.date, parent, Some(id))?;
                    if parent != current.parent_id {
                        tasks::move_in(&tx, id, parent, usize::MAX).map_err(|e| self.move_err(e))?;
                    }
                    Some((parent, created))
                }
                None => None,
            };
            let after = self.snapshot(&tx, &current.date)?;
            tx.commit().map_err(|e| self.db_err(e))?;
            (current.date, parent, before.zip(after))
        };
        self.announce(Change::Tasks(Some(date)));
        if let Some((before, after)) = &snapshots {
            self.task_events(before, after, Some(id));
            if patch.parent.is_some() {
                self.task_moved(before, after, id);
            }
        }
        Ok(Patched { task: self.task(id)?, parent: self.parent_result(parent)? })
    }

    /// Inicia, pausa o reinicia el temporizador de una tarea y la devuelve. Iniciarlo la pone en
    /// curso y pausa el que hubiera en marcha, que puede ser de otro día. Si no hay nada que
    /// cambiar (iniciar uno en marcha, pausar uno parado), no hace nada.
    pub fn set_timer(&self, id: i64, action: TimerAction) -> Res<Task> {
        let now = tasks::now_ms();
        // Los cambios, en el orden en que salen sus eventos: primero, la que se pausa.
        let (changes, changed) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            let task = |id| tasks::get_at(&tx, id, now).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]));
            let current = task(id)?;
            let Some(state) = current.timer_state() else {
                return Err(self.err("noTimer", &[]));
            };
            let mut before = Vec::new();
            if action == TimerAction::Start && state != TimerState::Running {
                for other in tasks::running_timers(&tx).map_err(|e| self.db_err(e))? {
                    before.push(task(other)?);
                }
            }
            before.push(current);
            let changed = match action {
                TimerAction::Start => tasks::start_timer(&tx, id, now),
                TimerAction::Pause => tasks::pause_timer(&tx, id, now),
                TimerAction::Reset => tasks::reset_timer(&tx, id),
            }
            .map_err(|e| self.db_err(e))?;
            let changes = before
                .into_iter()
                .map(|old| {
                    let new = task(old.id)?;
                    Ok((old, new))
                })
                .collect::<Res<Vec<_>>>()?;
            tx.commit().map_err(|e| self.db_err(e))?;
            (changes, changed)
        };
        if changed {
            let mut dates: Vec<&str> = changes.iter().map(|(_, new)| new.date.as_str()).collect();
            dates.dedup();
            for date in dates {
                self.announce(Change::Tasks(Some(date.to_string())));
            }
            for (old, new) in &changes {
                self.task_changed(old, new, action == TimerAction::Reset);
            }
        }
        changes.into_iter().next_back().map(|(_, task)| task).ok_or_else(|| self.err("taskMissing", &[]))
    }

    /// Trata las cuentas atrás que han llegado a cero (`reminders.rs`) y devuelve cuándo llega la
    /// próxima, en ms desde epoch.
    pub fn expire_timers(&self, now: i64) -> Res<Option<i64>> {
        let (expired, next) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            let running = tasks::running_timers(&tx).map_err(|e| self.db_err(e))?;
            let load = |id| tasks::get_at(&tx, id, now).map_err(|e| self.db_err(e));
            let before = running.into_iter().filter_map(|id| load(id).transpose()).collect::<Res<Vec<_>>>()?;
            let zeros = tasks::expire_timers(&tx, now).map_err(|e| self.db_err(e))?;
            let mut expired = Vec::new();
            for (id, zero) in zeros {
                if let (Some(old), Some(new)) = (before.iter().find(|t| t.id == id), load(id)?) {
                    expired.push((old.clone(), new, zero));
                }
            }
            let next = tasks::next_zero(&tx).map_err(|e| self.db_err(e))?;
            tx.commit().map_err(|e| self.db_err(e))?;
            (expired, next)
        };
        for (old, new, zero) in &expired {
            self.announce(Change::Tasks(Some(new.date.clone())));
            self.task_changed(old, new, false);
            if now - zero <= LATE {
                self.emit("task.timerExpired", json!({ "task": new }));
                if let Some(timer) = &new.tags.timer
                    && timer.notify
                {
                    self.notice(new, Reason::Zero(timer.duration.unwrap_or(0)));
                }
            }
        }
        Ok(next)
    }

    fn notice(&self, task: &Task, reason: Reason) {
        self.notify.notice(Notice { date: task.date.clone(), title: task.title.clone(), reason });
    }

    /// Trata las horas que han llegado de las tareas de hoy sin completar (`reminders.rs`):
    /// `task.due` y, si llevan `!`, el aviso. Devuelve cuándo llega la próxima, en ms desde epoch.
    ///
    /// `scheduled` es lo que devolvió la pasada anterior, o `Some(i64::MIN)` en la primera. Si
    /// aún no ha llegado, no había nada que mirar hasta ahora: una hora ya pasada que aparezca es
    /// de una tarea recién creada, cambiada o reabierta, y no avisa. Si ha llegado, o si es la
    /// primera pasada de la aplicación o del día, se mira desde `remindedUntil`.
    pub fn due_tasks(&self, now: i64, scheduled: Option<i64>) -> Res<Option<i64>> {
        let Some(today) = date_at(now) else { return Ok(None) };
        let (mut due, next) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            // El día no ha empezado: faltan sus copias recursivas. `start_day` vuelve a despertar.
            if tasks::state(&tx, LAST_DAY).map_err(|e| self.db_err(e))?.as_deref() != Some(today.as_str()) {
                return Ok(None);
            }
            let stored: Option<i64> = tasks::state(&tx, REMINDED_UNTIL).map_err(|e| self.db_err(e))?.and_then(|s| s.parse().ok());
            // Si el reloj se ha atrasado, se vuelve a contar desde ahora.
            let until = stored.map_or(now, |s| s.min(now));
            let new_day = date_at(until).as_deref() != Some(today.as_str());
            let from = match scheduled {
                _ if new_day => until,
                Some(at) if at <= now => until.max(at.saturating_sub(1)),
                _ => now,
            };
            let (mut found, mut next) = (Vec::new(), None::<i64>);
            // Solo se escribe si cambia algo, no en cada pasada.
            let mut write = new_day || stored != Some(until);
            for task in tasks::list(&tx, &today).map_err(|e| self.db_err(e))? {
                let Some(at) = task.tags.time.as_ref().filter(|_| !task.done).and_then(|time| due(&today, time)) else {
                    continue;
                };
                if at.notice > now {
                    next = Some(next.map_or(at.notice, |n| n.min(at.notice)));
                } else if at.notice > until {
                    write = true;
                    if at.notice > from && now - at.notice <= LATE {
                        found.push((task, at));
                    }
                }
            }
            if write {
                tasks::set_state(&tx, REMINDED_UNTIL, &now.to_string()).map_err(|e| self.db_err(e))?;
            }
            tx.commit().map_err(|e| self.db_err(e))?;
            (found, next)
        };
        due.sort_by_key(|(_, at)| at.notice);
        for (task, at) in &due {
            let time = Local.timestamp_millis_opt(at.time).earliest().map(|t| t.to_rfc3339());
            self.emit("task.due", json!({ "task": task, "at": time, "minutesBefore": (at.time - at.notice) / 60_000 }));
            if let Some(time) = &task.tags.time
                && time.notify_before.is_some()
            {
                self.notice(task, Reason::Time(time.start.clone()));
            }
        }
        Ok(next)
    }

    /// Coloca la tarea en la posición `index` entre las hijas de su madre (contadas sin ella).
    pub fn move_task(&self, id: i64, parent: &ParentRef, index: usize) -> Res<Option<ParentResult>> {
        let (date, parent, snapshots) = {
            let mut db = self.store.db();
            let tx = db.transaction().map_err(|e| self.db_err(e))?;
            let current = tasks::get(&tx, id).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]))?;
            let before = self.snapshot(&tx, &current.date)?;
            let (parent, created) = self.resolve_parent(&tx, &current.date, parent, Some(id))?;
            tasks::move_in(&tx, id, parent, index).map_err(|e| self.move_err(e))?;
            let after = self.snapshot(&tx, &current.date)?;
            tx.commit().map_err(|e| self.db_err(e))?;
            (current.date, (parent, created), before.zip(after))
        };
        self.announce(Change::Tasks(Some(date)));
        if let Some((before, after)) = &snapshots {
            self.task_events(before, after, None);
            self.task_moved(before, after, id);
        }
        Ok(self.parent_result(Some(parent))?.flatten())
    }

    /// Elimina la tarea y sus subtareas.
    pub fn delete_task(&self, id: i64) -> Res<()> {
        let (task, descendants) = {
            let db = self.store.db();
            let task = tasks::get(&db, id).map_err(|e| self.db_err(e))?.ok_or_else(|| self.err("taskMissing", &[]))?;
            let descendants = match self.listening() {
                true => tasks::subtree(&db, id).map_err(|e| self.db_err(e))?.len().saturating_sub(1),
                false => 0,
            };
            tasks::delete(&db, id).map_err(|e| self.db_err(e))?;
            (task, descendants)
        };
        self.announce(Change::Tasks(Some(task.date.clone())));
        self.emit("task.deleted", json!({ "id": id, "date": task.date, "text": task.text, "descendants": descendants }));
        Ok(())
    }

    pub fn import_pending(&self, from: &str, to: &str) -> Res<usize> {
        let (from, to) = (self.date(from)?, self.date(to)?);
        let tasks::Imported { count, paused } =
            tasks::import_pending(&mut self.store.db(), &from, &to, tasks::now_ms()).map_err(|e| self.db_err(e))?;
        if count > 0 || paused.is_some() {
            self.announce(Change::Tasks(Some(from.clone())));
            self.announce(Change::Tasks(Some(to.clone())));
        }
        if count > 0 {
            self.emit("tasks.imported", json!({ "from": from, "to": to, "count": count }));
        }
        if let Some(id) = paused.filter(|_| self.listening()) {
            self.emit("task.timerPaused", json!({ "task": self.task(id)? }));
        }
        Ok(count)
    }

    // --- Recurrencias ---

    pub fn create_recurring(&self, date: &str) -> Res<usize> {
        let date = self.date(date)?;
        let count = recurrence::generate(&mut self.store.db(), &date).map_err(|e| self.db_err(e))?;
        if count > 0 {
            self.announce(Change::Tasks(Some(date.clone())));
            self.emit("recurring.created", json!({ "date": date, "count": count }));
        }
        Ok(count)
    }

    /// Al arrancar y al cambiar de día (`day.rs`): crea las copias recursivas de hoy y, la
    /// primera vez que la aplicación ve el día, emite `day.started` con el último que vio
    /// (`previous`, `null` la primera vez), que se guarda en `tareas.db`.
    pub fn start_day(&self) -> Res<()> {
        let today = today().to_string();
        let recurring = self.create_recurring(&today);
        let previous = {
            let db = self.store.db();
            let previous = tasks::state(&db, LAST_DAY).map_err(|e| self.db_err(e))?;
            if previous.as_deref() == Some(today.as_str()) {
                None
            } else {
                tasks::set_state(&db, LAST_DAY, &today).map_err(|e| self.db_err(e))?;
                Some(previous)
            }
        };
        if let Some(previous) = previous {
            self.emit("day.started", json!({ "date": today, "previous": previous }));
        }
        // Ya están las copias de hoy: el planificador puede mirar sus horas.
        self.notify.tasks_written();
        recurring.map(|_| ())
    }

    pub fn set_recurrence(&self, id: i64, frequency: Frequency, today: &str) -> Res<()> {
        let today = self.date(today)?;
        let rule = {
            let mut db = self.store.db();
            let listening = self.listening();
            let was = match listening {
                true => recurrence::rule_of_task(&db, id).map_err(|e| self.db_err(e))?,
                false => None,
            };
            recurrence::set(&mut db, id, frequency, &today).map_err(|e| self.recurrence_err(e))?;
            match listening && was.is_none() {
                true => recurrence::rule_of_task(&db, id).map_err(|e| self.db_err(e))?,
                false => None,
            }
        };
        self.announce(Change::Tasks(None));
        if let Some((rule, frequency)) = rule {
            self.emit("recurrence.set", json!({ "taskId": id, "ruleId": rule, "frequency": frequency }));
        }
        Ok(())
    }

    pub fn cancel_recurrence(&self, id: i64) -> Res<()> {
        let rule = {
            let mut db = self.store.db();
            let rule = match self.listening() {
                true => recurrence::rule_of_task(&db, id).map_err(|e| self.db_err(e))?,
                false => None,
            };
            recurrence::cancel(&mut db, id).map_err(|e| self.recurrence_err(e))?;
            rule
        };
        self.announce(Change::Tasks(None));
        if let Some((rule, frequency)) = rule {
            self.emit("recurrence.cancelled", json!({ "taskId": id, "ruleId": rule, "frequency": frequency }));
        }
        Ok(())
    }

    /// Como `cancel_recurrence`, a partir de la regla. En `recurrence.cancelled`, `taskId` es
    /// la copia de hoy, o `null` si no hay.
    pub fn cancel_rule(&self, rule: i64) -> Res<()> {
        let summary = {
            let mut db = self.store.db();
            let summary = match self.listening() {
                true => recurrence::rule_summary(&db, rule, &today().to_string()).map_err(|e| self.db_err(e))?,
                false => None,
            };
            recurrence::cancel_rule(&mut db, rule).map_err(|e| match e {
                MoveError::NotFound => self.err("ruleMissing", &[]),
                e => self.recurrence_err(e),
            })?;
            summary
        };
        self.announce(Change::Tasks(None));
        if let Some((frequency, task)) = summary {
            self.emit("recurrence.cancelled", json!({ "taskId": task, "ruleId": rule, "frequency": frequency }));
        }
        Ok(())
    }

    pub fn preview(&self, date: &str, today: &str) -> Res<Vec<recurrence::Planned>> {
        let (date, today) = (self.date(date)?, self.date(today)?);
        recurrence::preview(&self.store.db(), &date, &today).map_err(|e| self.db_err(e))
    }

    pub fn rules(&self, tree: bool) -> Res<Vec<recurrence::RuleInfo>> {
        recurrence::rules(&self.store.db(), &today().to_string(), tree).map_err(|e| self.db_err(e))
    }

    pub fn rule(&self, id: i64) -> Res<recurrence::RuleInfo> {
        recurrence::rule(&self.store.db(), id, &today().to_string())
            .map_err(|e| self.db_err(e))?
            .ok_or_else(|| self.err("ruleMissing", &[]))
    }

    /// Previstas por día, de `from` (por defecto, mañana; nunca hoy ni antes) a `to`.
    pub fn upcoming(&self, from: &str, to: &str) -> Res<BTreeMap<String, Vec<recurrence::Planned>>> {
        let (from, to) = self.range(from, to)?;
        let today = today();
        if from <= today {
            return Err(self.err("invalidRange", &[]));
        }
        let days = recurrence::upcoming(&self.store.db(), &from.to_string(), &to.to_string(), &today.to_string())
            .map_err(|e| self.db_err(e))?;
        Ok(days.into_iter().collect())
    }

    // --- Calendario ---

    pub fn day_marks(&self, from: &str, to: &str, today: &str) -> Res<BTreeMap<String, DayMark>> {
        let (from, to, today) = (self.date(from)?, self.date(to)?, self.date(today)?);
        let mut marks: BTreeMap<String, DayMark> = BTreeMap::new();
        for date in self.store.notes.dates_with_note(&from, &to).map_err(|e| self.note_err(e))? {
            marks.entry(date).or_default().note = true;
        }
        let db = self.store.db();
        for c in tasks::counts(&db, &from, &to).map_err(|e| self.db_err(e))? {
            let mark = marks.entry(c.date).or_default();
            mark.pending = c.pending;
            mark.done = c.done;
        }
        for (date, count) in recurrence::planned_counts(&db, &from, &to, &today).map_err(|e| self.db_err(e))? {
            marks.entry(date).or_default().planned = count;
        }
        Ok(marks)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct Recorder(RefCell<Vec<Change>>, RefCell<Vec<Event>>, std::cell::Cell<usize>, RefCell<Vec<Notice>>);

    impl Notify for Recorder {
        fn changed(&self, change: Change) {
            self.0.borrow_mut().push(change);
        }

        fn listening(&self) -> bool {
            true
        }

        fn event(&self, event: Event) {
            self.1.borrow_mut().push(event);
        }

        fn tasks_written(&self) {
            self.2.set(self.2.get() + 1);
        }

        fn notice(&self, notice: Notice) {
            self.3.borrow_mut().push(notice);
        }
    }

    impl Recorder {
        /// Los eventos recibidos desde la última vez, por nombre.
        fn names(&self) -> Vec<&'static str> {
            self.1.borrow().iter().map(|e| e.name).collect()
        }

        fn take(&self) -> Vec<Event> {
            std::mem::take(&mut *self.1.borrow_mut())
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        i18n: I18n,
        recorder: Recorder,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store {
                notes: notes::NoteFiles { dir: dir.path().join("notes"), format: notes::NameFormat::default() },
                db: Mutex::new(tasks::open(&dir.path().join("t.db")).unwrap()),
                notes_lock: Mutex::new(()),
            };
            let i18n = I18n::new(dir.path(), dir.path().join("window.json"), Some("en".into())).unwrap();
            Self { _dir: dir, store, i18n, recorder: Recorder::default() }
        }

        fn ops(&self, source: Source) -> Ops<'_> {
            Ops::new(&self.store, &self.i18n, &self.recorder, source)
        }

        fn api(&self) -> Ops<'_> {
            self.ops(Source::Api)
        }
    }

    fn code<T: std::fmt::Debug>(r: Res<T>) -> &'static str {
        r.unwrap_err().code
    }

    const DAY: &str = "2026-12-01";

    #[test]
    fn resolves_relative_dates() {
        let f = Fixture::new();
        let ops = f.api();
        let today = today();
        assert_eq!(ops.date("today").unwrap(), today.to_string());
        assert_eq!(ops.date("yesterday").unwrap(), today.pred_opt().unwrap().to_string());
        assert_eq!(ops.date("tomorrow").unwrap(), today.succ_opt().unwrap().to_string());
        assert_eq!(code(ops.date("2026-02-30")), "invalidDate");
        assert_eq!(code(ops.range("2026-12-02", "2026-12-01")), "invalidRange");
        assert!(ops.range("2026-01-01", "2026-04-02").is_ok()); // 92 días
        assert_eq!(code(ops.range("2026-01-01", "2026-04-03")), "invalidRange");
    }

    #[test]
    fn creates_with_parent_text() {
        let f = Fixture::new();
        let ops = f.api();
        let new = |text: &str, parent: Option<ParentRef>| NewTask { text: text.into(), parent, frequency: None };
        let a = ops.create_task(DAY, new("Compras", None)).unwrap();
        assert!(a.parent.is_none());
        // La madre existe (sin distinguir mayúsculas ni espacios).
        let b = ops.create_task(DAY, new("Pan", Some(ParentRef::Text("  compras ".into())))).unwrap();
        let parent = b.parent.unwrap();
        assert_eq!((parent.task.id, parent.created, b.task.parent_id), (a.task.id, false, Some(a.task.id)));
        // No existe: se crea al final del primer nivel.
        let c = ops.create_task(DAY, new("Llamar", Some(ParentRef::Text("Trabajo".into())))).unwrap();
        let parent = c.parent.unwrap();
        assert!(parent.created && parent.task.parent_id.is_none() && parent.task.text == "Trabajo");
        // Un error deshace también la madre creada.
        assert_eq!(code(ops.create_task(DAY, new("pan", Some(ParentRef::Text("Otra".into()))))), "duplicateTask");
        assert!(ops.list_tasks(DAY).unwrap().iter().all(|t| t.text != "Otra"));
        assert_eq!(code(ops.create_task(DAY, new("X", Some(ParentRef::Id(999))))), "parentMissing");
        let other = ops.create_task("2026-12-02", new("Otro día", None)).unwrap().task.id;
        assert_eq!(code(ops.create_task(DAY, new("X", Some(ParentRef::Id(other))))), "parentOtherDay");
        assert_eq!(code(ops.parent_ref(Some(None), Some("x".into()))), "parentConflict");
        // Se avisa a la interfaz.
        assert!(f.recorder.0.borrow().contains(&Change::Tasks(Some(DAY.into()))));
    }

    #[test]
    fn the_ui_is_not_told_about_its_own_changes() {
        let f = Fixture::new();
        f.ops(Source::Ui).create_task(DAY, NewTask { text: "A".into(), ..Default::default() }).unwrap();
        f.ops(Source::Ui).write_note(DAY, "x", None).unwrap();
        assert!(f.recorder.0.borrow().is_empty());
        f.api().append_note(DAY, "y").unwrap();
        assert_eq!(*f.recorder.0.borrow(), [Change::Note(DAY.into())]);
    }

    #[test]
    fn recurring_at_creation_makes_created_parent_a_host() {
        let f = Fixture::new();
        let ops = f.api();
        let today = today().to_string();
        let created = ops
            .create_task(&today, NewTask {
                text: "Regar".into(),
                parent: Some(ParentRef::Text("Casa".into())),
                frequency: Some(Frequency::Weekly),
            })
            .unwrap();
        assert_eq!(created.task.recurrence.as_deref(), Some("weekly"));
        assert_eq!(created.parent.unwrap().task.recurrence.as_deref(), Some("weekly"));
        let rules = ops.rules(true).unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].host_only && rules[0].today_task_id.is_some());
        let child = &rules[0].children.as_ref().unwrap()[0];
        assert!(!child.host_only);
        let next = (super::today() + Days::new(7)).to_string();
        assert_eq!((rules[0].next_date.as_deref(), child.next_date.as_deref()), (Some(next.as_str()), Some(next.as_str())));
        // En lista plana, de arriba abajo.
        let flat = ops.rules(false).unwrap();
        assert_eq!(flat.iter().map(|r| r.parent_id).collect::<Vec<_>>(), [None, Some(rules[0].id)]);
        assert_eq!(code(ops.frequency("hourly")), "invalidFrequency");
        assert_eq!(code(ops.rule(999)), "ruleMissing");
        assert_eq!(code(ops.cancel_rule(999)), "ruleMissing");
        // Previstas: nunca desde hoy.
        assert_eq!(code(ops.upcoming("today", "tomorrow")), "invalidRange");
        assert_eq!(ops.upcoming("tomorrow", &next).unwrap().keys().collect::<Vec<_>>(), [&next]);
    }

    #[test]
    fn moving_a_recurring_task_into_a_created_parent() {
        let f = Fixture::new();
        let ops = f.api();
        let today = today().to_string();
        let task = ops.create_task(&today, NewTask { text: "Regar".into(), frequency: Some(Frequency::Daily), ..Default::default() }).unwrap().task;
        let parent = ops.move_task(task.id, &ParentRef::Text("Casa".into()), 0).unwrap().unwrap();
        assert!(parent.created);
        assert_eq!(parent.task.recurrence.as_deref(), Some("daily"));
        let rules = ops.rules(true).unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].host_only);
        assert_eq!(rules[0].children.as_ref().unwrap()[0].text, "Regar");
        // A sí misma, no.
        assert_eq!(code(ops.move_task(parent.task.id, &ParentRef::Text("regar".into()), 0)), "moveIntoItself");
        assert_eq!(code(ops.move_task(999, &ParentRef::Root, 0)), "taskMissing");
    }

    #[test]
    fn patch_is_partial_and_atomic() {
        let f = Fixture::new();
        let ops = f.api();
        let new = |text: &str| NewTask { text: text.into(), ..Default::default() };
        let a = ops.create_task(DAY, new("A")).unwrap().task.id;
        let b = ops.create_task(DAY, new("B")).unwrap().task.id;
        // Solo el estado.
        let p = ops.patch_task(b, TaskPatch { in_progress: Some(true), ..Default::default() }).unwrap();
        assert!(p.task.in_progress && !p.task.done && p.task.text == "B" && p.parent.is_none());
        let p = ops.patch_task(b, TaskPatch { done: Some(true), ..Default::default() }).unwrap();
        assert!(p.task.done && !p.task.in_progress);
        let p = ops.patch_task(b, TaskPatch { in_progress: Some(true), ..Default::default() }).unwrap();
        assert!(!p.task.done && p.task.in_progress);
        assert_eq!(code(ops.patch_task(b, TaskPatch { done: Some(true), in_progress: Some(true), ..Default::default() })), "invalidChange");
        // Texto y madre: el texto nuevo cuenta al buscar la madre.
        let patch = TaskPatch { text: Some("Casa".into()), parent: Some(ParentRef::Text("casa".into())), ..Default::default() };
        assert_eq!(code(ops.patch_task(b, patch)), "moveIntoItself");
        assert_eq!(ops.task(b).unwrap().text, "B");
        // Madre por texto: al final de sus hijas.
        let c = ops.create_task(DAY, NewTask { text: "C".into(), parent: Some(ParentRef::Id(a)), frequency: None }).unwrap().task.id;
        let p = ops.patch_task(b, TaskPatch { parent: Some(ParentRef::Text("A".into())), ..Default::default() }).unwrap();
        assert_eq!(p.parent.unwrap().unwrap().task.id, a);
        let kids: Vec<_> = ops.list_tasks(DAY).unwrap().into_iter().filter(|t| t.parent_id == Some(a)).map(|t| t.id).collect();
        assert_eq!(kids, [c, b]);
        // Al primer nivel; un texto repetido no cambia nada.
        let p = ops.patch_task(b, TaskPatch { parent: Some(ParentRef::Root), ..Default::default() }).unwrap();
        assert!(matches!(p.parent, Some(None)) && p.task.parent_id.is_none());
        let patch = TaskPatch { text: Some("c".into()), parent: Some(ParentRef::Text("Nueva".into())), ..Default::default() };
        assert_eq!(code(ops.patch_task(b, patch)), "duplicateTask");
        assert!(ops.list_tasks(DAY).unwrap().iter().all(|t| t.text != "Nueva"));
        assert_eq!(code(ops.delete_task(999)), "taskMissing");
    }

    #[test]
    fn notes_conflicts_append_and_pages() {
        let f = Fixture::new();
        let ops = f.api();
        assert_eq!(code(ops.note(DAY)), "noteMissing");
        let tag = ops.append_note(DAY, "uno").unwrap();
        let note = ops.note(DAY).unwrap();
        assert_eq!((note.content.as_str(), note.etag.as_str()), ("uno", tag.as_str()));
        ops.append_note(DAY, "dos").unwrap();
        assert_eq!(ops.read_note(DAY).unwrap().as_deref(), Some("uno\ndos"));
        assert_eq!(code(ops.replace_note(DAY, "tres", Some(&tag))), "noteConflict");
        let tag = ops.note(DAY).unwrap().etag;
        ops.replace_note(DAY, "tres", Some(&tag)).unwrap();
        ops.replace_note(DAY, "cuatro", None).unwrap();
        assert_eq!(code(ops.replace_note("2026-12-09", "x", Some("abc"))), "noteConflict");

        ops.replace_note("2026-12-03", &"x".repeat(10), None).unwrap();
        ops.replace_note("2026-12-04", &"y".repeat(10), None).unwrap();
        let page = ops.notes(Dates::Range("2026-12-01".into(), "2026-12-05".into()), Some(16)).unwrap();
        assert_eq!(page.notes.iter().map(|n| n.date.as_str()).collect::<Vec<_>>(), ["2026-12-01", "2026-12-03"]);
        assert_eq!((page.missing, page.next.as_deref()), (vec!["2026-12-02".to_string()], Some("2026-12-04")));
        // Una sola nota que no cabe se devuelve entera.
        let page = ops.notes(Dates::List(vec!["2026-12-04".into(), "2026-12-03".into()]), Some(5)).unwrap();
        assert_eq!((page.notes.len(), page.notes[0].date.as_str(), page.next.as_deref()), (1, "2026-12-03", Some("2026-12-04")));
        assert_eq!(code(ops.notes(Dates::List(vec![]), None)), "invalidRange");
    }

    #[test]
    fn task_events_from_any_source() {
        let f = Fixture::new();
        let ui = f.ops(Source::Ui);
        let a = ui.create_task(DAY, NewTask { text: "A".into(), ..Default::default() }).unwrap().task.id;
        let b = ui.create_task(DAY, NewTask { text: "B".into(), parent: Some(ParentRef::Id(a)), frequency: None }).unwrap().task.id;
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| (e.name, e.source)).collect::<Vec<_>>(), [
            ("task.created", Source::Ui),
            ("task.created", Source::Ui)
        ]);
        assert_eq!(events[1].data["task"]["parentId"], a);

        // Completar la hija pone en curso a la madre: también sale su cambio, después.
        ui.update_task(b, "B", None, true, false).unwrap();
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| e.name).collect::<Vec<_>>(), ["task.updated", "task.completed", "task.updated", "task.started"]);
        assert_eq!(events[0].data["task"]["id"], b);
        assert_eq!(events[0].data["changes"], json!({ "done": [false, true] }));
        assert_eq!(events[2].data["changes"], json!({ "inProgress": [false, true] }));
        // Guardar sin cambios no emite nada.
        ui.update_task(b, "B", None, true, false).unwrap();
        assert!(f.recorder.names().is_empty());

        // PATCH: madre creada, cambio y movimiento, por ese orden y con el origen de la API.
        let api = f.api();
        let patch = TaskPatch { text: Some("B2".into()), done: Some(false), parent: Some(ParentRef::Text("C".into())), ..Default::default() };
        api.patch_task(b, patch).unwrap();
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| e.name).collect::<Vec<_>>(), ["task.created", "task.updated", "task.reopened", "task.moved"]);
        assert!(events.iter().all(|e| e.source == Source::Api));
        assert_eq!(events[1].data["changes"], json!({ "text": ["B", "B2"], "done": [true, false] }));
        let c = events[0].data["task"]["id"].as_i64().unwrap();
        assert_eq!(events[3].data["from"], json!({ "parentId": a, "index": 0 }));
        assert_eq!(events[3].data["to"], json!({ "parentId": c, "index": 0 }));

        // Mover al primer nivel; a donde ya está, nada.
        api.move_task(b, &ParentRef::Root, 0).unwrap();
        assert_eq!(f.recorder.take()[0].data["to"], json!({ "parentId": null, "index": 0 }));
        api.move_task(b, &ParentRef::Root, 0).unwrap();
        assert!(f.recorder.names().is_empty());

        // Empezar una tarea.
        api.patch_task(a, TaskPatch { in_progress: Some(false), ..Default::default() }).unwrap();
        f.recorder.take();
        api.patch_task(a, TaskPatch { in_progress: Some(true), ..Default::default() }).unwrap();
        assert_eq!(f.recorder.names(), ["task.updated", "task.started"]);
        f.recorder.take();

        // Borrar cuenta las descendientes.
        api.create_task(DAY, NewTask { text: "D".into(), parent: Some(ParentRef::Id(a)), frequency: None }).unwrap();
        f.recorder.take();
        api.delete_task(a).unwrap();
        let events = f.recorder.take();
        assert_eq!(events[0].name, "task.deleted");
        assert_eq!(events[0].data, json!({ "id": a, "date": DAY, "text": "A", "descendants": 1 }));

        // Importar.
        api.create_task("2026-11-30", NewTask { text: "Vieja".into(), ..Default::default() }).unwrap();
        f.recorder.take();
        api.import_pending("2026-11-30", DAY).unwrap();
        let events = f.recorder.take();
        assert_eq!(events[0].name, "tasks.imported");
        assert_eq!(events[0].data, json!({ "from": "2026-11-30", "to": DAY, "count": 1 }));
        assert_eq!(code(api.delete_task(999)), "taskMissing");
        assert!(f.recorder.names().is_empty());
    }

    /// La interfaz recibe la tarea guardada, con las etiquetas del texto nuevo.
    #[test]
    fn update_task_returns_the_saved_task() {
        let f = Fixture::new();
        let ui = f.ops(Source::Ui);
        let id = ui.create_task(DAY, NewTask { text: "Informe".into(), ..Default::default() }).unwrap().task.id;
        let saved = ui.update_task(id, " Informe [9:30] ", None, false, true).unwrap();
        assert_eq!((saved.text.as_str(), saved.title.as_str(), saved.in_progress), ("Informe [9:30]", "Informe", true));
        assert_eq!(saved.tags.time.as_ref().unwrap().start, "09:30");
        assert_eq!(saved, ui.task(id).unwrap());
        // Los eventos llevan también las etiquetas.
        assert_eq!(f.recorder.take()[1].data["task"]["tags"], json!({ "time": { "start": "09:30" } }));
    }

    #[test]
    fn recurrence_events_carry_the_rule() {
        let f = Fixture::new();
        let ops = f.api();
        let today = today().to_string();
        let task = ops.create_task(&today, NewTask { text: "Regar".into(), frequency: Some(Frequency::Weekly), ..Default::default() }).unwrap().task;
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| e.name).collect::<Vec<_>>(), ["task.created", "recurrence.set"]);
        let rule = ops.rules(false).unwrap()[0].id;
        assert_eq!(events[1].data, json!({ "taskId": task.id, "ruleId": rule, "frequency": "weekly" }));
        // Ya lo era: nada.
        ops.set_recurrence(task.id, Frequency::Weekly, "today").unwrap();
        assert!(f.recorder.names().is_empty());
        ops.cancel_recurrence(task.id).unwrap();
        assert_eq!(f.recorder.take()[0].data, json!({ "taskId": task.id, "ruleId": rule, "frequency": "weekly" }));
        ops.cancel_recurrence(task.id).unwrap();
        assert!(f.recorder.names().is_empty());

        // Por la regla: `taskId` es la copia de hoy, o `null`.
        ops.set_recurrence(task.id, Frequency::Daily, "today").unwrap();
        let rule = f.recorder.take()[0].data["ruleId"].as_i64().unwrap();
        ops.cancel_rule(rule).unwrap();
        assert_eq!(f.recorder.take()[0].data, json!({ "taskId": task.id, "ruleId": rule, "frequency": "daily" }));
        let other = ops.create_task("2026-01-05", NewTask { text: "Lunes".into(), ..Default::default() }).unwrap().task.id;
        ops.set_recurrence(other, Frequency::Weekly, "2026-01-05").unwrap();
        let rule = f.recorder.take().pop().unwrap().data["ruleId"].as_i64().unwrap();
        ops.cancel_rule(rule).unwrap();
        let data = &f.recorder.take()[0].data;
        assert!(data["taskId"].is_null() && data["ruleId"] == rule);
    }

    #[test]
    fn note_events() {
        let f = Fixture::new();
        let ui = f.ops(Source::Ui);
        ui.write_note(DAY, "a", None).unwrap();
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| e.name).collect::<Vec<_>>(), ["note.created", "note.saved"]);
        assert_eq!(events[0].data["date"], DAY);
        assert!(events[0].data["path"].as_str().unwrap().ends_with(".md"));
        // Lo mismo otra vez no es un guardado; un conflicto tampoco.
        ui.write_note(DAY, "a", Some("a")).unwrap();
        assert!(!ui.write_note(DAY, "b", Some("zzz")).unwrap());
        assert!(f.recorder.names().is_empty());
        ui.write_note(DAY, "b", Some("a")).unwrap();
        assert_eq!(f.recorder.names(), ["note.saved"]);
        f.recorder.take();
        f.api().append_note(DAY, "c").unwrap();
        f.api().append_note("2026-12-02", "c").unwrap();
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| (e.name, e.source)).collect::<Vec<_>>(), [
            ("note.saved", Source::Api),
            ("note.created", Source::Api),
            ("note.saved", Source::Api)
        ]);
        f.api().replace_note(DAY, "b\nc", None).unwrap();
        assert!(f.recorder.names().is_empty());
    }

    #[test]
    fn a_day_starts_once() {
        let f = Fixture::new();
        let system = f.ops(Source::System);
        let today = today().to_string();
        let yesterday = super::today().pred_opt().unwrap().to_string();
        f.api().create_task(&yesterday, NewTask { text: "Cada día".into(), frequency: Some(Frequency::Daily), ..Default::default() }).unwrap();
        // La copia de hoy aún no existe: la creación se ancla en ayer.
        let db = f.store.db();
        db.execute("DELETE FROM tasks WHERE date = ?1", [&today]).unwrap();
        db.execute("UPDATE recurrences SET last_date = ?1", [&yesterday]).unwrap();
        drop(db);
        f.recorder.take();

        system.start_day().unwrap();
        let events = f.recorder.take();
        assert_eq!(events.iter().map(|e| (e.name, e.source)).collect::<Vec<_>>(), [
            ("recurring.created", Source::System),
            ("day.started", Source::System)
        ]);
        assert_eq!(events[0].data, json!({ "date": today, "count": 1 }));
        assert_eq!(events[1].data, json!({ "date": today, "previous": null }));
        // Otro arranque el mismo día: nada.
        system.start_day().unwrap();
        assert!(f.recorder.names().is_empty());
        // `previous` es el último día visto.
        tasks::set_state(&f.store.db(), LAST_DAY, "2026-11-01").unwrap();
        system.start_day().unwrap();
        assert_eq!(f.recorder.take()[0].data, json!({ "date": today, "previous": "2026-11-01" }));
    }

    #[test]
    fn builds_trees() {
        let f = Fixture::new();
        let ops = f.api();
        let a = ops.create_task(DAY, NewTask { text: "A".into(), ..Default::default() }).unwrap().task.id;
        ops.create_task(DAY, NewTask { text: "B".into(), parent: Some(ParentRef::Id(a)), frequency: None }).unwrap();
        ops.create_task(DAY, NewTask { text: "C".into(), ..Default::default() }).unwrap();
        let tree = task_tree(ops.list_tasks(DAY).unwrap());
        assert_eq!(tree.iter().map(|n| n.task.text.as_str()).collect::<Vec<_>>(), ["A", "C"]);
        assert_eq!(tree[0].children[0].task.text, "B");
        let json = serde_json::to_value(&tree[0]).unwrap();
        assert_eq!(json["children"][0]["parentId"], a);
        assert_eq!(json["inProgress"], false);
    }

    impl Fixture {
        fn add(&self, date: &str, text: &str) -> i64 {
            self.api().create_task(date, NewTask { text: text.into(), ..Default::default() }).unwrap().task.id
        }

        /// Como si el temporizador en marcha hubiera empezado `seconds` antes.
        fn backdate(&self, seconds: i64) {
            let ms = seconds * 1000;
            self.store.db().execute("UPDATE tasks SET timer_started_at = timer_started_at - ?1", [ms]).unwrap();
        }

        /// Los eventos desde la última vez: nombre y texto de su tarea.
        fn log(&self) -> Vec<(&'static str, String)> {
            let text = |e: &Event| e.data["task"]["text"].as_str().unwrap_or_default().to_string();
            self.recorder.take().iter().map(|e| (e.name, text(e))).collect()
        }
    }

    fn events(expected: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        expected.iter().map(|(name, text)| (*name, text.to_string())).collect()
    }

    #[test]
    fn timer_actions_and_events() {
        let f = Fixture::new();
        let api = f.api();
        let a = f.add(DAY, "A [30m]");
        let b = f.add("2026-12-02", "B [>]");
        f.log();
        f.recorder.0.borrow_mut().clear();

        let started = api.set_timer(a, TimerAction::Start).unwrap();
        assert!(started.in_progress && started.timer_state() == Some(TimerState::Running));
        assert_eq!(f.log(), events(&[("task.updated", "A [30m]"), ("task.started", "A [30m]"), ("task.timerStarted", "A [30m]")]));
        assert_eq!(*f.recorder.0.borrow(), [Change::Tasks(Some(DAY.into()))]);
        // Repetirlo no hace nada.
        f.recorder.0.borrow_mut().clear();
        assert_eq!(api.set_timer(a, TimerAction::Start).unwrap().timer_state(), Some(TimerState::Running));
        assert!(f.log().is_empty() && f.recorder.0.borrow().is_empty());

        // Iniciar otro, de otro día: primero, la que se pausa. Se avisa de los dos días.
        f.backdate(723);
        api.set_timer(b, TimerAction::Start).unwrap();
        assert_eq!(f.log(), events(&[
            ("task.updated", "A [30m>12m3s]"),
            ("task.timerPaused", "A [30m>12m3s]"),
            ("task.updated", "B [>]"),
            ("task.started", "B [>]"),
            ("task.timerStarted", "B [>]"),
        ]));
        assert_eq!(*f.recorder.0.borrow(), [Change::Tasks(Some(DAY.into())), Change::Tasks(Some("2026-12-02".into()))]);

        // Pausar; en menos de un segundo no cambia el texto, pero el temporizador sí.
        api.set_timer(b, TimerAction::Pause).unwrap();
        assert_eq!(f.log(), events(&[("task.timerPaused", "B [>]")]));
        api.set_timer(b, TimerAction::Pause).unwrap();
        assert!(f.log().is_empty());

        // Reiniciar uno parado y uno en marcha; volver a iniciar no cambia el estado de la tarea.
        api.set_timer(a, TimerAction::Reset).unwrap();
        assert_eq!(f.log(), events(&[("task.updated", "A [30m]"), ("task.timerReset", "A [30m]")]));
        api.set_timer(a, TimerAction::Start).unwrap();
        assert_eq!(f.log(), events(&[("task.timerStarted", "A [30m]")]));
        f.backdate(60);
        assert_eq!(api.set_timer(a, TimerAction::Reset).unwrap().timer.unwrap().elapsed, 0);
        assert_eq!(f.log(), events(&[("task.timerReset", "A [30m]")]));

        // Quitar lo transcurrido del texto equivale a reiniciar.
        api.patch_task(a, TaskPatch { text: Some("A [30m>5m]".into()), ..Default::default() }).unwrap();
        api.patch_task(a, TaskPatch { text: Some("A [30m]".into()), ..Default::default() }).unwrap();
        assert_eq!(f.log(), events(&[("task.updated", "A [30m>5m]"), ("task.updated", "A [30m]"), ("task.timerReset", "A [30m]")]));

        // Errores.
        let plain = f.add(DAY, "Sin [30x]");
        assert_eq!(code(api.set_timer(plain, TimerAction::Start)), "noTimer");
        assert_eq!(code(api.set_timer(plain, TimerAction::Pause)), "noTimer");
        assert_eq!(code(api.set_timer(999, TimerAction::Start)), "taskMissing");
        assert_eq!(code(api.timer_action("stop")), "invalidTimerAction");
        assert_eq!(api.timer_action("reset").unwrap(), TimerAction::Reset);
    }

    /// Completar, desde la interfaz y desde la API, escribe el tiempo y lo cuenta en los eventos.
    #[test]
    fn completing_pauses_the_timer() {
        let f = Fixture::new();
        for source in [Source::Ui, Source::Api] {
            let ops = f.ops(source);
            let id = f.add(DAY, "A [1m]");
            ops.set_timer(id, TimerAction::Start).unwrap();
            f.backdate(100);
            f.log();
            let task = match source {
                Source::Ui => ops.update_task(id, "A [1m]", Some("A [1m]"), true, false).unwrap(),
                _ => ops.patch_task(id, TaskPatch { done: Some(true), ..Default::default() }).unwrap().task,
            };
            assert_eq!((task.text.as_str(), task.done), ("A [1m>1m40s]", true));
            assert_eq!(f.log(), events(&[
                ("task.updated", "A [1m>1m40s]"),
                ("task.completed", "A [1m>1m40s]"),
                ("task.timerPaused", "A [1m>1m40s]"),
            ]));
            // Iniciar una completada la reabre.
            let task = ops.set_timer(id, TimerAction::Start).unwrap();
            assert!(!task.done && task.in_progress);
            assert_eq!(f.log().iter().map(|e| e.0).collect::<Vec<_>>(), ["task.updated", "task.started", "task.timerStarted"]);
            // Quitar la etiqueta también lo para.
            ops.update_task(id, "A", None, false, true).unwrap();
            assert_eq!(f.log(), events(&[("task.updated", "A"), ("task.timerPaused", "A")]));
            ops.delete_task(id).unwrap();
            f.log();
        }
    }

    #[test]
    fn a_countdown_expires_once() {
        let f = Fixture::new();
        let system = f.ops(Source::System);
        assert_eq!(system.expire_timers(tasks::now_ms()).unwrap(), None);
        let id = f.add(DAY, "A [1m]");
        f.api().set_timer(id, TimerAction::Start).unwrap();
        f.log();
        let zero = system.expire_timers(tasks::now_ms()).unwrap().unwrap();
        assert!(f.log().is_empty() && (zero - tasks::now_ms() - 60_000).abs() < 5_000);

        assert_eq!(system.expire_timers(zero).unwrap(), None);
        let sent = f.recorder.take();
        assert_eq!(sent.iter().map(|e| (e.name, e.source)).collect::<Vec<_>>(), [
            ("task.updated", Source::System),
            ("task.timerExpired", Source::System)
        ]);
        assert_eq!(sent[0].data["changes"], json!({ "text": ["A [1m]", "A [1m>1m]"] }));
        assert_eq!(sent[1].data["task"]["timer"]["state"], "running");
        assert_eq!(system.expire_timers(zero + 60_000).unwrap(), None);
        assert!(f.log().is_empty());

        // Uno de hace más de 5 minutos se escribe, pero no se avisa.
        for (late, names) in [(LATE, vec!["task.updated", "task.timerExpired"]), (LATE + 1, vec!["task.updated"])] {
            f.api().set_timer(id, TimerAction::Reset).unwrap();
            f.api().set_timer(id, TimerAction::Start).unwrap();
            let zero = system.expire_timers(tasks::now_ms()).unwrap().unwrap();
            f.log();
            system.expire_timers(zero + late).unwrap();
            assert_eq!(f.log().iter().map(|e| e.0).collect::<Vec<_>>(), names);
            assert_eq!(f.api().task(id).unwrap().text, "A [1m>1m]");
        }
    }

    /// `parentText`, los duplicados y mover comparan sin el tiempo transcurrido.
    #[test]
    fn elapsed_does_not_matter_to_find_a_task() {
        let f = Fixture::new();
        let api = f.api();
        let a = f.add(DAY, "Informe [30m]");
        api.set_timer(a, TimerAction::Start).unwrap();
        f.backdate(300);
        api.set_timer(a, TimerAction::Pause).unwrap();
        assert_eq!(api.task(a).unwrap().text, "Informe [30m>5m]");
        for (i, text) in ["informe [30m]", "Informe [30m>5m]", "Informe [30m>1h]"].into_iter().enumerate() {
            let parent = || Some(ParentRef::Text(text.into()));
            let created = api.create_task(DAY, NewTask { text: format!("Hija {i}"), parent: parent(), frequency: None }).unwrap();
            let found = created.parent.unwrap();
            assert_eq!((found.created, found.task.id), (false, a), "{text}");
            let other = f.add(DAY, &format!("Otra {i}"));
            assert!(!api.move_task(other, &parent().unwrap(), 0).unwrap().unwrap().created);
            assert_eq!(code(api.patch_task(a, TaskPatch { parent: parent(), ..Default::default() })), "moveIntoItself");
            assert_eq!(code(api.create_task(DAY, NewTask { text: text.into(), ..Default::default() })), "duplicateTask");
        }
    }

    /// Al importar, `task.timerPaused` lleva la tarea que se queda con el tiempo.
    #[test]
    fn importing_reports_the_paused_timer() {
        let f = Fixture::new();
        let (api, next) = (f.api(), "2026-12-02");
        let target = f.add(next, "A [30m>1m]");
        let source = f.add(DAY, "A [30m]");
        api.set_timer(source, TimerAction::Start).unwrap();
        f.backdate(300);
        f.recorder.take();
        api.import_pending(DAY, next).unwrap();
        let sent = f.recorder.take();
        assert_eq!(sent.iter().map(|e| e.name).collect::<Vec<_>>(), ["tasks.imported", "task.timerPaused"]);
        assert_eq!((sent[1].data["task"]["id"].as_i64(), &sent[1].data["task"]["text"]), (Some(target), &json!("A [30m>5m]")));
        // Movida entera, sigue en marcha y no hay nada que avisar.
        let moved = f.add(DAY, "B [30m]");
        api.set_timer(moved, TimerAction::Start).unwrap();
        f.recorder.take();
        api.import_pending(DAY, next).unwrap();
        assert_eq!(f.recorder.names(), ["tasks.imported"]);
        assert_eq!(api.task(moved).unwrap().timer_state(), Some(TimerState::Running));
    }

    /// El planificador se entera de todos los cambios de tareas, también de los de la interfaz.
    #[test]
    fn every_task_change_wakes_the_scheduler() {
        let f = Fixture::new();
        let ui = f.ops(Source::Ui);
        let woken = || f.recorder.2.replace(0) > 0;
        let id = ui.create_task(DAY, NewTask { text: "A [30m]".into(), ..Default::default() }).unwrap().task.id;
        assert!(woken());
        ui.set_timer(id, TimerAction::Start).unwrap();
        assert!(woken());
        ui.update_task(id, "A [45m]", None, false, true).unwrap();
        assert!(woken());
        ui.patch_task(id, TaskPatch { done: Some(false), ..Default::default() }).unwrap();
        assert!(woken());
        ui.import_pending(DAY, "2026-12-02").unwrap();
        assert!(woken());
        ui.delete_task(id).unwrap();
        assert!(woken());
        ui.write_note(DAY, "x", None).unwrap();
        ui.list_tasks(DAY).unwrap();
        assert!(!woken());
        assert!(f.recorder.0.borrow().is_empty(), "la interfaz no se avisa a sí misma");
    }

    const TODAY: &str = "2026-12-23";
    const TOMORROW: &str = "2026-12-24";
    const MIN: i64 = 60_000;

    /// Un instante local en ms: `at(TODAY, "15:00")`.
    fn at(date: &str, time: &str) -> i64 {
        let format = if time.len() > 5 { "%Y-%m-%d %H:%M:%S" } else { "%Y-%m-%d %H:%M" };
        let local = chrono::NaiveDateTime::parse_from_str(&format!("{date} {time}"), format).unwrap();
        Local.from_local_datetime(&local).earliest().unwrap().timestamp_millis()
    }

    /// El planificador con el reloj en la mano: guarda, como `reminders.rs`, lo que devolvió la
    /// última pasada.
    struct Planner<'a> {
        f: &'a Fixture,
        scheduled: Option<i64>,
    }

    impl<'a> Planner<'a> {
        /// Como al arrancar la aplicación.
        fn start(f: &'a Fixture) -> Self {
            Self { f, scheduled: Some(i64::MIN) }
        }

        /// Empieza el día, como `start_day`.
        fn begin(&self, date: &str) {
            tasks::set_state(&self.f.store.db(), LAST_DAY, date).unwrap();
        }

        /// Una pasada en `now`: los textos con `task.due` y los títulos con aviso.
        fn pass(&mut self, now: i64) -> (Vec<String>, Vec<String>) {
            self.f.recorder.take();
            self.f.recorder.3.borrow_mut().clear();
            self.scheduled = self.f.ops(Source::System).due_tasks(now, self.scheduled).unwrap();
            let sent = self.f.recorder.take();
            assert!(sent.iter().all(|e| e.name == "task.due" && e.source == Source::System));
            let due = sent.iter().map(|e| e.data["task"]["text"].as_str().unwrap().to_string()).collect();
            (due, self.f.recorder.3.borrow().iter().map(|n| n.title.clone()).collect())
        }

        /// Los avisos de una pasada.
        fn notices(&mut self, now: i64) -> Vec<String> {
            self.pass(now).1
        }
    }

    fn rename(f: &Fixture, id: i64, text: &str) {
        f.ops(Source::Ui).update_task(id, text, None, false, false).unwrap();
    }

    const NONE: [&str; 0] = [];

    /// Avisa solo lo que lleva `!`; `task.due` sale siempre. Una vez cada uno.
    #[test]
    fn times_are_due_once() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        for text in ["A [15:00!]", "B [15:00 !10m]", "C [15:00]", "D [15:30-16:00 !5m]"] {
            f.add(TODAY, text);
        }
        assert_eq!(p.pass(at(TODAY, "14:00")), (vec![], vec![]));
        assert_eq!(p.scheduled, Some(at(TODAY, "14:50")));
        assert_eq!(p.pass(at(TODAY, "14:50") - 1), (vec![], vec![]));
        assert_eq!(p.pass(at(TODAY, "14:50")), (vec!["B [15:00 !10m]".into()], vec!["B".into()]));
        assert_eq!(p.pass(at(TODAY, "14:50") + 5), (vec![], vec![]));
        assert_eq!(p.scheduled, Some(at(TODAY, "15:00")));
        assert_eq!(p.pass(at(TODAY, "15:00") + 40), (vec!["A [15:00!]".into(), "C [15:00]".into()], vec!["A".into()]));
        assert_eq!(p.scheduled, Some(at(TODAY, "15:25")));
        assert_eq!(p.notices(at(TODAY, "15:25")), ["D"]);
        // Sin nada más hoy, no hay nada programado.
        assert_eq!(p.scheduled, None);
        assert_eq!(p.pass(at(TODAY, "18:00")), (vec![], vec![]));
    }

    #[test]
    fn due_event_and_notice_data() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "Reunión [15:00-16:00 !10m]");
        p.pass(at(TODAY, "14:00"));
        f.recorder.take();
        f.ops(Source::System).due_tasks(at(TODAY, "14:50"), p.scheduled).unwrap();
        let data = f.recorder.take().remove(0).data;
        assert_eq!((&data["minutesBefore"], &data["task"]["tags"]["time"]["notifyBefore"]), (&json!(10), &json!(10)));
        assert_eq!(chrono::DateTime::parse_from_rfc3339(data["at"].as_str().unwrap()).unwrap().timestamp_millis(), at(TODAY, "15:00"));
        assert_eq!(*f.recorder.3.borrow(), [Notice { date: TODAY.into(), title: "Reunión".into(), reason: Reason::Time("15:00".into()) }]);
    }

    /// Reiniciar la aplicación ni repite un aviso ni pierde el que tocaba mientras estaba cerrada.
    #[test]
    fn restarting_does_not_repeat_notices() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "A [15:00!]");
        f.add(TODAY, "B [16:00!]");
        f.add(TODAY, "C [17:00!]");
        p.pass(at(TODAY, "14:00"));
        assert_eq!(p.notices(at(TODAY, "15:00")), ["A"]);
        for seconds in [0, 1, 60, 240] {
            assert_eq!(Planner::start(&f).notices(at(TODAY, "15:00") + seconds * 1000), NONE);
        }
        // Cerrada de 15:55 a 16:03: hace menos de 5 minutos, y avisa una vez.
        assert_eq!(Planner::start(&f).notices(at(TODAY, "16:03")), ["B"]);
        assert_eq!(Planner::start(&f).notices(at(TODAY, "16:04")), NONE);
        // Cerrada hasta las 17:06: ya es tarde.
        assert_eq!(Planner::start(&f).pass(at(TODAY, "17:06")), (vec![], vec![]));
    }

    /// La primera vez no hay `remindedUntil`: lo que ya había pasado no avisa.
    #[test]
    fn the_first_run_does_not_look_back() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "A [15:00!]");
        f.add(TODAY, "B [15:10!]");
        assert_eq!(p.notices(at(TODAY, "15:01")), NONE);
        // Y desde entonces sí cuenta, aunque se cierre.
        assert_eq!(Planner::start(&f).notices(at(TODAY, "15:12")), ["B"]);
    }

    #[test]
    fn changing_the_time_of_a_task() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        let a = f.add(TODAY, "A [15:00!]");
        p.pass(at(TODAY, "14:00"));
        assert_eq!(p.notices(at(TODAY, "15:00")), ["A"]);
        // A una posterior: vuelve a avisar.
        rename(&f, a, "A [15:30!]");
        assert_eq!(p.notices(at(TODAY, "15:02")), NONE);
        assert_eq!(p.scheduled, Some(at(TODAY, "15:30")));
        assert_eq!(p.notices(at(TODAY, "15:30")), ["A"]);
        // A una que ya ha pasado, aunque sea de hace un minuto: no. Tampoco al reiniciar.
        rename(&f, a, "A [15:40!]");
        assert_eq!(p.notices(at(TODAY, "15:33")), NONE);
        rename(&f, a, "A [15:34!]");
        assert_eq!(p.notices(at(TODAY, "15:35")), NONE);
        assert_eq!(Planner::start(&f).notices(at(TODAY, "15:36")), NONE);
        // Retrasarla antes de que llegue: solo cuenta la nueva.
        rename(&f, a, "A [16:00!]");
        p.pass(at(TODAY, "15:50"));
        rename(&f, a, "A [16:10!]");
        p.pass(at(TODAY, "15:55"));
        assert_eq!(p.notices(at(TODAY, "16:00")), NONE);
        assert_eq!(p.notices(at(TODAY, "16:10")), ["A"]);
        // Cambiar solo la antelación también cuenta.
        rename(&f, a, "A [16:30 !10m]");
        p.pass(at(TODAY, "16:11"));
        assert_eq!(p.notices(at(TODAY, "16:20")), ["A"]);
        rename(&f, a, "A [16:30!]");
        p.pass(at(TODAY, "16:21"));
        assert_eq!(p.notices(at(TODAY, "16:30")), ["A"]);
    }

    /// Sin nada programado el planificador no pasa durante horas: una hora que ya había pasado al
    /// crear la tarea no avisa, aunque `remindedUntil` sea de antes.
    #[test]
    fn a_task_created_after_its_time_is_not_due() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        p.pass(at(TODAY, "09:00"));
        assert_eq!(p.scheduled, None);
        f.add(TODAY, "A [15:00!]");
        assert_eq!(p.pass(at(TODAY, "15:02")), (vec![], vec![]));
        assert_eq!(Planner::start(&f).notices(at(TODAY, "15:03")), NONE);
        // Aunque a la vez llegue otra que sí tocaba.
        f.add(TODAY, "B [15:20!]");
        p.pass(at(TODAY, "15:10"));
        f.add(TODAY, "C [15:18!]");
        assert_eq!(p.notices(at(TODAY, "15:20")), ["B"]);
    }

    #[test]
    fn done_tasks_are_not_due() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        let a = f.add(TODAY, "A [15:00!]");
        let done = |done| f.api().patch_task(a, TaskPatch { done: Some(done), ..Default::default() }).unwrap();
        p.pass(at(TODAY, "14:00"));
        done(true);
        p.pass(at(TODAY, "14:30"));
        assert_eq!(p.scheduled, None);
        assert_eq!(p.pass(at(TODAY, "15:00")), (vec![], vec![]));
        // Reabrirla después de su hora no avisa.
        done(false);
        assert_eq!(p.pass(at(TODAY, "15:01")), (vec![], vec![]));
        // Eliminada, tampoco.
        let b = f.add(TODAY, "B [15:30!]");
        p.pass(at(TODAY, "15:10"));
        f.api().delete_task(b).unwrap();
        assert_eq!(p.pass(at(TODAY, "15:30")), (vec![], vec![]));
    }

    /// Al volver de una suspensión larga no salen los avisos atrasados, pero sí los siguientes.
    #[test]
    fn after_a_suspension() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        for text in ["A [15:00!]", "B [15:30!]", "C [18:58!]", "D [19:30!]"] {
            f.add(TODAY, text);
        }
        p.pass(at(TODAY, "14:59"));
        // Suspendido hasta las 19:00: solo el de hace dos minutos.
        assert_eq!(p.pass(at(TODAY, "19:00")), (vec!["C [18:58!]".into()], vec!["C".into()]));
        assert_eq!(p.scheduled, Some(at(TODAY, "19:30")));
        assert_eq!(p.notices(at(TODAY, "19:30")), ["D"]);
        // El límite son 5 minutos justos.
        f.add(TODAY, "E [20:00!]");
        f.add(TODAY, "F [21:00!]");
        p.pass(at(TODAY, "19:40"));
        assert_eq!(p.notices(at(TODAY, "20:00") + LATE), ["E"]);
        assert_eq!(p.pass(at(TODAY, "21:00") + LATE + 1), (vec![], vec![]));
    }

    /// Las tareas de otro día no avisan; las de mañana, cuando mañana empieza, con sus copias
    /// recursivas ya creadas.
    #[test]
    fn at_the_day_change() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "Hoy [23:59!]");
        f.add(TOMORROW, "Mañana [0:05 !10m]");
        f.add(TOMORROW, "Luego [15:00!]");
        assert_eq!(p.notices(at(TODAY, "15:00")), NONE);
        // El aviso de mañana no se adelanta a hoy.
        assert_eq!(p.scheduled, Some(at(TODAY, "23:59")));
        assert_eq!(p.notices(at(TODAY, "23:59")), ["Hoy"]);
        assert_eq!(p.scheduled, None);
        // Medianoche: hasta que el día empieza no se mira nada, para no perder las copias.
        let midnight = at(TOMORROW, "00:00");
        assert_eq!(p.pass(midnight + 500), (vec![], vec![]));
        f.add(TOMORROW, "Copia [0:00!]");
        p.begin(TOMORROW);
        assert_eq!(p.notices(midnight + 1000), ["Mañana", "Copia"]);
        assert_eq!(p.notices(midnight + 2000), NONE);
        assert_eq!(p.scheduled, Some(at(TOMORROW, "15:00")));
        assert_eq!(p.notices(at(TOMORROW, "15:00")), ["Luego"]);
    }

    /// Suspendido por la noche: al volver, el día nuevo y solo lo de hace poco.
    #[test]
    fn a_suspension_over_midnight() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        for (date, text) in [(TODAY, "A [23:30!]"), (TOMORROW, "B [7:00!]"), (TOMORROW, "C [8:58!]"), (TOMORROW, "D [9:30!]")] {
            f.add(date, text);
        }
        p.pass(at(TODAY, "22:00"));
        assert_eq!(p.pass(at(TOMORROW, "09:00")), (vec![], vec![]));
        p.begin(TOMORROW);
        assert_eq!(p.notices(at(TOMORROW, "09:00") + 500), ["C"]);
        assert_eq!(p.notices(at(TOMORROW, "09:30")), ["D"]);
    }

    /// Si el reloj se atrasa, se vuelve a contar desde ahora.
    #[test]
    fn when_the_clock_goes_back() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "A [15:00!]");
        p.pass(at(TODAY, "14:00"));
        assert_eq!(p.notices(at(TODAY, "15:00")), ["A"]);
        assert_eq!(p.notices(at(TODAY, "14:30")), NONE);
        assert_eq!(p.scheduled, Some(at(TODAY, "15:00")));
        assert_eq!(p.notices(at(TODAY, "15:00")), ["A"]);
        // También si la aplicación se abre con el reloj ya atrasado.
        assert_eq!(Planner::start(&f).notices(at(TODAY, "14:59")), NONE);
        assert_eq!(Planner::start(&f).notices(at(TODAY, "15:01")), ["A"]);
    }

    /// Con algo programado hay una pasada por minuto: no escribe si no ha llegado nada.
    #[test]
    fn idle_passes_do_not_write() {
        let f = Fixture::new();
        let mut p = Planner::start(&f);
        p.begin(TODAY);
        f.add(TODAY, "A [15:00!]");
        let first = at(TODAY, "14:00");
        p.pass(first);
        let stored = || tasks::state(&f.store.db(), REMINDED_UNTIL).unwrap();
        for minute in 1..60 {
            p.pass(first + minute * MIN);
        }
        assert_eq!(stored(), Some(first.to_string()));
        p.pass(at(TODAY, "15:00"));
        assert_eq!(stored(), Some(at(TODAY, "15:00").to_string()));
    }

    /// `[1m!]` avisa al llegar a cero, una vez y sea del día que sea; `[1m]`, no.
    #[test]
    fn a_countdown_with_notice() {
        let f = Fixture::new();
        let system = f.ops(Source::System);
        let notices = || f.recorder.3.take();
        for (text, expected) in [("A [1m!]", true), ("B [1m]", false)] {
            let id = f.add(DAY, text);
            f.api().set_timer(id, TimerAction::Start).unwrap();
            let zero = system.expire_timers(tasks::now_ms()).unwrap().unwrap();
            assert!(notices().is_empty());
            system.expire_timers(zero).unwrap();
            let sent = notices();
            assert_eq!(sent.len(), usize::from(expected), "{text}");
            if expected {
                assert_eq!(sent[0], Notice { date: DAY.into(), title: "A".into(), reason: Reason::Zero(60) });
                assert_eq!(f.api().task(id).unwrap().text, "A [1m!>1m]");
            }
            system.expire_timers(zero + MIN).unwrap();
            assert!(notices().is_empty());
        }
        // Uno de hace más de 5 minutos se escribe, pero no avisa.
        let id = f.add(DAY, "C [1m!]");
        for (late, count) in [(LATE, 1), (LATE + 1, 0)] {
            f.api().set_timer(id, TimerAction::Reset).unwrap();
            f.api().set_timer(id, TimerAction::Start).unwrap();
            let zero = system.expire_timers(tasks::now_ms()).unwrap().unwrap();
            system.expire_timers(zero + late).unwrap();
            assert_eq!(notices().len(), count);
        }
        // Pausar conserva el `!`.
        f.api().set_timer(id, TimerAction::Reset).unwrap();
        f.api().set_timer(id, TimerAction::Start).unwrap();
        f.backdate(23);
        assert_eq!(f.api().set_timer(id, TimerAction::Pause).unwrap().text, "C [1m!>23s]");
    }

    /// Empezar el día despierta al planificador, aunque no cree ninguna copia.
    #[test]
    fn starting_the_day_wakes_the_scheduler() {
        let f = Fixture::new();
        f.ops(Source::System).start_day().unwrap();
        assert!(f.recorder.2.get() > 0);
    }
}
