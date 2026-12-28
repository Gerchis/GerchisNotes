//! Carpeta de configuración del usuario (`config`, dentro de la carpeta de la aplicación):
//! archivos que puede editar para personalizarla, cada tipo en su subcarpeta.
//!
//! ```text
//! config/
//!   config.ini   (siempre en la carpeta por defecto: ver `settings.rs`)
//!   api/         (tokens: ver `api.rs`)
//!   hooks/
//!     hooks.json (ver `hooks.rs`)
//!     hooks.log
//!   lang/
//!     en.json
//!     es.json
//!   styles/
//!     style.css
//! ```
//!
//! Los idiomas (`lang`) los lee Rust: ver `i18n.rs`.
//!
//! - La interfaz carga los archivos con el protocolo `config` (en Windows,
//!   `http://config.localhost/<ruta>`), que los lee del disco en cada petición.
//! - Al cambiar un archivo se emite `config-file-changed` con su ruta relativa a `config`
//!   (`styles/style.css`), para que la interfaz lo recargue sin reiniciar.

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use notify_debouncer_mini::{
    DebounceEventResult, DebouncedEventBatch, new_debouncer, notify::RecursiveMode,
};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, UriSchemeContext,
    http::{Request, Response, StatusCode},
};

pub const SCHEME: &str = "config";

/// Carpeta en uso: la de `config.ini` o la de por defecto. Se decide en `setup`.
pub struct ConfigDir(pub PathBuf);

const STYLES: &str = "styles/style.css";
const STYLES_TEMPLATE: &str = include_str!("../templates/style.css");

/// Archivos que se sirven a la interfaz, relativos a `config`, con su plantilla.
/// Nada más es accesible.
const SERVED: &[(&str, &str)] = &[(STYLES, STYLES_TEMPLATE)];

/// Donde está siempre `config.ini`, aunque este cambie la carpeta de idiomas y estilos.
pub fn default_dir<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<PathBuf> {
    Ok(app.path().app_config_dir()?.join("config"))
}

pub fn dir<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<PathBuf> {
    match app.try_state::<ConfigDir>() {
        Some(dir) => Ok(dir.0.clone()),
        None => default_dir(app),
    }
}

/// Crea las carpetas, deja la plantilla de estilos si no hay ninguno y empieza a vigilarlas.
pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let dir = dir(app)?;
    let styles = dir.join(STYLES);
    if let Some(parent) = styles.parent() {
        fs::create_dir_all(parent)?;
    }
    if !styles.exists() {
        fs::write(&styles, STYLES_TEMPLATE)?;
    }
    // Sin vigilante la aplicación funciona igual: la interfaz también recarga al recuperar el foco.
    if let Err(e) = watch(app, &dir) {
        eprintln!("No se puede vigilar la carpeta de configuración: {e}");
    }
    Ok(())
}

fn watch<R: Runtime>(app: &AppHandle<R>, dir: &Path) -> notify_debouncer_mini::notify::Result<()> {
    let (handle, root) = (app.clone(), dir.to_path_buf());
    // Los editores guardan en varios pasos (temporal, renombrar…): se agrupan los eventos.
    let mut debouncer = new_debouncer(Duration::from_millis(200), move |res: DebounceEventResult| {
        let mut names: Vec<String> = match res {
            Ok(DebouncedEventBatch::Events(events)) => events
                .iter()
                .filter_map(|e| relative(&root, &e.path))
                .collect(),
            // `Rescan` (se han perdido eventos): puede haber cambiado cualquiera.
            Ok(_) => SERVED
                .iter()
                .map(|(path, _)| path.to_string())
                .chain([crate::i18n::DIR.to_string(), crate::hooks::FILE.to_string()])
                .collect(),
            Err(e) => return eprintln!("Error vigilando la carpeta de configuración: {e}"),
        };
        names.sort();
        names.dedup();
        if names.iter().any(|name| name.split('/').next() == Some(crate::i18n::DIR)) {
            crate::i18n::reload(&handle);
        }
        // `hooks.json` se recarga en caliente; `hooks.log`, en la misma carpeta, no cuenta.
        if names.iter().any(|name| name == crate::hooks::FILE) {
            crate::hooks::reload(&handle);
        }
        for name in names {
            if let Err(e) = handle.emit("config-file-changed", name) {
                eprintln!("{e}");
            }
        }
    })?;
    // Se vigila la carpeta y no el archivo: guardar renombrando rompe la vigilancia del archivo.
    debouncer.watcher().watch(dir, RecursiveMode::Recursive)?;
    // Vive mientras la aplicación.
    app.manage(Mutex::new(debouncer));
    Ok(())
}

/// Ruta relativa a `root` con `/`, como la pide la interfaz.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> =
        path.strip_prefix(root).ok()?.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// Sirve los archivos de `SERVED`. Si uno no existe se sirve su plantilla: la página
/// puede pedirlo antes de que `setup` lo haya creado.
pub fn protocol<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let name = request.uri().path().trim_start_matches('/');
    let respond = |status: StatusCode, body: Vec<u8>| {
        Response::builder()
            .status(status)
            .header("Content-Type", "text/css; charset=utf-8")
            // Siempre del disco, para que la recarga vea el último cambio.
            .header("Cache-Control", "no-store")
            // La página tiene otro origen y lee las reglas para descubrir paletas y estilos.
            .header("Access-Control-Allow-Origin", "*")
            .body(Cow::Owned(body))
            .unwrap()
    };
    let Some((_, template)) = SERVED.iter().find(|(path, _)| *path == name) else {
        return respond(StatusCode::NOT_FOUND, Vec::new());
    };
    let body = dir(ctx.app_handle())
        .ok()
        .and_then(|dir| fs::read(dir.join(name)).ok())
        .unwrap_or_else(|| template.as_bytes().to_vec());
    respond(StatusCode::OK, body)
}

/// Abre la carpeta en el explorador de archivos.
pub fn open<R: Runtime>(app: &AppHandle<R>) {
    use tauri_plugin_opener::OpenerExt;
    let result = dir(app)
        .map_err(|e| e.to_string())
        .and_then(|dir| app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string()));
    if let Err(e) = result {
        eprintln!("No se pudo abrir la carpeta de configuración: {e}");
    }
}
