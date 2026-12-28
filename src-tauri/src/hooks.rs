//! Hooks (ver «Hooks» en `docs/api.md`): programas (`command`) o URL de este equipo
//! (`webhook`) a los que la aplicación llama cuando ocurre algo.
//!
//! - Se leen de `config/hooks/hooks.json`. Si no existe, se crea al arrancar con una plantilla
//!   vacía y comentada en `description`. Se recarga en caliente con el vigilante de `config.rs`.
//!   Un hook mal escrito se ignora y se apunta en `hooks.log`; los demás siguen funcionando.
//! - Los eventos los emite la capa común (`ops.rs`, con `Notify::event`) y, los de la
//!   aplicación, `lib.rs`, `tray.rs` y `day.rs`. Van por un canal a un hilo propio, que los
//!   compara con los filtros y los reparte. Cada hook tiene su cola: sus ejecuciones van en
//!   orden y un hook lento no retrasa a los demás. Sin hooks, no se prepara ningún evento.
//! - `note.saved` se agrupa por nota y origen: sale tras `NOTE_SAVED_DELAY` sin escribir esa
//!   nota, o antes si la interfaz deja el día o se oculta (`settle`), al cambiar de día y al salir.
//! - Sin reintentos: los fallos, los tiempos agotados y las ejecuciones lentas (más de la mitad
//!   de su `timeout`) se apuntan en `hooks.log`.
//! - Los mismos eventos, con la misma envoltura, salen por `GET /v1/events` (SSE, `api.rs`):
//!   el hilo que reparte los publica en un canal (`subscribe`) mientras haya alguien conectado.
//! - `note.template` es un hook que responde: lo que el `command` escribe en stdout es el texto
//!   inicial de una nota nueva (`template`). No pasa por las colas: la interfaz espera su
//!   respuesta, con un tiempo límite corto. Si falla, la nota empieza vacía.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    io::{self, Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use chrono::{Local, NaiveDate, SecondsFormat};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::broadcast;

use crate::ops::Source;

/// Relativos a la carpeta de configuración.
pub const FILE: &str = "hooks/hooks.json";
pub const LOG: &str = "hooks/hooks.log";
/// Al superarlo, `hooks.log` empieza de nuevo.
const LOG_MAX_BYTES: u64 = 1024 * 1024;
/// Segundos, si el hook no dice otra cosa.
const DEFAULT_TIMEOUT: f64 = 10.0;
/// Rato sin escribir una nota tras el que sale su `note.saved`.
pub const NOTE_SAVED_DELAY: Duration = Duration::from_secs(5);
/// Lo que espera la aplicación al salir a que terminen los hooks.
const QUIT_WAIT: Duration = Duration::from_secs(5);
/// Lo que se apunta, como mucho, de la salida de error de un `command`.
const STDERR_MAX_CHARS: usize = 2000;
/// El hook que responde con el texto inicial de una nota nueva.
pub const TEMPLATE: &str = "note.template";
/// Tiempo límite de `note.template` si el hook no dice otra cosa, y el máximo que admite:
/// la interfaz espera la respuesta para mostrar la nota.
const TEMPLATE_TIMEOUT: Duration = Duration::from_secs(2);
const TEMPLATE_MAX_TIMEOUT: Duration = Duration::from_secs(5);
/// Lo más largo que puede ser el texto de `note.template`.
const TEMPLATE_MAX_BYTES: usize = 1024 * 1024;
/// Eventos que caben en el canal de SSE por cliente; uno que se quede atrás se desconecta.
const BUS_CAPACITY: usize = 256;

/// Todos los eventos (tabla «Eventos» de `docs/api.md`).
pub const EVENTS: &[&str] = &[
    "app.started",
    "app.quitting",
    "window.shown",
    "window.hidden",
    "day.started",
    "task.created",
    "task.updated",
    "task.completed",
    "task.started",
    "task.reopened",
    "task.deleted",
    "task.moved",
    "task.timerStarted",
    "task.timerPaused",
    "task.timerReset",
    "task.timerExpired",
    "task.due",
    "tasks.imported",
    "recurrence.set",
    "recurrence.cancelled",
    "recurring.created",
    "note.created",
    "note.saved",
    // No es un aviso: lo pide la interfaz (ver `TEMPLATE`), y `*` no lo incluye.
    "note.template",
];

/// Texto de una clave de `lang` con sus valores: `I18n::tr`, sin depender de Tauri.
pub type Tr = Arc<dyn Fn(&str, &[(&str, &str)]) -> String + Send + Sync>;

/// Apunta una línea en `hooks.log`, con la fecha y la hora. También la usa la API.
pub fn log(config_dir: &Path, line: &str) {
    let path = config_dir.join(LOG);
    let write = || -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let too_big = fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX_BYTES);
        let mut file = fs::OpenOptions::new().create(true).append(!too_big).write(true).truncate(too_big).open(&path)?;
        writeln!(file, "{} {line}", Local::now().format("%Y-%m-%d %H:%M:%S"))
    };
    if let Err(e) = write() {
        eprintln!("{}: {e} ({line})", path.display());
    }
}

// --- Eventos ---

/// Un evento, con lo que lleva su envoltura.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub name: &'static str,
    pub source: Source,
    pub data: Value,
    id: String,
    at: String,
}

impl Event {
    pub fn new(name: &'static str, source: Source, data: Value) -> Self {
        debug_assert!(EVENTS.contains(&name), "{name}");
        Self { name, source, data, id: ulid(), at: Local::now().to_rfc3339_opts(SecondsFormat::Secs, false) }
    }

    /// Lo que recibe el hook: por stdin (`command`) o en el cuerpo del POST (`webhook`).
    pub fn envelope(&self) -> Value {
        json!({ "event": self.name, "id": self.id, "at": self.at, "source": self.source, "data": self.data })
    }

    /// El día al que se refiere, para `match.date`: el de la nota, la tarea o el día que empieza;
    /// al importar, el día al que llegan.
    fn date(&self) -> Option<&str> {
        let d = &self.data;
        d["date"].as_str().or(d["task"]["date"].as_str()).or(d["to"].as_str())
    }

    /// El texto de la tarea, para `match.text`.
    fn text(&self) -> Option<&str> {
        self.data["task"]["text"].as_str().or(self.data["text"].as_str())
    }
}

