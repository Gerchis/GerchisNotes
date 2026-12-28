//! API HTTP local (ver `docs/api.md`): `http://127.0.0.1:<port>/v1`, en JSON.
//!
//! Solo arranca si `[api] enabled` o `[mcp] enabled` están activados en `config.ini`; si no,
//! no se abre ningún puerto ni se gasta memoria. Usa el runtime de tokio que ya trae Tauri.
//!
//! - Escucha solo en `127.0.0.1` y comprueba la cabecera `Host` (DNS rebinding).
//! - Cada petición lleva `Authorization: Bearer <token>`: `config/api/token` (CLI, scripts y
//!   hooks; vale si `[api] enabled`) o `config/api/mcp-token` (`gnotes mcp`; vale si
//!   `[mcp] enabled`, con el límite de `[mcp] access`). Se leen en cada petición: borrar uno
//!   lo revoca al momento, y se vuelve a generar al arrancar.
//! - Las que escriben exigen `Content-Type: application/json`, que obliga a un navegador a
//!   hacer una consulta previa (CORS) que no se acepta. No se envían cabeceras CORS.
//! - Todo pasa por `ops.rs`, como la interfaz, que se entera de los cambios.
//! - `GET /v1/events` da los eventos de los hooks por SSE (`hooks::Hooks::subscribe`), y
//!   `/v1/window/*` y `/v1/ui/open` manejan la ventana (`tray.rs`); estas, nunca con el token del MCP.

use std::{
    collections::HashMap,
    convert::Infallible,
    fs,
    io,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::{self, Query, Request, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{
        IntoResponse, Response,
        sse::{self, KeepAlive, Sse},
    },
    routing::get,
};
use chrono::Days;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use tauri::{AppHandle, Manager};
use utoipa::{
    Modify, OpenApi, ToSchema,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    hooks::{Hooks, log},
    i18n::I18n,
    ops::{self, Error, Ops, Res, Source, Store},
    settings::{Access, Settings},
};

/// Versión de la API, en `/status`; cambia si algo deja de ser compatible.
pub const API_VERSION: u32 = 1;
/// Relativos a la carpeta de configuración.
pub const TOKEN: &str = "api/token";
pub const MCP_TOKEN: &str = "api/mcp-token";

/// Lo que se decide en `config.ini`; solo se lee al arrancar.
#[derive(Clone, Copy)]
pub struct Config {
    pub api: bool,
    pub mcp: bool,
    pub port: u16,
    pub access: Access,
}

impl Config {
    pub fn from(settings: &Settings) -> Self {
        Self { api: settings.api_enabled, mcp: settings.mcp_enabled, port: settings.port(), access: settings.mcp_access }
    }

    /// El servidor arranca si cualquiera de los dos está activado.
    fn serves(&self) -> bool {
        self.api || self.mcp
    }

    /// Los tokens que valen: el de cada sección activada.
    fn tokens(&self) -> Vec<&'static str> {
        [(self.api, TOKEN), (self.mcp, MCP_TOKEN)].into_iter().filter(|(on, _)| *on).map(|(_, name)| name).collect()
    }
}

struct ApiState {
    app: AppHandle,
    config: Config,
    dir: PathBuf,
}

/// Quién llama, según el token.
#[derive(Clone, Copy)]
struct Caller {
    source: Source,
    /// Solo con el token del MCP.
    access: Option<Access>,
}

/// Crea los tokens que falten y arranca el servidor. Si el puerto está ocupado, la API no se
/// activa, se apunta en `hooks.log` y la aplicación sigue sin ella.
pub fn start(app: &AppHandle, config: Config, config_dir: &Path) {
    if !config.serves() {
        return;
    }
    let i18n = app.state::<I18n>();
    for (name, e) in ensure_tokens(&config, config_dir) {
        log(config_dir, &i18n.tr("api.tokenError", &[("file", name), ("error", &e.to_string())]));
    }
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).and_then(|l| {
        l.set_nonblocking(true)?;
        Ok(l)
    }) {
        Ok(listener) => listener,
        Err(e) => {
            let port = config.port.to_string();
            log(config_dir, &i18n.tr("api.portBusy", &[("port", &port), ("error", &e.to_string())]));
            return;
        }
    };
    let state = Arc::new(ApiState { app: app.clone(), config, dir: config_dir.to_path_buf() });
    tauri::async_runtime::spawn(async move {
        let dir = state.dir.clone();
        let result = async {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            axum::serve(listener, router(state)).await
        }
        .await;
        if let Err(e) = result {
            log(&dir, &format!("API: {e}"));
        }
    });
}

/// Genera los tokens de las secciones activadas que no existan; devuelve los que fallaron.
/// Los de las secciones desactivadas no se crean (ni se borran: no valdrán mientras sigan así).
fn ensure_tokens(config: &Config, config_dir: &Path) -> Vec<(&'static str, io::Error)> {
    config.tokens().into_iter().filter_map(|name| ensure_token(&config_dir.join(name)).err().map(|e| (name, e))).collect()
}

/// Si no existe (o está vacío), lo genera: 32 bytes aleatorios en hexadecimal.
fn ensure_token(path: &Path) -> io::Result<()> {
    if fs::read_to_string(path).is_ok_and(|t| !t.trim().is_empty()) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    fs::write(path, hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compara sin cortar en el primer byte distinto, para no dar pistas por el tiempo.
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Las rutas documentadas: el router y la especificación salen de las mismas llamadas,
/// así que una ruta no puede quedar fuera de `/v1/openapi.json`.
fn api_routes() -> OpenApiRouter<Arc<ApiState>> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(status))
        .routes(routes!(notes))
        .routes(routes!(note, replace_note))
        .routes(routes!(append_note))
        .routes(routes!(days))
        .routes(routes!(list_tasks, create_task))
        .routes(routes!(import))
        .routes(routes!(planned))
        .routes(routes!(task, patch_task, delete_task))
        .routes(routes!(move_task))
        .routes(routes!(set_timer))
        .routes(routes!(set_recurrence, cancel_recurrence))
        .routes(routes!(rules))
        .routes(routes!(upcoming))
        .routes(routes!(rule, cancel_rule))
        .routes(routes!(window_show))
        .routes(routes!(window_hide))
        .routes(routes!(window_toggle))
        .routes(routes!(ui_open))
        .routes(routes!(events))
}