/// Id ordenable por tiempo (ULID): 48 bits de milisegundos y 80 aleatorios, en base 32 de Crockford.
fn ulid() -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()) & ((1 << 48) - 1);
    let mut random = [0u8; 16];
    let _ = getrandom::fill(&mut random[6..]);
    let mut n = (ms << 80) | u128::from_be_bytes(random);
    let mut out = [0u8; 26];
    for c in out.iter_mut().rev() {
        *c = ALPHABET[(n & 31) as usize];
        n >>= 5;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// --- Lectura de hooks.json ---

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Command(String),
    Webhook { url: String, headers: Vec<(String, String)> },
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Filter {
    /// `AAAA-MM-DD`, `today`, `yesterday` o `tomorrow`: se resuelve al comparar.
    date: Option<String>,
    sources: Option<Vec<Source>>,
    /// En minúsculas.
    text: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hook {
    /// Posición en `hooks`, desde 1, para los avisos de `hooks.log`.
    pub number: usize,
    /// Vacío con `*`: todos.
    on: Vec<String>,
    pub action: Action,
    filter: Filter,
    pub timeout: Duration,
    /// Identifica su cola: el hook tal y como está escrito.
    key: String,
}

impl Hook {
    /// Responde con el texto de las notas nuevas: no recibe ningún otro evento.
    pub fn is_template(&self) -> bool {
        self.on == [TEMPLATE]
    }

    pub fn matches(&self, event: &Event, today: NaiveDate) -> bool {
        let listed = if self.on.is_empty() { event.name != TEMPLATE } else { self.on.iter().any(|e| e == event.name) };
        if !listed {
            return false;
        }
        if let Some(sources) = &self.filter.sources
            && !sources.contains(&event.source)
        {
            return false;
        }
        if let Some(date) = &self.filter.date
            && (event.date().is_none() || event.date() != resolve_date(date, today).as_deref())
        {
            return false;
        }
        match &self.filter.text {
            // Lo transcurrido no cuenta: «informe [30m]» sigue valiendo con `Informe [30m>5m]`.
            Some(text) => event.text().is_some_and(|t| {
                [t.to_string(), crate::tags::identity(t)].iter().any(|t| t.to_lowercase().contains(text))
            }),
            None => true,
        }
    }
}

fn resolve_date(text: &str, today: NaiveDate) -> Option<String> {
    match text {
        "today" => Some(today),
        "yesterday" => today.pred_opt(),
        "tomorrow" => today.succ_opt(),
        _ => crate::notes::parse_date(text).ok(),
    }
    .map(|d| d.to_string())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn list(self) -> Vec<String> {
        match self {
            OneOrMany::One(one) => vec![one],
            OneOrMany::Many(many) => many,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHook {
    on: OneOrMany,
    command: Option<String>,
    webhook: Option<String>,
    headers: Option<BTreeMap<String, String>>,
    #[serde(rename = "match")]
    filter: Option<RawMatch>,
    timeout: Option<f64>,
    #[allow(dead_code)]
    enabled: Option<bool>,
    /// Para que el usuario se deje notas.
    #[allow(dead_code)]
    description: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMatch {
    date: Option<String>,
    source: Option<OneOrMany>,
    text: Option<String>,
}

/// Lo que no se ha podido leer: el hook (`None`, el archivo) y el motivo, una clave de
/// `lang` (`hooks.reason.*`) con sus valores.
#[derive(Debug, PartialEq)]
pub struct Problem {
    pub number: Option<usize>,
    pub reason: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl Problem {
    fn new(number: Option<usize>, reason: &'static str, args: &[(&'static str, &str)]) -> Self {
        Self { number, reason, args: args.iter().map(|(k, v)| (*k, v.to_string())).collect() }
    }

    fn text(&self, tr: &Tr) -> String {
        let args: Vec<(&str, &str)> = self.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let reason = tr(self.reason, &args);
        match self.number {
            Some(n) => tr("hooks.ignored", &[("number", &n.to_string()), ("reason", &reason)]),
            None => tr("hooks.fileIgnored", &[("reason", &reason)]),
        }
    }
}

/// Lee `hooks.json`: los hooks activos y bien escritos, y lo que se ha ignorado.
pub fn parse(text: &str) -> (Vec<Hook>, Vec<Problem>) {
    let value: Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(value) => value,
        Err(e) => return (Vec::new(), vec![Problem::new(None, "hooks.reason.json", &[("error", &e.to_string())])]),
    };
    let Some(list) = value.get("hooks").and_then(Value::as_array) else {
        return (Vec::new(), vec![Problem::new(None, "hooks.reason.noList", &[])]);
    };
    let mut hooks = Vec::new();
    let mut problems = Vec::new();
    for (i, item) in list.iter().enumerate() {
        if item.get("enabled") == Some(&Value::Bool(false)) {
            continue;
        }
        match hook(i + 1, item) {
            Ok(hook) => hooks.push(hook),
            Err(problem) => problems.push(problem),
        }
    }
    (hooks, problems)
}

fn hook(number: usize, item: &Value) -> Result<Hook, Problem> {
    let fail = |reason: &'static str, args: &[(&'static str, &str)]| Problem::new(Some(number), reason, args);
    let raw: RawHook = serde_json::from_value(item.clone()).map_err(|e| fail("hooks.reason.format", &[("error", &e.to_string())]))?;

    let on = raw.on.list();
    if on.is_empty() {
        return Err(fail("hooks.reason.noEvent", &[]));
    }
    let on = if on.iter().any(|e| e == "*") { Vec::new() } else { on };
    if let Some(unknown) = on.iter().find(|e| !EVENTS.contains(&e.as_str())) {
        return Err(fail("hooks.reason.event", &[("event", unknown)]));
    }
    let template = on.iter().any(|e| e == TEMPLATE);
    if template && on.len() > 1 {
        return Err(fail("hooks.reason.templateAlone", &[]));
    }
    if template && raw.command.is_none() {
        return Err(fail("hooks.reason.templateCommand", &[]));
    }

    let action = match (raw.command, raw.webhook) {
        (Some(command), None) => {
            if command.trim().is_empty() {
                return Err(fail("hooks.reason.action", &[]));
            }
            if raw.headers.is_some() {
                return Err(fail("hooks.reason.headers", &[]));
            }
            Action::Command(command)
        }
        (None, Some(url)) => {
            if !local_url(&url) {
                return Err(fail("hooks.reason.notLocal", &[("url", &url)]));
            }
            let headers: Vec<(String, String)> = raw.headers.unwrap_or_default().into_iter().collect();
            for (name, value) in &headers {
                let valid = ureq::http::HeaderName::from_bytes(name.as_bytes()).is_ok()
                    && ureq::http::HeaderValue::from_str(value).is_ok();
                if !valid {
                    return Err(fail("hooks.reason.header", &[("name", name)]));
                }
            }
            Action::Webhook { url, headers }
        }
        _ => return Err(fail("hooks.reason.action", &[])),
    };

    let timeout = match raw.timeout {
        Some(seconds) => Duration::try_from_secs_f64(seconds).ok().filter(|t| !t.is_zero()).ok_or_else(|| fail("hooks.reason.timeout", &[]))?,
        None if template => TEMPLATE_TIMEOUT,
        None => Duration::from_secs_f64(DEFAULT_TIMEOUT),
    };
    if template && timeout > TEMPLATE_MAX_TIMEOUT {
        return Err(fail("hooks.reason.templateTimeout", &[("max", &TEMPLATE_MAX_TIMEOUT.as_secs().to_string())]));
    }

    let mut filter = Filter::default();
    if let Some(m) = raw.filter {
        if let Some(date) = m.date {
            // Cualquier día sirve para comprobar que se entiende.
            let any_day = NaiveDate::from_ymd_opt(2000, 6, 15).unwrap_or_default();
            if resolve_date(&date, any_day).is_none() {
                return Err(fail("hooks.reason.date", &[("date", &date)]));
            }
            filter.date = Some(date);
        }
        if let Some(sources) = m.source {
            let sources = sources
                .list()
                .into_iter()
                .map(|s| Source::parse(&s).ok_or(s))
                .collect::<Result<Vec<_>, String>>()
                .map_err(|s| fail("hooks.reason.source", &[("source", &s)]))?;
            filter.sources = Some(sources);
        }
        filter.text = m.text.map(|t| t.to_lowercase());
    }
    Ok(Hook { number, on, action, filter, timeout, key: format!("{number}:{item}") })
}

/// Solo `http://` a este equipo: `localhost`, `127.0.0.0/8` o `[::1]`, sin usuario ni contraseña.
/// (Sin TLS: el cliente HTTP no lo trae, y a `127.0.0.1` no hace falta; ver «Seguridad».)
pub fn local_url(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    let Some(authority) = uri.authority() else { return false };
    if uri.scheme_str() != Some("http") || authority.as_str().contains('@') {
        return false;
    }
    let host = authority.host();
    host.eq_ignore_ascii_case("localhost")
        || host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// La plantilla de `hooks.json`, sin hooks, con las explicaciones en el idioma actual.
pub fn template(tr: &Tr) -> String {
    let text = tr("hooks.template", &[("events", &EVENTS.join(", "))]);
    let lines: Vec<&str> = text.split('\n').collect();
    let value = json!({ "description": lines, "hooks": [] });
    serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"
}

// --- note.saved agrupado ---

/// Los `note.saved` que esperan a que se deje de escribir, uno por nota y origen.
#[derive(Default)]
pub struct NoteSaves {
    pending: Vec<(Instant, Event)>,
}

impl NoteSaves {
    /// Una escritura: sustituye a la anterior de la misma nota y origen, y vuelve a esperar.
    pub fn wrote(&mut self, event: Event, now: Instant) {
        let key = |e: &Event| (e.data["date"].as_str().map(String::from), e.source);
        let k = key(&event);
        self.pending.retain(|(_, e)| key(e) != k);
        self.pending.push((now + NOTE_SAVED_DELAY, event));
    }

    /// Los que ya han esperado bastante, en orden.
    pub fn due(&mut self, now: Instant) -> Vec<Event> {
        let (due, wait) = std::mem::take(&mut self.pending).into_iter().partition(|(at, _)| *at <= now);
        self.pending = wait;
        due.into_iter().map(|(_, e)| e).collect()
    }

    /// Todos, sin esperar más.
    pub fn settle(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.pending).into_iter().map(|(_, e)| e).collect()
    }

    pub fn next(&self) -> Option<Instant> {
        self.pending.iter().map(|(at, _)| *at).min()
    }
}

// --- Reparto ---

enum Msg {
    Event(Event),
    /// Sacar ya los `note.saved` que esperan.
    Settle,
    Reload(Vec<Arc<Hook>>),
    /// Sacar los que esperan y este último evento, y avisar.
    Quit(Event, mpsc::Sender<()>),
}

/// Un evento tal y como sale por SSE: su nombre, su id y la envoltura en JSON.
#[derive(Debug)]
pub struct Published {
    pub name: &'static str,
    pub id: String,
    pub body: Arc<String>,
}

/// Los hooks en marcha. Va en el estado de Tauri.
pub struct Hooks {
    tx: mpsc::Sender<Msg>,
    /// Hay algún hook de eventos: si no (y no hay nadie en SSE), no se preparan los eventos.
    has_hooks: AtomicBool,
    /// Los clientes de `GET /v1/events`. Sin ninguno, publicar no cuesta nada.
    bus: broadcast::Sender<Arc<Published>>,
    /// Los hooks de `note.template`, que no pasan por el hilo que reparte.
    templates: Mutex<Vec<Arc<Hook>>>,
    quitting: AtomicBool,
    workers: Arc<Workers>,
    dir: PathBuf,
    tr: Tr,
    /// Lo último que se leyó de `hooks.json`: un editor que guarda en varios pasos avisa
    /// varias veces, y sin cambios no se recarga (ni se repiten los avisos en `hooks.log`).
    last: Mutex<Option<String>>,
}

impl Hooks {
    /// Crea la plantilla si no hay `hooks.json`, lo lee y arranca el hilo que reparte los
    /// eventos. `api_port` es el puerto si la API está activada (lo reciben los `command`).
    pub fn start(config_dir: &Path, api_port: Option<u16>, tr: Tr) -> Self {
        let path = config_dir.join(FILE);
        if !path.exists() {
            let created = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::write(&path, template(&tr)));
            if let Err(e) = created {
                log(config_dir, &tr("hooks.readError", &[("error", &e.to_string())]));
            }
        }
        let (hooks, templates) = split(load(config_dir, &tr));
        let (tx, rx) = mpsc::channel();
        let (bus, _) = broadcast::channel(BUS_CAPACITY);
        let runner = Runner { dir: config_dir.to_path_buf(), api_port, tr: tr.clone() };
        let workers = Arc::new(Workers { queues: Mutex::new(HashMap::new()), idle: Condvar::new(), runner });
        let this = Self {
            tx,
            has_hooks: AtomicBool::new(!hooks.is_empty()),
            bus: bus.clone(),
            templates: Mutex::new(templates),
            quitting: AtomicBool::new(false),
            workers: workers.clone(),
            dir: config_dir.to_path_buf(),
            tr,
            last: Mutex::new(fs::read_to_string(&path).ok()),
        };
        let spawned = thread::Builder::new().name("hooks".into()).spawn(move || dispatch(rx, hooks, workers, bus));
        if let Err(e) = spawned {
            this.has_hooks.store(false, Ordering::SeqCst);
            log(config_dir, &(this.tr)("hooks.readError", &[("error", &e.to_string())]));
        }
        this
    }

    /// Hay a quién avisar: algún hook de eventos o algún cliente de SSE.
    pub fn listening(&self) -> bool {
        self.has_hooks.load(Ordering::Relaxed) || self.bus.receiver_count() > 0
    }

    /// Un cliente de SSE: recibe todos los eventos mientras no suelte el receptor.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Published>> {
        self.bus.subscribe()
    }

    /// El texto inicial de la nota nueva de `date`: lo que escribe en stdout el primer hook de
    /// `note.template` que coincide. `None` si no hay ninguno o si falla (se apunta en `hooks.log`).
    pub fn template(&self, date: &str, path: &str) -> Option<String> {
        let templates = self.templates.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if templates.is_empty() {
            return None;
        }
        let event = Event::new(TEMPLATE, Source::Ui, json!({ "date": date, "path": path }));
        let hook = templates.iter().find(|h| h.matches(&event, crate::ops::today()))?;
        self.workers.runner.template(hook, &event)
    }

    pub fn emit(&self, event: Event) {
        if self.listening() {
            let _ = self.tx.send(Msg::Event(event));
        }
    }

    /// Saca ya los `note.saved` que esperan: la interfaz ha dejado el día o se ha ocultado.
    pub fn settle(&self) {
        if self.listening() {
            let _ = self.tx.send(Msg::Settle);
        }
    }

    /// Ha cambiado `hooks.json`.
    pub fn reload(&self) {
        let text = fs::read_to_string(self.dir.join(FILE)).ok();
        {
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if *last == text {
                return;
            }
            *last = text;
        }
        let (hooks, templates) = split(load(&self.dir, &self.tr));
        self.has_hooks.store(!hooks.is_empty(), Ordering::SeqCst);
        *self.templates.lock().unwrap_or_else(|e| e.into_inner()) = templates;
        let _ = self.tx.send(Msg::Reload(hooks));
    }

    /// Al salir, después de guardar: saca los `note.saved` pendientes, emite `app.quitting` y
    /// espera a que terminen los hooks, como mucho `QUIT_WAIT`. Lo que no termine se apunta.
    pub fn quit(&self) {
        if !self.listening() || self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        let deadline = Instant::now() + QUIT_WAIT;
        let (done, wait) = mpsc::channel();
        let event = Event::new("app.quitting", Source::System, json!({}));
        if self.tx.send(Msg::Quit(event, done)).is_ok() {
            let _ = wait.recv_timeout(QUIT_WAIT);
        }
        let left = self.workers.wait_idle(deadline);
        if left > 0 {
            log(&self.dir, &(self.tr)("hooks.unfinished", &[("count", &left.to_string())]));
        }
    }
}

/// Emite un evento de la aplicación (los de las operaciones los emite `ops.rs`).
pub fn emit<R: Runtime>(app: &AppHandle<R>, name: &'static str, source: Source, data: Value) {
    if let Some(hooks) = app.try_state::<Hooks>()
        && hooks.listening()
    {
        hooks.emit(Event::new(name, source, data));
    }
}

/// Lo llama el vigilante de `config.rs` al cambiar `hooks.json`.
pub fn reload<R: Runtime>(app: &AppHandle<R>) {
    if let Some(hooks) = app.try_state::<Hooks>() {
        hooks.reload();
    }
}

/// Separa los hooks de eventos de los de `note.template`.
fn split(hooks: Vec<Arc<Hook>>) -> (Vec<Arc<Hook>>, Vec<Arc<Hook>>) {
    hooks.into_iter().partition(|h| !h.is_template())
}

/// Lee `hooks.json` y apunta lo que se ignora. Si no existe, no hay hooks.
fn load(config_dir: &Path, tr: &Tr) -> Vec<Arc<Hook>> {
    let text = match fs::read_to_string(config_dir.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            log(config_dir, &tr("hooks.readError", &[("error", &e.to_string())]));
            return Vec::new();
        }
    };
    let (hooks, problems) = parse(&text);
    for problem in problems {
        log(config_dir, &problem.text(tr));
    }
    hooks.into_iter().map(Arc::new).collect()
}