/// La especificación OpenAPI de la API.
pub fn spec() -> utoipa::openapi::OpenApi {
    api_routes().split_for_parts().1
}

/// Sin token (no tienen datos del usuario): la especificación y la página de Scalar.
const PUBLIC: &[&str] = &["/v1/openapi.json", "/docs", "/docs/scalar.js"];

fn router(state: Arc<ApiState>) -> Router {
    let (api, _) = api_routes().split_for_parts();
    api.route("/v1/openapi.json", get(openapi_json))
        .route("/docs", get(docs_page))
        .route("/docs/scalar.js", get(scalar_js))
        .fallback(not_found)
        .method_not_allowed_fallback(not_allowed)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Gerchis' Notes local API",
        version = "1",
        description = "Local HTTP API of Gerchis' Notes. It only listens on 127.0.0.1 and is \
off unless `[api] enabled = true` (or `[mcp] enabled = true`) is set in config.ini. Every request needs \
`Authorization: Bearer <token>`, with the token in `config/api/token`. Requests that write need \
`Content-Type: application/json`. Dates are `YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`. Errors are \
`{ code, message }`, with `message` in the app's language."
    ),
    servers((url = "http://127.0.0.1:47615", description = "Default port; change it with `[api] port`")),
    modifiers(&BearerAuth),
    security(("bearerAuth" = [])),
    tags(
        (name = "status", description = "The running app"),
        (name = "notes", description = "One Markdown note per day"),
        (name = "tasks", description = "Tasks of each day, in a tree"),
        (name = "recurrences", description = "Rules of recurring tasks (not each day's copies)"),
        (name = "calendar", description = "Marks per day"),
        (name = "window", description = "Show, hide and open the app's window (not with the MCP token)"),
        (name = "events", description = "What happens in the app, as the hooks get it")
    )
)]
struct ApiDoc;

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearerAuth",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("Contents of config/api/token (or config/api/mcp-token for gnotes mcp)"))
                    .build(),
            ),
        );
    }
}

async fn openapi_json() -> Response {
    match spec().to_pretty_json() {
        Ok(text) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Scalar va dentro del ejecutable, comprimido: la página no carga nada de fuera del equipo.
const SCALAR_JS_GZ: &[u8] = include_bytes!("../assets/scalar/standalone.js.gz");

async fn docs_page() -> Response {
    const PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Gerchis' Notes local API</title>
</head>
<body>
<script id="api-reference" data-url="/v1/openapi.json" data-configuration='{"hideDownloadButton":false,"telemetry":false,"withDefaultFonts":false}'></script>
<script src="/docs/scalar.js"></script>
</body>
</html>"#;
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], PAGE).into_response()
}

async fn scalar_js() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CONTENT_ENCODING, "gzip"),
            (header::CACHE_CONTROL, "max-age=86400"),
        ],
        SCALAR_JS_GZ,
    )
        .into_response()
}

// --- Respuestas ---