/// El hilo que reparte: compara cada evento con los hooks y lo pone en sus colas, lo publica
/// para SSE, y saca los `note.saved` cuando toca.
fn dispatch(rx: mpsc::Receiver<Msg>, mut hooks: Vec<Arc<Hook>>, workers: Arc<Workers>, bus: broadcast::Sender<Arc<Published>>) {
    let send = |hooks: &[Arc<Hook>], event: &Event| send(hooks, &workers, &bus, event);
    let mut saves = NoteSaves::default();
    loop {
        let msg = match saves.next() {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(msg) => Some(msg),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => return,
            },
        };
        match msg {
            Some(Msg::Event(event)) if event.name == "note.saved" => saves.wrote(event, Instant::now()),
            Some(Msg::Event(event)) => send(&hooks, &event),
            Some(Msg::Settle) => saves.settle().iter().for_each(|e| send(&hooks, e)),
            Some(Msg::Reload(next)) => hooks = next,
            Some(Msg::Quit(event, done)) => {
                saves.settle().iter().for_each(|e| send(&hooks, e));
                send(&hooks, &event);
                let _ = done.send(());
            }
            None => {}
        }
        saves.due(Instant::now()).iter().for_each(|e| send(&hooks, e));
    }
}

/// A los hooks que coinciden y, si hay alguien conectado, a SSE. La envoltura se prepara una
/// vez y solo si alguien la va a recibir.
fn send(hooks: &[Arc<Hook>], workers: &Arc<Workers>, bus: &broadcast::Sender<Arc<Published>>, event: &Event) {
    let today = crate::ops::today();
    let mut body = None;
    for hook in hooks.iter().filter(|h| h.matches(event, today)) {
        let body = body.get_or_insert_with(|| Arc::new(event.envelope().to_string())).clone();
        workers.push(Job { hook: hook.clone(), event: event.name, body });
    }
    if bus.receiver_count() > 0 {
        let body = body.unwrap_or_else(|| Arc::new(event.envelope().to_string()));
        // Falla solo si se acaban de ir todos: no hay a quién avisar.
        let _ = bus.send(Arc::new(Published { name: event.name, id: event.id.clone(), body }));
    }
}

#[derive(Clone)]
struct Job {
    hook: Arc<Hook>,
    event: &'static str,
    body: Arc<String>,
}

/// Una cola por hook, cada una con su hilo mientras tenga trabajo. La ejecución en curso sigue
/// en la cola hasta que termina: sin colas, no queda nada por hacer.
struct Workers {
    queues: Mutex<HashMap<String, VecDeque<Job>>>,
    idle: Condvar,
    runner: Runner,
}

impl Workers {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, VecDeque<Job>>> {
        self.queues.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(self: &Arc<Self>, job: Job) {
        let key = job.hook.key.clone();
        let mut queues = self.lock();
        if let Some(queue) = queues.get_mut(&key) {
            queue.push_back(job);
            return;
        }
        queues.insert(key.clone(), VecDeque::from([job]));
        drop(queues);
        let me = self.clone();
        let worker_key = key.clone();
        if let Err(e) = thread::Builder::new().name("hook".into()).spawn(move || me.work(&worker_key)) {
            self.lock().remove(&key);
            self.idle.notify_all();
            log(&self.runner.dir, &(self.runner.tr)("hooks.readError", &[("error", &e.to_string())]));
        }
    }

    fn work(&self, key: &str) {
        loop {
            let Some(job) = self.lock().get(key).and_then(|q| q.front().cloned()) else { return };
            self.runner.run(&job);
            let mut queues = self.lock();
            let Some(queue) = queues.get_mut(key) else { return };
            queue.pop_front();
            if queue.is_empty() {
                queues.remove(key);
                self.idle.notify_all();
                return;
            }
        }
    }

    /// Espera a que no quede nada, como mucho hasta `deadline`; devuelve cuántas quedan.
    fn wait_idle(&self, deadline: Instant) -> usize {
        let mut queues = self.lock();
        while !queues.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            queues = self.idle.wait_timeout(queues, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        queues.values().map(VecDeque::len).sum()
    }
}

// --- Ejecución ---

enum Failure {
    TimedOut,
    Failed(String),
}

struct Runner {
    dir: PathBuf,
    api_port: Option<u16>,
    tr: Tr,
}

impl Runner {
    fn run(&self, job: &Job) {
        let started = Instant::now();
        let result = match &job.hook.action {
            Action::Command(line) => self.command(line, job, false).map(|_| ()),
            Action::Webhook { url, headers } => self.webhook(url, headers, job),
        };
        self.report(job, started.elapsed(), result);
    }