fn json<T: Serialize>(status: StatusCode, value: &T) -> Response {
    match serde_json::to_vec(value) {
        Ok(body) => (status, [(header::CONTENT_TYPE, "application/json")], body).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn status_of(code: &str) -> StatusCode {
    match code {
        "invalidDate" | "emptyTask" | "invalidChange" | "moveIntoItself" | "parentOtherDay" | "parentConflict"
        | "noTimer" | "invalidTimerAction" | "invalidFrequency" | "invalidRange" | "invalidRequest" => StatusCode::BAD_REQUEST,
        "unauthorized" => StatusCode::UNAUTHORIZED,
        "apiDisabled" | "mcpDisabled" | "accessDenied" => StatusCode::FORBIDDEN,
        "taskMissing" | "parentMissing" | "noteMissing" | "ruleMissing" => StatusCode::NOT_FOUND,
        "duplicateTask" | "duplicateText" | "noteConflict" => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn failure(error: &Error) -> Response {
    let mut response = json(status_of(error.code), error);
    if error.code == "unauthorized" {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

fn error(app: &AppHandle, code: &'static str, args: &[(&str, &str)]) -> Error {
    Error { code, message: app.state::<I18n>().tr(&format!("error.{code}"), args) }
}

/// Petición mal formada, con el código HTTP que corresponda.
fn bad_request(app: &AppHandle, status: StatusCode, detail: &str) -> Response {
    let mut response = failure(&error(app, "invalidRequest", &[("error", detail)]));
    *response.status_mut() = status;
    response
}

async fn not_found(extract::State(st): extract::State<Arc<ApiState>>, method: Method, uri: axum::http::Uri) -> Response {
    bad_request(&st.app, StatusCode::NOT_FOUND, &format!("{method} {}", uri.path()))
}

async fn not_allowed(extract::State(st): extract::State<Arc<ApiState>>, method: Method, uri: axum::http::Uri) -> Response {
    bad_request(&st.app, StatusCode::METHOD_NOT_ALLOWED, &format!("{method} {}", uri.path()))
}

// --- Seguridad ---

/// Host, token, `access` del MCP y `Content-Type`, antes de cualquier ruta.
async fn guard(extract::State(st): extract::State<Arc<ApiState>>, mut req: Request, next: Next) -> Response {
    let app = &st.app;
    let port = st.config.port;
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return bad_request(app, StatusCode::BAD_REQUEST, &format!("Host: {host}"));
    }
    if req.method() == Method::GET && PUBLIC.contains(&req.uri().path()) {
        return next.run(req).await;
    }
    let caller = match identify(&st, req.headers()) {
        Ok(caller) => caller,
        Err(code) => return failure(&error(app, code, &[])),
    };
    if let Some(access) = caller.access
        && !allowed(access, req.method(), req.uri().path())
    {
        // La ventana no depende de `access`: el mensaje de siempre hablaría de él.
        if is_window(req.uri().path()) {
            let message = app.state::<I18n>().t("error.accessDeniedWindow");
            return failure(&Error { code: "accessDenied", message });
        }
        return failure(&error(app, "accessDenied", &[("access", access.as_str())]));
    }
    let writes = [Method::POST, Method::PUT, Method::PATCH].contains(req.method());
    let is_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if writes && !is_json {
        return bad_request(app, StatusCode::UNSUPPORTED_MEDIA_TYPE, "Content-Type: application/json");
    }
    req.extensions_mut().insert(caller);
    next.run(req).await
}

fn identify(st: &ApiState, headers: &HeaderMap) -> Result<Caller, &'static str> {
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let read = |name: &str| fs::read_to_string(st.dir.join(name)).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let hook = headers.get("x-gnotes-source").is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"hook"));
    caller(&st.config, read(TOKEN).as_deref(), read(MCP_TOKEN).as_deref(), given, hook)
}

/// Quién es, según el token recibido (`given`) y los dos guardados. Cada token solo vale si
/// su sección está activada; el del MCP lleva siempre `source: mcp` y el límite de `access`.
fn caller(config: &Config, api_token: Option<&str>, mcp_token: Option<&str>, given: Option<&str>, hook: bool) -> Result<Caller, &'static str> {
    let given = given.ok_or("unauthorized")?;
    // Se comparan los dos siempre, para que el tiempo no diga cuál es.
    let is_api = api_token.is_some_and(|t| same_token(t, given));
    let is_mcp = mcp_token.is_some_and(|t| same_token(t, given));
    if is_api {
        if !config.api {
            return Err("apiDisabled");
        }
        return Ok(Caller { source: if hook { Source::Hook } else { Source::Api }, access: None });
    }
    if is_mcp {
        if !config.mcp {
            return Err("mcpDisabled");
        }
        return Ok(Caller { source: Source::Mcp, access: Some(config.access) });
    }
    Err("unauthorized")
}

/// Lo que permite `[mcp] access`: `read`, solo leer; `write`, todo salvo sustituir notas y
/// eliminar tareas; `full`, todo. La ventana (`/v1/window/*` y `/v1/ui/open`), nunca: el MCP
/// no tiene herramientas de ventana. `gnotes mcp` usa la misma regla para elegir qué
/// herramientas ofrece (ver `cli::access_allows`).
pub(crate) fn allowed(access: Access, method: &Method, path: &str) -> bool {
    if is_window(path) {
        return false;
    }
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if method == Method::GET {
        return true;
    }
    let destructive = matches!(
        (method, parts.as_slice()),
        (&Method::PUT, ["v1", "notes", _]) | (&Method::DELETE, ["v1", "tasks", _])
    );
    match access {
        Access::Read => false,
        Access::Write => !destructive,
        Access::Full => true,
    }
}

/// `/v1/window/*` y `/v1/ui/*`: lo que maneja la ventana.
fn is_window(path: &str) -> bool {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    matches!(parts.as_slice(), ["v1", "window", ..] | ["v1", "ui", ..])
}

// --- Entrada ---

/// Ejecuta `f` con las operaciones, fuera del hilo de red (SQLite y disco bloquean).
async fn run<T, F>(st: &ApiState, caller: Caller, f: F) -> Res<T>
where
    T: Send + 'static,
    F: for<'x> FnOnce(&Ops<'x>) -> Res<T> + Send + 'static,
{
    let app = st.app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        let i18n = app.state::<I18n>();
        let ops = Ops::new(&store, &i18n, &app, caller.source);
        f(&ops)
    })
    .await;
    result.unwrap_or_else(|e| Err(error(&st.app, "invalidRequest", &[("error", &e.to_string())])))
}

fn reply<T: Serialize>(status: StatusCode, result: Res<T>) -> Response {
    match result {
        Ok(_) if status == StatusCode::NO_CONTENT => status.into_response(),
        Ok(value) => json(status, &value),
        Err(e) => failure(&e),
    }
}

// Los errores de entrada son ya la respuesta que devuelve el handler (con `input!`).
#[allow(clippy::result_large_err)]
fn body<T: DeserializeOwned>(app: &AppHandle, bytes: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(bytes).map_err(|e| bad_request(app, StatusCode::BAD_REQUEST, &e.to_string()))
}

#[allow(clippy::result_large_err)]
fn query(app: &AppHandle, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Result<HashMap<String, String>, Response> {
    q.map(|Query(q)| q).map_err(|e| bad_request(app, StatusCode::BAD_REQUEST, &e.body_text()))
}

#[allow(clippy::result_large_err)]
fn id(app: &AppHandle, text: &str) -> Result<i64, Response> {
    text.parse().map_err(|_| bad_request(app, StatusCode::BAD_REQUEST, &format!("id: {text}")))
}

fn flag(q: &HashMap<String, String>, name: &str) -> bool {
    q.get(name).is_some_and(|v| v == "true" || v == "1")
}

/// `Some(None)` si el campo llega como `null`, `None` si no llega.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

type St = extract::State<Arc<ApiState>>;
type Who = extract::Extension<Caller>;
type Id = extract::Path<String>;

/// Sale con la respuesta de error si no se puede leer la entrada.
macro_rules! input {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(response) => return response,
        }
    };
}

// --- Estado ---

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Status {
    app_version: String,
    /// Changes only when something stops being compatible.
    api_version: u32,
    /// Today's local date, `YYYY-MM-DD`.
    today: String,
    /// Code of the app's language (`en`, `es`…), the one of every `message`.
    lang: String,
    window_visible: bool,
    /// Only with the MCP token: what the agent may do (`read`, `write` or `full`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    access: Option<&'static str>,
}

#[utoipa::path(
    get, path = "/v1/status", tag = "status",
    responses((status = 200, body = Status), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn status(extract::State(st): St, extract::Extension(caller): Who) -> Response {
    let app = &st.app;
    let window_visible = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    json(StatusCode::OK, &Status {
        app_version: app.package_info().version.to_string(),
        api_version: API_VERSION,
        today: ops::today().to_string(),
        lang: app.state::<I18n>().languages().1,
        window_visible,
        access: caller.access.map(Access::as_str),
    })
}

// --- Notas ---

#[utoipa::path(
    get, path = "/v1/notes", tag = "notes",
    description = "Several notes, by ascending date. Give `from` and `to` (at most 92 days) or `dates`, not both. \
The page holds about `maxChars` characters of content; notes are never cut, so it may end early and `next` says \
where to go on from (`null` when done). A single note larger than the limit comes whole, alone. Days without a \
note are listed in `missing`.",
    params(
        ("from" = Option<String>, Query, description = "First day of a range"),
        ("to" = Option<String>, Query, description = "Last day of a range"),
        ("dates" = Option<String>, Query, description = "Comma separated dates, at most 92"),
        ("maxChars" = Option<u32>, Query, description = "Lower the 200000 characters limit")
    ),
    responses((status = 200, body = ops::NotesPage), (status = 400, body = Error, description = "`invalidRange`, `invalidDate`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn notes(extract::State(st): St, extract::Extension(caller): Who, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Response {
    let q = input!(query(&st.app, q));
    let result = run(&st, caller, move |ops| {
        let dates = match (q.get("from"), q.get("to"), q.get("dates")) {
            (Some(from), Some(to), None) => ops::Dates::Range(from.clone(), to.clone()),
            (None, None, Some(list)) => ops::Dates::List(list.split(',').filter(|d| !d.trim().is_empty()).map(String::from).collect()),
            _ => return Err(ops.err("invalidRange", &[])),
        };
        let max = match q.get("maxChars") {
            Some(v) => Some(v.parse::<usize>().map_err(|_| ops.err("invalidRange", &[]))?),
            None => None,
        };
        ops.notes(dates, max)
    })
    .await;
    reply(StatusCode::OK, result)
}

#[utoipa::path(
    get, path = "/v1/notes/{date}", tag = "notes",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`")),
    responses((status = 200, body = ops::Note, description = "`etag` is a hash of the content, also in the `ETag` header"),
        (status = 404, body = Error, description = "`noteMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn note(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id) -> Response {
    match run(&st, caller, move |ops| ops.note(&date)).await {
        Ok(note) => {
            let mut response = json(StatusCode::OK, &note);
            if let Ok(tag) = HeaderValue::from_str(&format!("\"{}\"", note.etag)) {
                response.headers_mut().insert(header::ETAG, tag);
            }
            response
        }
        Err(e) => failure(&e),
    }
}

#[derive(Serialize, ToSchema)]
struct Etag {
    etag: String,
}

#[derive(Deserialize, ToSchema)]
struct NoteBody {
    content: String,
}

#[utoipa::path(
    put, path = "/v1/notes/{date}", tag = "notes",
    description = "Replaces the note. With `If-Match`, only if it still has that etag.",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`"), ("If-Match" = Option<String>, Header, description = "Etag of the last read")),
    request_body = NoteBody,
    responses((status = 200, body = Etag), (status = 409, body = Error, description = "`noteConflict`: the note changed"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn replace_note(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id, headers: HeaderMap, bytes: Bytes) -> Response {
    let NoteBody { content } = input!(body(&st.app, &bytes));
    // `"abc"`, `W/"abc"` o `abc`.
    let if_match = headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().trim_start_matches("W/").trim_matches('"').to_string());
    let result = run(&st, caller, move |ops| ops.replace_note(&date, &content, if_match.as_deref())).await;
    reply(StatusCode::OK, result.map(|etag| Etag { etag }))
}

#[derive(Deserialize, ToSchema)]
struct AppendBody {
    text: String,
}

#[utoipa::path(
    post, path = "/v1/notes/{date}/append", tag = "notes",
    description = "Adds the text at the end, on a new line, keeping the file's line endings. Creates the note if missing.",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`")),
    request_body = AppendBody,
    responses((status = 200, body = Etag), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn append_note(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id, bytes: Bytes) -> Response {
    let AppendBody { text } = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| ops.append_note(&date, &text)).await;
    reply(StatusCode::OK, result.map(|etag| Etag { etag }))
}

// --- Calendario ---

#[utoipa::path(
    get, path = "/v1/days", tag = "calendar",
    description = "Per day with something: pending and done tasks, whether it has a note, and recurring tasks planned (after today).",
    params(("from" = String, Query), ("to" = String, Query, description = "At most 92 days after `from`")),
    responses((status = 200, body = BTreeMap<String, ops::DayMark>), (status = 400, body = Error, description = "`invalidRange`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn days(extract::State(st): St, extract::Extension(caller): Who, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Response {
    let q = input!(query(&st.app, q));
    let result = run(&st, caller, move |ops| {
        let (Some(from), Some(to)) = (q.get("from"), q.get("to")) else { return Err(ops.err("invalidRange", &[])) };
        let (from, to) = ops.range(from, to)?;
        ops.day_marks(&from.to_string(), &to.to_string(), "today")
    })
    .await;
    reply(StatusCode::OK, result)
}

// --- Tareas ---

#[utoipa::path(
    get, path = "/v1/days/{date}/tasks", tag = "tasks",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`"), ("tree" = Option<bool>, Query, description = "Nest subtasks in `children`")),
    responses((status = 200, body = TaskListing), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn list_tasks(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Response {
    let tree = flag(&input!(query(&st.app, q)), "tree");
    let result = run(&st, caller, move |ops| {
        let list = ops.list_tasks(&date)?;
        Ok(if tree { TaskListing::Tree(ops::task_tree(list)) } else { TaskListing::Flat(list) })
    })
    .await;
    reply(StatusCode::OK, result)
}

/// Flat (by `position`, every level) or, with `?tree=true`, nested in `children`.
#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum TaskListing {
    Flat(Vec<crate::tasks::Task>),
    Tree(Vec<ops::TaskNode>),
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct NewTaskBody {
    text: String,
    /// Parent by id (same day). Give this or `parentText`, or neither for the top level.
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<i64>)]
    parent_id: Option<Option<i64>>,
    /// Parent by its text, unique in the day (case and surrounding spaces ignored). Created at
    /// the end of the top level if no task has it.
    parent_text: Option<String>,
    /// `daily`, `weekly` or `monthly`: makes it recurring at once.
    frequency: Option<String>,
}

#[utoipa::path(
    post, path = "/v1/days/{date}/tasks", tag = "tasks",
    description = "Creates a task at the end of the top level or of its parent's children, all in one transaction. \
A parent created by `parentText` takes the recurrence of the new task as a host only.",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`")),
    request_body = NewTaskBody,
    responses((status = 201, body = ops::Created),
        (status = 400, body = Error, description = "`emptyTask`, `parentConflict`, `parentOtherDay`, `invalidFrequency`"),
        (status = 404, body = Error, description = "`parentMissing`"),
        (status = 409, body = Error, description = "`duplicateTask`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn create_task(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id, bytes: Bytes) -> Response {
    let b: NewTaskBody = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| {
        let parent = ops.parent_ref(b.parent_id, b.parent_text)?;
        let frequency = b.frequency.as_deref().map(|f| ops.frequency(f)).transpose()?;
        ops.create_task(&date, ops::NewTask { text: b.text, parent, frequency })
    })
    .await;
    reply(StatusCode::CREATED, result)
}

#[utoipa::path(
    get, path = "/v1/tasks/{id}", tag = "tasks",
    params(("id" = i64, Path, description = "Task id")),
    responses((status = 200, body = crate::tasks::Task), (status = 404, body = Error, description = "`taskMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn task(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id) -> Response {
    let task = input!(id(&st.app, &task));
    reply(StatusCode::OK, run(&st, caller, move |ops| ops.task(task)).await)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct PatchBody {
    text: Option<String>,
    done: Option<bool>,
    in_progress: Option<bool>,
    /// New parent by id; `null` moves the task to the top level. It goes last among its new siblings.
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<i64>)]
    parent_id: Option<Option<i64>>,
    /// New parent by text, created if missing.
    parent_text: Option<String>,
}

#[utoipa::path(
    patch, path = "/v1/tasks/{id}", tag = "tasks",
    description = "Partial change, in one transaction: text and state first, then the parent (the task goes last \
among its new siblings). Starting a task reopens it; completing it clears `inProgress`. `parent` is in the \
response only if `parentId` or `parentText` was sent. A task that is no longer in progress has its timer paused, which writes \
the elapsed time in its text. The text sent is saved as it is, elapsed time included: to control the timer use `/timer`.",
    params(("id" = i64, Path, description = "Task id")),
    request_body = PatchBody,
    responses((status = 200, body = ops::Patched),
        (status = 400, body = Error, description = "`invalidChange` (done and inProgress both true), `parentConflict`, `moveIntoItself`, `parentOtherDay`"),
        (status = 404, body = Error, description = "`taskMissing`, `parentMissing`"),
        (status = 409, body = Error, description = "`duplicateTask`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn patch_task(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id, bytes: Bytes) -> Response {
    let task = input!(id(&st.app, &task));
    let b: PatchBody = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| {
        let parent = ops.parent_ref(b.parent_id, b.parent_text)?;
        ops.patch_task(task, ops::TaskPatch { text: b.text, done: b.done, in_progress: b.in_progress, parent })
    })
    .await;
    reply(StatusCode::OK, result)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct MoveBody {
    /// `null` is the top level. Give this or `parentText`.
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<i64>)]
    parent_id: Option<Option<i64>>,
    parent_text: Option<String>,
    /// Position among the new siblings, not counting the task itself.
    index: usize,
}

#[derive(Serialize, ToSchema)]
struct Moved {
    parent: Option<ops::ParentResult>,
}

#[utoipa::path(
    post, path = "/v1/tasks/{id}/move", tag = "tasks",
    params(("id" = i64, Path, description = "Task id")),
    request_body = MoveBody,
    responses((status = 200, body = Moved, description = "`parent` is `null` at the top level"),
        (status = 400, body = Error, description = "`parentConflict`, `moveIntoItself`, `parentOtherDay`, `invalidChange` (no parent given)"),
        (status = 404, body = Error, description = "`taskMissing`, `parentMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn move_task(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id, bytes: Bytes) -> Response {
    let task = input!(id(&st.app, &task));
    let b: MoveBody = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| {
        let parent = ops.parent_ref(b.parent_id, b.parent_text)?.ok_or_else(|| ops.err("invalidChange", &[]))?;
        ops.move_task(task, &parent, b.index).map(|parent| Moved { parent })
    })
    .await;
    reply(StatusCode::OK, result)
}

#[derive(Deserialize, ToSchema)]
struct TimerBody {
    /// `start`, `pause` or `reset`.
    action: String,
}

#[utoipa::path(
    post, path = "/v1/tasks/{id}/timer", tag = "tasks",
    description = "Controls the timer of a task whose text has a countdown (`[30m]`) or a stopwatch (`[>]`). `start` goes on \
from where it was, puts the task in progress (reopening it if it was done) and pauses any other running timer, of any day. \
`pause` writes the elapsed time in the text (`[30m>12m3s]`). `reset` stops it and removes that time. `pause` and `reset` don't \
change the state of the task. Starting a running timer or pausing a stopped one does nothing.",
    params(("id" = i64, Path, description = "Task id")),
    request_body = TimerBody,
    responses((status = 200, body = crate::tasks::Task),
        (status = 400, body = Error, description = "`noTimer` (its text has no timer tag), `invalidTimerAction`"),
        (status = 404, body = Error, description = "`taskMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn set_timer(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id, bytes: Bytes) -> Response {
    let task = input!(id(&st.app, &task));
    let TimerBody { action } = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| ops.set_timer(task, ops.timer_action(&action)?)).await;
    reply(StatusCode::OK, result)
}

#[utoipa::path(
    delete, path = "/v1/tasks/{id}", tag = "tasks",
    description = "Deletes the task and its subtasks.",
    params(("id" = i64, Path, description = "Task id")),
    responses((status = 204), (status = 404, body = Error, description = "`taskMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn delete_task(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id) -> Response {
    let task = input!(id(&st.app, &task));
    reply(StatusCode::NO_CONTENT, run(&st, caller, move |ops| ops.delete_task(task)).await)
}

#[derive(Deserialize, ToSchema)]
struct RecurrenceBody {
    /// `daily`, `weekly` or `monthly`.
    frequency: String,
}

#[utoipa::path(
    put, path = "/v1/tasks/{id}/recurrence", tag = "tasks",
    description = "Makes the task recurring with its subtasks (its parents host it) and creates today's copies that are due. Nothing if it already was.",
    params(("id" = i64, Path, description = "Task id")),
    request_body = RecurrenceBody,
    responses((status = 204), (status = 400, body = Error, description = "`invalidFrequency`"), (status = 404, body = Error, description = "`taskMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn set_recurrence(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id, bytes: Bytes) -> Response {
    let task = input!(id(&st.app, &task));
    let RecurrenceBody { frequency } = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| {
        let frequency = ops.frequency(&frequency)?;
        ops.set_recurrence(task, frequency, "today")
    })
    .await;
    reply(StatusCode::NO_CONTENT, result)
}

#[utoipa::path(
    delete, path = "/v1/tasks/{id}/recurrence", tag = "tasks",
    description = "Stops repeating the task and its recurring subtasks. Existing copies stay.",
    params(("id" = i64, Path, description = "Task id")),
    responses((status = 204), (status = 404, body = Error, description = "`taskMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn cancel_recurrence(extract::State(st): St, extract::Extension(caller): Who, extract::Path(task): Id) -> Response {
    let task = input!(id(&st.app, &task));
    let result = run(&st, caller, move |ops| {
        ops.task(task)?;
        ops.cancel_recurrence(task)
    })
    .await;
    reply(StatusCode::NO_CONTENT, result)
}

#[derive(Deserialize, ToSchema)]
struct ImportBody {
    from: String,
}

#[derive(Serialize, ToSchema)]
struct Count {
    count: usize,
}

#[utoipa::path(
    post, path = "/v1/days/{date}/import", tag = "tasks",
    description = "Brings the pending tasks of `from` to this day, as the app's import does.",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`")),
    request_body = ImportBody,
    responses((status = 200, body = Count), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn import(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id, bytes: Bytes) -> Response {
    let ImportBody { from } = input!(body(&st.app, &bytes));
    let result = run(&st, caller, move |ops| ops.import_pending(&from, &date)).await;
    reply(StatusCode::OK, result.map(|count| Count { count }))
}

#[utoipa::path(
    get, path = "/v1/days/{date}/planned", tag = "tasks",
    description = "Recurring tasks that will be created on that day (only after today), without writing anything. Ids are rule ids.",
    params(("date" = String, Path, description = "`YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`")),
    responses((status = 200, body = Vec<crate::recurrence::Planned>), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn planned(extract::State(st): St, extract::Extension(caller): Who, extract::Path(date): Id) -> Response {
    reply(StatusCode::OK, run(&st, caller, move |ops| ops.preview(&date, "today")).await)
}

// --- Tareas recurrentes ---

#[utoipa::path(
    get, path = "/v1/recurrences", tag = "recurrences",
    params(("tree" = Option<bool>, Query, description = "Nest them in `children`")),
    responses((status = 200, body = Vec<crate::recurrence::RuleInfo>), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn rules(extract::State(st): St, extract::Extension(caller): Who, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Response {
    let tree = flag(&input!(query(&st.app, q)), "tree");
    reply(StatusCode::OK, run(&st, caller, move |ops| ops.rules(tree)).await)
}

#[utoipa::path(
    get, path = "/v1/recurrences/{id}", tag = "recurrences",
    params(("id" = i64, Path, description = "Rule id")),
    responses((status = 200, body = crate::recurrence::RuleInfo, description = "With its descendants in `children`"),
        (status = 404, body = Error, description = "`ruleMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn rule(extract::State(st): St, extract::Extension(caller): Who, extract::Path(rule): Id) -> Response {
    let rule = input!(id(&st.app, &rule));
    reply(StatusCode::OK, run(&st, caller, move |ops| ops.rule(rule)).await)
}

/// Días que se muestran si no se da `to`: una semana desde `from`.
const UPCOMING_DEFAULT_DAYS: u64 = 7;

#[utoipa::path(
    get, path = "/v1/recurrences/upcoming", tag = "recurrences",
    description = "Recurring tasks planned per day, only days with some.",
    params(("from" = Option<String>, Query, description = "Default tomorrow; never today or before"),
        ("to" = Option<String>, Query, description = "Default a week from `from`; at most 92 days")),
    responses((status = 200, body = BTreeMap<String, Vec<crate::recurrence::Planned>>), (status = 400, body = Error, description = "`invalidRange`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn upcoming(extract::State(st): St, extract::Extension(caller): Who, q: Result<Query<HashMap<String, String>>, QueryRejection>) -> Response {
    let q = input!(query(&st.app, q));
    let result = run(&st, caller, move |ops| {
        let from = ops.date(q.get("from").map_or("tomorrow", String::as_str))?;
        let to = match q.get("to") {
            Some(to) => ops.date(to)?,
            None => crate::notes::parse_date(&from)
                .map(|d| (d + Days::new(UPCOMING_DEFAULT_DAYS - 1)).to_string())
                .unwrap_or_else(|_| from.clone()),
        };
        ops.upcoming(&from, &to)
    })
    .await;
    reply(StatusCode::OK, result)
}

#[utoipa::path(
    delete, path = "/v1/recurrences/{id}", tag = "recurrences",
    description = "Cancels the rule, its descendants and the hosts left without children. Existing copies stay.",
    params(("id" = i64, Path, description = "Rule id")),
    responses((status = 204), (status = 404, body = Error, description = "`ruleMissing`"), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`, `accessDenied`"))
)]
async fn cancel_rule(extract::State(st): St, extract::Extension(caller): Who, extract::Path(rule): Id) -> Response {
    let rule = input!(id(&st.app, &rule));
    reply(StatusCode::NO_CONTENT, run(&st, caller, move |ops| ops.cancel_rule(rule)).await)
}

// --- Ventana ---

/// Lo que se pide a la ventana. Lo hace `tray.rs` en otro hilo: Tauri pasa cada llamada al
/// hilo de la ventana y espera su respuesta.
#[derive(Clone, Copy)]
enum WindowAction {
    Show,
    Hide,
    Toggle,
}

async fn window(st: &ApiState, caller: Caller, action: WindowAction) -> Response {
    let app = st.app.clone();
    let done = tauri::async_runtime::spawn_blocking(move || match action {
        WindowAction::Show => crate::tray::show_from(&app, caller.source),
        WindowAction::Hide => {
            if let Some(window) = app.get_webview_window("main") {
                crate::tray::hide_from(&window, caller.source);
            }
        }
        WindowAction::Toggle => crate::tray::toggle_from(&app, caller.source),
    })
    .await;
    match done {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failure(&error(&st.app, "invalidRequest", &[("error", &e.to_string())])),
    }
}

#[utoipa::path(
    post, path = "/v1/window/show", tag = "window",
    description = "Shows the window, brought to the front. Needs `Content-Type: application/json` (the body is ignored; send `{}`).",
    responses((status = 204), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `accessDenied` (MCP token)"))
)]
async fn window_show(extract::State(st): St, extract::Extension(caller): Who) -> Response {
    window(&st, caller, WindowAction::Show).await
}

#[utoipa::path(
    post, path = "/v1/window/hide", tag = "window",
    description = "Hides the window in the tray, as closing it does; the app saves the note first. Needs `Content-Type: application/json` (send `{}`).",
    responses((status = 204), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `accessDenied` (MCP token)"))
)]
async fn window_hide(extract::State(st): St, extract::Extension(caller): Who) -> Response {
    window(&st, caller, WindowAction::Hide).await
}

#[utoipa::path(
    post, path = "/v1/window/toggle", tag = "window",
    description = "Hides the window if it is visible and not minimized; otherwise shows it. Needs `Content-Type: application/json` (send `{}`).",
    responses((status = 204), (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `accessDenied` (MCP token)"))
)]
async fn window_toggle(extract::State(st): St, extract::Extension(caller): Who) -> Response {
    window(&st, caller, WindowAction::Toggle).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct OpenBody {
    /// `YYYY-MM-DD`, `today`, `yesterday` or `tomorrow`.
    date: String,
    /// `tasks` or `note`: where the cursor goes. Without it, the day is only shown.
    focus: Option<String>,
}

#[utoipa::path(
    post, path = "/v1/ui/open", tag = "window",
    description = "Shows the window on that day and, with `focus`, puts the cursor in the tasks or at the end of the note (unfolding that section), as the quick task and quick note shortcuts do. If the note being edited can't be saved, the window stays on its day.",
    request_body = OpenBody,
    responses((status = 204), (status = 400, body = Error, description = "`invalidDate`, `invalidRequest` (unknown `focus`)"),
        (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `accessDenied` (MCP token)"))
)]
async fn ui_open(extract::State(st): St, extract::Extension(caller): Who, bytes: Bytes) -> Response {
    let OpenBody { date, focus } = input!(body(&st.app, &bytes));
    if let Some(f) = focus.as_deref()
        && !matches!(f, "tasks" | "note")
    {
        return bad_request(&st.app, StatusCode::BAD_REQUEST, &format!("focus: {f}"));
    }
    let app = st.app.clone();
    let result = run(&st, caller, move |ops| {
        let date = ops.date(&date)?;
        crate::tray::open_day(&app, &date, focus.as_deref(), caller.source);
        Ok(())
    })
    .await;
    reply(StatusCode::NO_CONTENT, result)
}

// --- Eventos ---

/// Cada cuánto se envía un comentario a un cliente de SSE sin eventos, para que la conexión
/// no se dé por muerta.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

#[utoipa::path(
    get, path = "/v1/events", tag = "events",
    description = "Server-Sent Events with the same events and envelope the hooks get (see the hooks docs): `event:` is the event name, `id:` its id and `data:` the JSON envelope `{ event, id, at, source, data }`. `note.saved` comes grouped, as for the hooks; `note.template` never comes. A comment is sent every 15 s without events. There is no replay: events that happen while disconnected are lost. A client that falls far behind is disconnected, and should reconnect.",
    responses((status = 200, content_type = "text/event-stream", body = String, description = "The stream of events"),
        (status = 401, body = Error, description = "`unauthorized`"), (status = 403, body = Error, description = "`apiDisabled`, `mcpDisabled`"))
)]
async fn events(extract::State(st): St) -> Response {
    let rx = st.app.state::<Hooks>().subscribe();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        // Si se ha quedado atrás (`Lagged`) o la aplicación se cierra, se corta.
        let published = rx.recv().await.ok()?;
        let event = sse::Event::default().event(published.name).id(published.id.as_str()).data(published.body.as_str());
        Some((Ok::<_, Infallible>(event), rx))
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `docs/openapi.json` es la especificación tal y como sale del código. Para actualizarla
    /// a propósito: `UPDATE_OPENAPI=1 cargo test openapi`.
    #[test]
    fn openapi_matches_the_copy_in_docs() {
        let spec = spec().to_pretty_json().unwrap() + "\n";
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/openapi.json");
        if std::env::var_os("UPDATE_OPENAPI").is_some() {
            fs::write(&path, &spec).unwrap();
            return;
        }
        let saved = fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(saved == spec, "docs/openapi.json is out of date: run UPDATE_OPENAPI=1 cargo test openapi");
    }

    /// El router sale de `api_routes`, igual que la especificación; aquí se comprueba que
    /// tiene todas las rutas de `docs/api.md`, ni una más ni una menos.
    #[test]
    fn every_route_is_documented() {
        let mut expected = vec![
            "GET /v1/status",
            "GET /v1/notes",
            "GET /v1/notes/{date}",
            "PUT /v1/notes/{date}",
            "POST /v1/notes/{date}/append",
            "GET /v1/days",
            "GET /v1/days/{date}/tasks",
            "POST /v1/days/{date}/tasks",
            "POST /v1/days/{date}/import",
            "GET /v1/days/{date}/planned",
            "GET /v1/tasks/{id}",
            "PATCH /v1/tasks/{id}",
            "DELETE /v1/tasks/{id}",
            "POST /v1/tasks/{id}/move",
            "POST /v1/tasks/{id}/timer",
            "PUT /v1/tasks/{id}/recurrence",
            "DELETE /v1/tasks/{id}/recurrence",
            "GET /v1/recurrences",
            "GET /v1/recurrences/upcoming",
            "GET /v1/recurrences/{id}",
            "DELETE /v1/recurrences/{id}",
            "POST /v1/window/show",
            "POST /v1/window/hide",
            "POST /v1/window/toggle",
            "POST /v1/ui/open",
            "GET /v1/events",
        ];
        let mut found = Vec::new();
        for (path, item) in spec().paths.paths {
            let methods = [
                ("GET", &item.get),
                ("PUT", &item.put),
                ("POST", &item.post),
                ("PATCH", &item.patch),
                ("DELETE", &item.delete),
            ];
            for (method, op) in methods {
                if op.is_some() {
                    found.push(format!("{method} {path}"));
                }
            }
        }
        expected.sort();
        found.sort();
        assert_eq!(found, expected);
        assert!(PUBLIC.iter().all(|p| !found.iter().any(|f| f.ends_with(p))));
    }

    #[test]
    fn mcp_access_levels() {
        let (get, put, post, delete, patch) = (Method::GET, Method::PUT, Method::POST, Method::DELETE, Method::PATCH);
        assert!(allowed(Access::Read, &get, "/v1/notes/today"));
        assert!(!allowed(Access::Read, &post, "/v1/notes/today/append"));
        assert!(allowed(Access::Write, &post, "/v1/notes/today/append"));
        assert!(allowed(Access::Write, &patch, "/v1/tasks/3"));
        assert!(!allowed(Access::Read, &post, "/v1/tasks/3/timer"));
        for access in ["write", "full"] {
            assert!(crate::cli::access_allows(Access::parse(access).unwrap(), "POST", "/v1/tasks/3/timer"));
        }
        assert!(!crate::cli::access_allows(Access::Read, "POST", "/v1/tasks/3/timer"));
        assert!(allowed(Access::Write, &delete, "/v1/tasks/3/recurrence"));
        assert!(allowed(Access::Write, &delete, "/v1/recurrences/3"));
        assert!(!allowed(Access::Write, &put, "/v1/notes/today"));
        assert!(!allowed(Access::Write, &delete, "/v1/tasks/3"));
        assert!(allowed(Access::Full, &put, "/v1/notes/today"));
        assert!(allowed(Access::Full, &delete, "/v1/tasks/3"));
        // La ventana, nunca con el token del MCP; los eventos, con cualquier `access`.
        for access in [Access::Read, Access::Write, Access::Full] {
            for path in ["/v1/window/show", "/v1/window/hide", "/v1/window/toggle", "/v1/ui/open"] {
                assert!(!allowed(access, &post, path), "{path}");
            }
            assert!(allowed(access, &get, "/v1/events"));
        }
    }

    fn config(api: bool, mcp: bool, access: Access) -> Config {
        Config { api, mcp, port: crate::settings::DEFAULT_PORT, access }
    }

    /// Las cuatro filas de la tabla de «Activación y modos» de `docs/api.md`.
    #[test]
    fn each_token_works_only_with_its_section() {
        let (api, mcp) = (Some("a".repeat(64)), Some("m".repeat(64)));
        let call = |c: &Config, given: &str, hook: bool| {
            caller(c, api.as_deref(), mcp.as_deref(), Some(given), hook).map(|c| (c.source, c.access.map(Access::as_str)))
        };
        let (a, m) = (api.as_deref().unwrap(), mcp.as_deref().unwrap());

        let off = config(false, false, Access::Write);
        assert!(!off.serves());
        assert_eq!(call(&off, a, false), Err("apiDisabled"));
        assert_eq!(call(&off, m, false), Err("mcpDisabled"));

        let only_api = config(true, false, Access::Full);
        assert!(only_api.serves());
        assert_eq!(call(&only_api, a, false), Ok((Source::Api, None)));
        assert_eq!(call(&only_api, a, true), Ok((Source::Hook, None)));
        assert_eq!(call(&only_api, m, false), Err("mcpDisabled"));

        let only_mcp = config(false, true, Access::Read);
        assert!(only_mcp.serves());
        assert_eq!(call(&only_mcp, a, false), Err("apiDisabled"));
        assert_eq!(call(&only_mcp, m, false), Ok((Source::Mcp, Some("read"))));
        // El token decide `source`, no la cabecera.
        assert_eq!(call(&only_mcp, m, true), Ok((Source::Mcp, Some("read"))));

        let both = config(true, true, Access::Write);
        assert_eq!(call(&both, a, false), Ok((Source::Api, None)));
        assert_eq!(call(&both, m, false), Ok((Source::Mcp, Some("write"))));

        // Sin token, uno que no es ninguno o uno que ya no existe (borrado: revocado).
        assert_eq!(caller(&both, api.as_deref(), mcp.as_deref(), None, false).err(), Some("unauthorized"));
        assert_eq!(call(&both, "x", false), Err("unauthorized"));
        assert_eq!(caller(&both, api.as_deref(), None, Some(m), false).err(), Some("unauthorized"));
    }

    #[test]
    fn creates_only_the_tokens_of_enabled_sections() {
        for (api, mcp) in [(false, false), (true, false), (false, true), (true, true)] {
            let dir = tempfile::tempdir().unwrap();
            assert!(ensure_tokens(&config(api, mcp, Access::Write), dir.path()).is_empty());
            assert_eq!(dir.path().join(TOKEN).exists(), api, "api={api} mcp={mcp}");
            assert_eq!(dir.path().join(MCP_TOKEN).exists(), mcp, "api={api} mcp={mcp}");
        }
        let dir = tempfile::tempdir().unwrap();
        ensure_tokens(&config(true, true, Access::Write), dir.path());
        let (a, m) = (fs::read_to_string(dir.path().join(TOKEN)).unwrap(), fs::read_to_string(dir.path().join(MCP_TOKEN)).unwrap());
        assert_ne!(a, m);
    }

    #[test]
    fn compares_tokens() {
        assert!(same_token("abc", "abc"));
        assert!(!same_token("abc", "abd"));
        assert!(!same_token("abc", "abcd"));
    }

    #[test]
    fn creates_tokens_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(TOKEN);
        ensure_token(&path).unwrap();
        let token = fs::read_to_string(&path).unwrap();
        assert_eq!(token.len(), 64);
        ensure_token(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), token);
    }

    #[test]
    fn every_error_code_has_a_status() {
        for code in ["noTimer", "invalidTimerAction", "invalidDate", "parentConflict", "invalidRequest", "unauthorized", "mcpDisabled", "noteMissing", "noteConflict"] {
            assert_ne!(status_of(code), StatusCode::INTERNAL_SERVER_ERROR, "{code}");
        }
        assert_eq!(status_of("database"), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