    /// `note.template`: lo que escribe el `command` en stdout, en UTF-8. Un fallo, un tiempo
    /// agotado o una salida que no es texto dan `None` (la nota empieza vacía) y se apuntan.
    fn template(&self, hook: &Arc<Hook>, event: &Event) -> Option<String> {
        let Action::Command(line) = &hook.action else { return None };
        let job = Job { hook: hook.clone(), event: event.name, body: Arc::new(event.envelope().to_string()) };
        let started = Instant::now();
        let max = (TEMPLATE_MAX_BYTES / 1024).to_string();
        let text = self
            .command(line, &job, true)
            .and_then(|out| template_text(out).map_err(|key| Failure::Failed((self.tr)(key, &[("max", &max)]))));
        let (text, result) = match text {
            Ok(text) => (Some(text), Ok(())),
            Err(failure) => (None, Err(failure)),
        };
        self.report(&job, started.elapsed(), result);
        text
    }

    /// Apunta en `hooks.log` un fallo, un tiempo agotado o una ejecución lenta.
    fn report(&self, job: &Job, took: Duration, result: Result<(), Failure>) {
        let (number, seconds) = (job.hook.number.to_string(), format!("{:.1}", took.as_secs_f64()));
        let line = match result {
            Ok(()) if took > job.hook.timeout / 2 => {
                (self.tr)("hooks.slow", &[("number", &number), ("event", job.event), ("seconds", &seconds)])
            }
            Ok(()) => return,
            Err(Failure::TimedOut) => {
                let limit = format!("{}", job.hook.timeout.as_secs_f64());
                (self.tr)("hooks.timedOut", &[("number", &number), ("event", job.event), ("seconds", &limit)])
            }
            Err(Failure::Failed(error)) => {
                (self.tr)("hooks.failed", &[("number", &number), ("event", job.event), ("error", &error)])
            }
        };
        log(&self.dir, &line);
    }

    /// El JSON por stdin, nunca en la línea de comandos. La línea la interpreta la consola del
    /// sistema (`cmd /C`, o `sh -c`), sin ventana, en la carpeta `hooks`. Con `capture`, devuelve
    /// lo que escribe en stdout (como mucho `TEMPLATE_MAX_BYTES` y uno más, para saber si se pasa);
    /// si no, stdout se descarta.
    fn command(&self, line: &str, job: &Job, capture: bool) -> Result<Vec<u8>, Failure> {
        let started = Instant::now();
        let mut command = shell(line);
        command
            .current_dir(self.dir.join("hooks"))
            .stdin(Stdio::piped())
            .stdout(if capture { Stdio::piped() } else { Stdio::null() })
            .stderr(Stdio::piped())
            .env("GNOTES_EVENT", job.event);
        // Solo con la API activada: con ella apagada no hay a quién llamar.
        let token = fs::read_to_string(self.dir.join(crate::api::TOKEN)).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        match self.api_port {
            Some(port) => command.env("GNOTES_API_URL", format!("http://127.0.0.1:{port}/v1")),
            None => command.env_remove("GNOTES_API_URL"),
        };
        match token.filter(|_| self.api_port.is_some()) {
            Some(token) => command.env("GNOTES_API_TOKEN", token),
            None => command.env_remove("GNOTES_API_TOKEN"),
        };
        let mut child = command.spawn().map_err(|e| Failure::Failed(e.to_string()))?;

        // En hilos aparte: un programa que no lee stdin, o que escribe mucho, no bloquea la espera.
        if let Some(mut stdin) = child.stdin.take() {
            let body = job.body.clone();
            let _ = thread::Builder::new().name("hook-stdin".into()).spawn(move || {
                let _ = stdin.write_all(body.as_bytes());
            });
        }
        let (out_tx, out_rx) = mpsc::channel();
        if let Some(mut stdout) = child.stdout.take() {
            let _ = thread::Builder::new().name("hook-stdout".into()).spawn(move || {
                let mut text = Vec::new();
                let _ = (&mut stdout).take(TEMPLATE_MAX_BYTES as u64 + 1).read_to_end(&mut text);
                let _ = out_tx.send(text);
                let _ = io::copy(&mut stdout, &mut io::sink());
            });
        }
        let (err_tx, err_rx) = mpsc::channel();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = thread::Builder::new().name("hook-stderr".into()).spawn(move || {
                let mut text = Vec::new();
                let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut text);
                let _ = err_tx.send(String::from_utf8_lossy(&text).into_owned());
                let _ = io::copy(&mut stderr, &mut io::sink());
            });
        }

        let deadline = started + job.hook.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    kill_tree(&mut child);
                    return Err(Failure::TimedOut);
                }
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(Failure::Failed(e.to_string())),
            }
        };
        if status.success() {
            if !capture {
                return Ok(Vec::new());
            }
            // Lo que falte por leer, dentro del mismo tiempo límite (un programa lanzado por el
            // hook podría dejar stdout abierto).
            let left = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(100));
            return out_rx.recv_timeout(left).map_err(|_| Failure::TimedOut);
        }
        let code = status.code().map_or("?".to_string(), |c| c.to_string());
        let mut error = (self.tr)("hooks.exitCode", &[("code", &code)]);
        let stderr = err_rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
        let stderr = stderr.trim();
        if !stderr.is_empty() {
            let short: String = stderr.chars().take(STDERR_MAX_CHARS).collect();
            error = format!("{error}: {}", short.replace(['\r', '\n'], " "));
        }
        Err(Failure::Failed(error))
    }

    /// POST con el JSON. Sin redirecciones ni proxy, para no acabar fuera del equipo.
    fn webhook(&self, url: &str, headers: &[(String, String)], job: &Job) -> Result<(), Failure> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(job.hook.timeout))
            .build()
            .into();
        let mut request = agent.post(url).header("Content-Type", "application/json").header("X-GNotes-Event", job.event);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        match request.send(job.body.as_str()) {
            Ok(response) if response.status().is_success() => Ok(()),
            Ok(response) => {
                Err(Failure::Failed((self.tr)("hooks.httpStatus", &[("status", &response.status().as_u16().to_string())])))
            }
            Err(ureq::Error::Timeout(_)) => Err(Failure::TimedOut),
            Err(e) => Err(Failure::Failed(e.to_string())),
        }
    }
}

/// La salida de `note.template` como texto: UTF-8 (sin BOM) y no más de `TEMPLATE_MAX_BYTES`.
/// Si no, la clave de `lang` del motivo (con `{max}`, en KB).
fn template_text(out: Vec<u8>) -> Result<String, &'static str> {
    if out.len() > TEMPLATE_MAX_BYTES {
        return Err("hooks.templateTooLong");
    }
    let text = String::from_utf8(out).map_err(|_| "hooks.templateNotText")?;
    Ok(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn shell(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into()));
    // `/S`: quita las comillas de fuera y ejecuta el resto tal cual.
    command.raw_arg(format!("/D /S /C \"{line}\"")).creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(windows))]
fn shell(line: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(line);
    command
}

/// Corta el programa y los que haya lanzado (la consola lanza el que se le pide).
fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Result<Hook, Problem> {
        let (mut hooks, mut problems) = parse(&format!(r#"{{ "hooks": [{text}] }}"#));
        match (hooks.pop(), problems.pop()) {
            (Some(hook), None) => Ok(hook),
            (None, Some(problem)) => Err(problem),
            other => panic!("{other:?}"),
        }
    }

    fn reason(text: &str) -> &'static str {
        one(text).unwrap_err().reason
    }

    fn event(name: &'static str, source: Source, data: Value) -> Event {
        Event::new(name, source, data)
    }

    #[test]
    fn reads_hooks() {
        let text = r#"{
            "description": ["anything"],
            "hooks": [
                { "on": "task.completed", "command": "powershell -File x.ps1" },
                { "on": ["day.started", "note.saved"], "webhook": "http://localhost:5678/x", "headers": { "X-Secret": "s" } },
                { "on": "*", "command": "x", "match": { "date": "today", "source": ["ui", "api"], "text": "Pan" }, "timeout": 30, "description": "mine" },
                { "on": "task.created", "command": "x", "enabled": false, "unknown": 1 },
                { "on": "task.created", "command": "x", "enabled": true }
            ]
        }"#;
        let (hooks, problems) = parse(text);
        assert_eq!(problems, []);
        assert_eq!(hooks.iter().map(|h| h.number).collect::<Vec<_>>(), [1, 2, 3, 5]);
        assert_eq!(hooks[0].action, Action::Command("powershell -File x.ps1".into()));
        assert_eq!(hooks[0].timeout, Duration::from_secs(10));
        assert_eq!(
            hooks[1].action,
            Action::Webhook { url: "http://localhost:5678/x".into(), headers: vec![("X-Secret".into(), "s".into())] }
        );
        assert_eq!(hooks[1].on, ["day.started", "note.saved"]);
        assert!(hooks[2].on.is_empty());
        assert_eq!(hooks[2].timeout, Duration::from_secs(30));
        assert_eq!(hooks[2].filter.sources, Some(vec![Source::Ui, Source::Api]));
        assert_eq!(hooks[2].filter.text.as_deref(), Some("pan"));
        assert_ne!(hooks[0].key, hooks[3].key);
    }

    #[test]
    fn a_bad_hook_is_ignored_and_the_rest_kept() {
        let (hooks, problems) = parse(
            r#"{ "hooks": [
                { "on": "task.created", "comand": "typo" },
                { "on": "task.created", "command": "ok" },
                { "on": "task.finished", "command": "x" }
            ] }"#,
        );
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].number, 2);
        assert_eq!(problems.iter().map(|p| (p.number, p.reason)).collect::<Vec<_>>(), [
            (Some(1), "hooks.reason.format"),
            (Some(3), "hooks.reason.event"),
        ]);
        assert_eq!(problems[1].args, [("event", "task.finished".to_string())]);
    }

    #[test]
    fn rejects_malformed_hooks() {
        assert_eq!(reason(r#"{ "on": [], "command": "x" }"#), "hooks.reason.noEvent");
        assert_eq!(reason(r#"{ "on": "*" }"#), "hooks.reason.action");
        assert_eq!(reason(r#"{ "on": "*", "command": "  " }"#), "hooks.reason.action");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "webhook": "http://localhost/" }"#), "hooks.reason.action");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "headers": { "a": "b" } }"#), "hooks.reason.headers");
        assert_eq!(reason(r#"{ "on": "*", "webhook": "http://localhost/", "headers": { "a b": "c" } }"#), "hooks.reason.header");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "timeout": 0 }"#), "hooks.reason.timeout");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "timeout": -3 }"#), "hooks.reason.timeout");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "match": { "date": "2026-02-30" } }"#), "hooks.reason.date");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "match": { "source": "user" } }"#), "hooks.reason.source");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "match": { "day": "today" } }"#), "hooks.reason.format");
        assert_eq!(reason(r#"{ "on": "*", "command": "x", "enabled": "no" }"#), "hooks.reason.format");
    }

    #[test]
    fn rejects_a_broken_file() {
        let (hooks, problems) = parse("{ \"hooks\": [ ");
        assert!(hooks.is_empty());
        assert_eq!((problems[0].number, problems[0].reason), (None, "hooks.reason.json"));
        assert_eq!(parse(r#"{ "description": "x" }"#).1[0].reason, "hooks.reason.noList");
        // Con BOM, como lo guarda a veces el Bloc de notas.
        assert_eq!(parse("\u{feff}{ \"hooks\": [] }"), (vec![], vec![]));
    }

    #[test]
    fn webhooks_only_go_to_this_computer() {
        for url in [
            "http://localhost:5678/webhook/new-day",
            "http://LOCALHOST/",
            "http://127.0.0.1/",
            "http://127.8.9.10:80/x?y=1",
            "http://[::1]:5678/",
        ] {
            assert!(local_url(url), "{url}");
            assert!(one(&format!(r#"{{ "on": "*", "webhook": "{url}" }}"#)).is_ok(), "{url}");
        }
        for url in [
            "http://example.com/",
            "https://localhost/",
            "ftp://localhost/",
            "http://10.0.0.1/",
            "http://0.0.0.0/",
            "http://192.168.1.2:5678/",
            "http://127.0.0.1.evil.com/",
            "http://localhost.evil.com/",
            "http://evil.com@127.0.0.1/",
            "http://127.0.0.1@evil.com/",
            "http://[::ffff:127.0.0.1]/",
            "http://[2001:db8::1]/",
            "http://2130706433/",
            "localhost:5678",
            "/webhook",
            "",
        ] {
            assert!(!local_url(url), "{url}");
        }
        let problem = one(r#"{ "on": "*", "webhook": "http://example.com/hook" }"#).unwrap_err();
        assert_eq!((problem.reason, problem.args), ("hooks.reason.notLocal", vec![("url", "http://example.com/hook".to_string())]));
    }

    #[test]
    fn the_template_has_no_hooks_and_reads_fine() {
        let dir = tempfile::tempdir().unwrap();
        let i18n = Arc::new(crate::i18n::I18n::new(dir.path(), dir.path().join("window.json"), Some("en".into())).unwrap());
        let tr: Tr = Arc::new(move |k, a| i18n.tr(k, a));
        let text = template(&tr);
        assert_eq!(parse(&text), (vec![], vec![]));
        let value: Value = serde_json::from_str(&text).unwrap();
        let lines = value["description"].as_array().unwrap();
        assert!(lines.len() > 1);
        assert!(lines.iter().any(|l| l.as_str().unwrap().contains("recurrence.cancelled")));
    }

    #[test]
    fn match_filters() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let task = |date: &str, text: &str| json!({ "task": { "id": 1, "date": date, "text": text, "done": true } });
        let done = event("task.completed", Source::Ui, task("2026-12-22", "Comprar PAN integral"));

        let hook = |rest: &str| one(&format!(r#"{{ "command": "x", {rest} }}"#)).unwrap();
        assert!(hook(r#""on": "task.completed""#).matches(&done, today));
        assert!(hook(r#""on": "*""#).matches(&done, today));
        assert!(hook(r#""on": ["task.created", "task.completed"]"#).matches(&done, today));
        assert!(!hook(r#""on": "task.created""#).matches(&done, today));

        // source: uno o varios.
        assert!(hook(r#""on": "*", "match": { "source": "ui" }"#).matches(&done, today));
        assert!(hook(r#""on": "*", "match": { "source": ["api", "ui"] }"#).matches(&done, today));
        assert!(!hook(r#""on": "*", "match": { "source": "hook" }"#).matches(&done, today));

        // date: fija o relativa, resuelta al comparar.
        assert!(hook(r#""on": "*", "match": { "date": "today" }"#).matches(&done, today));
        assert!(hook(r#""on": "*", "match": { "date": "2026-12-22" }"#).matches(&done, today));
        assert!(!hook(r#""on": "*", "match": { "date": "yesterday" }"#).matches(&done, today));
        let next_day = today.succ_opt().unwrap();
        assert!(hook(r#""on": "*", "match": { "date": "yesterday" }"#).matches(&done, next_day));

        // text: contiene, sin distinguir mayúsculas.
        assert!(hook(r#""on": "*", "match": { "text": "pan" }"#).matches(&done, today));
        assert!(!hook(r#""on": "*", "match": { "text": "leche" }"#).matches(&done, today));
        // El tiempo transcurrido de un temporizador no impide que coincida; pedirlo, también vale.
        let paused = event("task.timerPaused", Source::Ui, task("2026-12-22", "Informe [30m>5m]"));
        assert!(hook(r#""on": "*", "match": { "text": "informe [30m]" }"#).matches(&paused, today));
        assert!(hook(r#""on": "task.timerPaused", "match": { "text": ">5m" }"#).matches(&paused, today));
        assert!(!hook(r#""on": "*", "match": { "text": "informe [45m]" }"#).matches(&paused, today));
        let deleted = event("task.deleted", Source::Api, json!({ "id": 1, "date": "2026-12-22", "text": "Pan", "descendants": 0 }));
        assert!(hook(r#""on": "*", "match": { "text": "PAN", "date": "today" }"#).matches(&deleted, today));

        // Todos los filtros a la vez.
        let all = hook(r#""on": "*", "match": { "date": "today", "source": "ui", "text": "integral" }"#);
        assert!(all.matches(&done, today));
        assert!(!all.matches(&event("task.completed", Source::Mcp, task("2026-12-22", "Comprar PAN integral")), today));

        // Un evento sin día ni texto no pasa esos filtros.
        let started = event("app.started", Source::System, json!({ "version": "0.4.0" }));
        assert!(!hook(r#""on": "*", "match": { "date": "today" }"#).matches(&started, today));
        assert!(!hook(r#""on": "*", "match": { "text": "x" }"#).matches(&started, today));
        assert!(hook(r#""on": "*", "match": { "source": "system" }"#).matches(&started, today));
        // Las notas, el día que empieza y lo importado tienen día.
        let note = event("note.saved", Source::Ui, json!({ "date": "2026-12-22", "path": "x.md" }));
        assert!(hook(r#""on": "*", "match": { "date": "today" }"#).matches(&note, today));
        let imported = event("tasks.imported", Source::Ui, json!({ "from": "2026-12-21", "to": "2026-12-22", "count": 2 }));
        assert!(hook(r#""on": "*", "match": { "date": "today" }"#).matches(&imported, today));
    }

    #[test]
    fn envelope() {
        let e = event("day.started", Source::System, json!({ "date": "2026-12-22", "previous": null }));
        let v = e.envelope();
        assert_eq!((v["event"].as_str(), v["source"].as_str()), (Some("day.started"), Some("system")));
        assert_eq!(v["data"]["date"], "2026-12-22");
        assert_eq!(v["id"].as_str().unwrap().len(), 26);
        assert!(chrono::DateTime::parse_from_rfc3339(v["at"].as_str().unwrap()).is_ok());
        assert_ne!(ulid(), ulid());
    }

    #[test]
    fn note_saved_is_grouped() {
        let saved = |date: &str, source: Source, n: u32| event("note.saved", source, json!({ "date": date, "path": format!("{n}") }));
        let path = |e: &Event| e.data["path"].as_str().unwrap().to_string();
        let t0 = Instant::now();
        let s = |secs: u64| t0 + Duration::from_secs(secs);
        let mut saves = NoteSaves::default();
        assert_eq!(saves.next(), None);

        // Tres guardados seguidos de la misma nota: uno solo, con el último, 5 s después del último.
        saves.wrote(saved("2026-12-22", Source::Ui, 1), s(0));
        saves.wrote(saved("2026-12-22", Source::Ui, 2), s(2));
        saves.wrote(saved("2026-12-22", Source::Ui, 3), s(4));
        assert_eq!(saves.next(), Some(s(9)));
        assert!(saves.due(s(8)).is_empty());
        let due = saves.due(s(9));
        assert_eq!(due.iter().map(path).collect::<Vec<_>>(), ["3"]);
        assert_eq!(saves.next(), None);

        // Otra nota y otro origen van aparte.
        saves.wrote(saved("2026-12-22", Source::Ui, 4), s(10));
        saves.wrote(saved("2026-12-21", Source::Ui, 5), s(11));
        saves.wrote(saved("2026-12-22", Source::Api, 6), s(12));
        assert!(saves.due(s(14)).is_empty());
        assert_eq!(saves.due(s(16)).iter().map(path).collect::<Vec<_>>(), ["4", "5"]);
        assert_eq!(saves.next(), Some(s(17)));

        // Al dejar el día, ocultar la ventana, cambiar de día o salir: todos, ya.
        saves.wrote(saved("2026-12-20", Source::Ui, 7), s(13));
        assert_eq!(saves.settle().iter().map(path).collect::<Vec<_>>(), ["6", "7"]);
        assert_eq!(saves.next(), None);
        assert!(saves.due(s(100)).is_empty());
    }

    #[test]
    fn runs_queued_jobs_in_order() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("hooks")).unwrap();
        let tr: Tr = Arc::new(|k, _| k.to_string());
        let runner = Runner { dir: dir.path().to_path_buf(), api_port: None, tr };
        let workers = Arc::new(Workers { queues: Mutex::new(HashMap::new()), idle: Condvar::new(), runner });
        // Cada ejecución añade su evento al final de un archivo: deben quedar en orden.
        let out = dir.path().join("out.txt");
        let line = if cfg!(windows) {
            format!(r#"echo %GNOTES_EVENT%>> "{}""#, out.display())
        } else {
            format!(r#"echo "$GNOTES_EVENT" >> '{}'"#, out.display())
        };
        let hook = Arc::new(one(&format!(r#"{{ "on": "*", "command": {} }}"#, json!(line))).unwrap());
        for name in ["task.created", "task.updated", "task.moved"] {
            workers.push(Job { hook: hook.clone(), event: name, body: Arc::new("{}".into()) });
        }
        assert_eq!(workers.wait_idle(Instant::now() + Duration::from_secs(20)), 0);
        let written = fs::read_to_string(&out).unwrap();
        assert_eq!(written.lines().map(str::trim).collect::<Vec<_>>(), ["task.created", "task.updated", "task.moved"]);
        assert!(!dir.path().join(LOG).exists());
    }

    #[test]
    fn template_hooks() {
        let hook = one(r#"{ "on": "note.template", "command": "x" }"#).unwrap();
        assert!(hook.is_template());
        assert_eq!(hook.timeout, TEMPLATE_TIMEOUT);
        assert_eq!(one(r#"{ "on": ["note.template"], "command": "x", "timeout": 5 }"#).unwrap().timeout, Duration::from_secs(5));
        assert_eq!(reason(r#"{ "on": "note.template", "command": "x", "timeout": 5.5 }"#), "hooks.reason.templateTimeout");
        assert_eq!(reason(r#"{ "on": ["note.template", "note.saved"], "command": "x" }"#), "hooks.reason.templateAlone");
        assert_eq!(reason(r#"{ "on": "note.template", "webhook": "http://localhost/" }"#), "hooks.reason.templateCommand");
        // Los demás siguen con 10 s por defecto, y sin máximo.
        assert_eq!(one(r#"{ "on": "note.saved", "command": "x", "timeout": 60 }"#).unwrap().timeout, Duration::from_secs(60));

        // `*` no lo incluye; se separan al cargar.
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let asked = event(TEMPLATE, Source::Ui, json!({ "date": "2026-12-22", "path": "x.md" }));
        let all = one(r#"{ "on": "*", "command": "x" }"#).unwrap();
        assert!(!all.matches(&asked, today));
        assert!(hook.matches(&asked, today));
        let only_today = one(r#"{ "on": "note.template", "command": "x", "match": { "date": "today" } }"#).unwrap();
        assert!(only_today.matches(&asked, today));
        assert!(!only_today.matches(&asked, today.succ_opt().unwrap()));
        let (events, templates) = split(vec![Arc::new(all), Arc::new(hook)]);
        assert_eq!((events.len(), templates.len()), (1, 1));
        assert!(templates[0].is_template());
    }

    #[test]
    fn template_text_is_utf8_without_bom() {
        assert_eq!(template_text(b"# Hoy\n".to_vec()), Ok("# Hoy\n".to_string()));
        assert_eq!(template_text("\u{feff}- [ ] \n".as_bytes().to_vec()), Ok("- [ ] \n".to_string()));
        assert_eq!(template_text(Vec::new()), Ok(String::new()));
        assert_eq!(template_text(vec![0xff, 0xfe, 0x41]), Err("hooks.templateNotText"));
        assert_eq!(template_text(vec![b'a'; TEMPLATE_MAX_BYTES + 1]), Err("hooks.templateTooLong"));
    }

    /// Un `hooks.json` con un solo hook, en una carpeta temporal, y los textos como claves.
    fn started(hooks: &str) -> (tempfile::TempDir, Hooks) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("hooks")).unwrap();
        fs::write(dir.path().join(FILE), format!(r#"{{ "hooks": [{hooks}] }}"#)).unwrap();
        let tr: Tr = Arc::new(|k, a| format!("{k} {a:?}"));
        let hooks = Hooks::start(dir.path(), None, tr);
        (dir, hooks)
    }

    #[test]
    fn template_answers_with_stdout() {
        let echo = if cfg!(windows) { "echo # %GNOTES_EVENT%" } else { "echo \"# $GNOTES_EVENT\"" };
        // 5 s: con los tests en paralelo, la consola tarda en arrancar.
        let (dir, hooks) = started(&format!(r#"{{ "on": "note.template", "command": {}, "timeout": 5 }}"#, json!(echo)));
        // No es un hook de eventos: no hace que se preparen.
        assert!(!hooks.listening());
        let text = hooks.template("2026-12-22", "x.md").unwrap();
        assert_eq!(text.trim_end(), "# note.template");
        // Como mucho, el aviso de lenta.
        let log = fs::read_to_string(dir.path().join(LOG)).unwrap_or_default();
        assert!(!log.contains("hooks.failed") && !log.contains("hooks.timedOut"), "{log}");
    }

    #[test]
    fn a_failing_template_leaves_the_note_empty() {
        let slow = if cfg!(windows) { "ping -n 6 127.0.0.1 >nul" } else { "sleep 5" };
        for (line, timeout, expected) in [
            ("echo partial && exit 1", 5.0, "hooks.exitCode"),
            (slow, 0.5, "hooks.timedOut"),
        ] {
            let (dir, hooks) = started(&format!(r#"{{ "on": "note.template", "command": {}, "timeout": {timeout} }}"#, json!(line)));
            let started = Instant::now();
            assert_eq!(hooks.template("2026-12-22", "x.md"), None, "{line}");
            // El tiempo límite es estricto: no se espera a que termine (5 s).
            assert!(started.elapsed() < Duration::from_secs(4), "{line}: {:?}", started.elapsed());
            let log = fs::read_to_string(dir.path().join(LOG)).unwrap();
            assert!(log.contains(expected) && log.contains("note.template"), "{log}");
        }
        // Sin hook que coincida, nada (y nada en el registro).
        let (dir, hooks) = started(r#"{ "on": "note.template", "command": "echo x", "match": { "date": "2000-01-01" } }"#);
        assert_eq!(hooks.template("2026-12-22", "x.md"), None);
        assert!(!dir.path().join(LOG).exists());
    }

    #[test]
    fn events_reach_sse_clients() {
        let (_dir, hooks) = started("");
        assert!(!hooks.listening());
        let mut rx = hooks.subscribe();
        // Con alguien conectado se preparan los eventos, aunque no haya hooks.
        assert!(hooks.listening());
        hooks.emit(event("task.created", Source::Api, json!({ "task": { "id": 1 } })));
        // `note.saved` se agrupa igual que para los hooks: sale al asentarse.
        hooks.emit(event("note.saved", Source::Ui, json!({ "date": "2026-12-22", "path": "a" })));
        hooks.emit(event("note.saved", Source::Ui, json!({ "date": "2026-12-22", "path": "b" })));
        hooks.settle();
        let first = rx.blocking_recv().unwrap();
        assert_eq!(first.name, "task.created");
        let envelope: Value = serde_json::from_str(&first.body).unwrap();
        assert_eq!((envelope["event"].as_str(), envelope["source"].as_str()), (Some("task.created"), Some("api")));
        assert_eq!(envelope["id"].as_str(), Some(first.id.as_str()));
        assert_eq!(envelope["data"]["task"]["id"], 1);
        let saved = rx.blocking_recv().unwrap();
        assert_eq!(saved.name, "note.saved");
        assert_eq!(serde_json::from_str::<Value>(&saved.body).unwrap()["data"]["path"], "b");
        drop(rx);
        assert!(!hooks.listening());
    }

    #[test]
    fn logs_failures_and_timeouts() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("hooks")).unwrap();
        let tr: Tr = Arc::new(|k, a| format!("{k} {a:?}"));
        let runner = Runner { dir: dir.path().to_path_buf(), api_port: None, tr };
        let failing = one(r#"{ "on": "*", "command": "exit 3" }"#).unwrap();
        let slow = if cfg!(windows) { "ping -n 6 127.0.0.1 >nul" } else { "sleep 5" };
        let slow = one(&format!(r#"{{ "on": "*", "command": "{slow}", "timeout": 0.5 }}"#)).unwrap();
        for hook in [failing, slow] {
            runner.run(&Job { hook: Arc::new(hook), event: "task.created", body: Arc::new("{}".into()) });
        }
        let log = fs::read_to_string(dir.path().join(LOG)).unwrap();
        assert!(log.contains("hooks.failed") && log.contains("hooks.exitCode"), "{log}");
        assert!(log.contains("hooks.timedOut"), "{log}");
    }
}
