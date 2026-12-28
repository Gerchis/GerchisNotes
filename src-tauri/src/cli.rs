//! Lo que necesita la CLI (`src/bin/gnotes/`) de la aplicación, sin arrancar Tauri ni
//! WebView2: dónde están `config.ini`, los tokens y las notas, el puerto y los textos, y la
//! regla de `[mcp] access` con la que `gnotes mcp` elige qué herramientas ofrece.
//!
//! Las carpetas por defecto son las mismas que da Tauri en Windows (`app_config_dir`,
//! `app_data_dir` y `document_dir`), calculadas con `dirs`, que es lo que usa Tauri por dentro.

use std::path::PathBuf;

use chrono::Days;

pub use crate::{i18n::I18n, settings::Access};
use crate::{IDENTIFIER, api, default_notes_dir, notes, settings, window_prefs};

pub struct Env {
    /// `config.ini`, que siempre está en la carpeta de configuración por defecto.
    pub settings_file: PathBuf,
    /// `api/token`, el de la CLI.
    pub token_file: PathBuf,
    /// `api/mcp-token`, el de `gnotes mcp`.
    pub mcp_token_file: PathBuf,
    pub port: u16,
    pub i18n: I18n,
    notes: notes::NoteFiles,
}

impl Env {
    pub fn load() -> Result<Self, String> {
        let config_root = dirs::config_dir().ok_or("no config folder")?.join(IDENTIFIER);
        let default_config_dir = config_root.join("config");
        let settings_file = default_config_dir.join(settings::FILE);
        let settings = settings::load(&settings_file);
        let config_dir = settings.config_dir.clone().unwrap_or(default_config_dir);
        let data_dir = match settings.data_dir.clone() {
            Some(dir) => dir,
            None => dirs::data_dir().ok_or("no data folder")?.join(IDENTIFIER),
        };
        let notes_dir = match settings.notes_dir.clone() {
            Some(dir) => dir,
            None => default_notes_dir(&dirs::document_dir().ok_or("no Documents folder")?),
        };
        let format = settings
            .note_name
            .as_deref()
            .and_then(|f| notes::NameFormat::parse(f).ok())
            .unwrap_or_default();
        let prefs = data_dir.join(window_prefs::FILE);
        let language = window_prefs::load(&prefs).language;
        let i18n = I18n::new(&config_dir, prefs, language).map_err(|e| e.to_string())?;
        Ok(Self {
            settings_file,
            token_file: config_dir.join(api::TOKEN),
            mcp_token_file: config_dir.join(api::MCP_TOKEN),
            port: settings.port(),
            i18n,
            notes: notes::NoteFiles { dir: notes_dir, format },
        })
    }

    /// Ruta de la nota de `date` (`AAAA-MM-DD`, `today`, `yesterday` o `tomorrow`).
    pub fn note_path(&self, date: &str) -> Option<PathBuf> {
        self.notes.path_for(&resolve_date(date)?).ok()
    }
}

/// `AAAA-MM-DD`, `today`, `yesterday` o `tomorrow`, con la fecha local; `None` si no vale.
pub fn resolve_date(text: &str) -> Option<String> {
    let today = crate::ops::today();
    match text {
        "today" => Some(today),
        "yesterday" => today.checked_sub_days(Days::new(1)),
        "tomorrow" => today.checked_add_days(Days::new(1)),
        _ => notes::parse_date(text).ok(),
    }
    .map(|d| d.to_string())
}

/// Si la API deja hacer `method path` (ruta completa, `/v1/...`) con ese `access`: la misma
/// regla que aplica la aplicación al token del MCP.
pub fn access_allows(access: Access, method: &str, path: &str) -> bool {
    axum::http::Method::from_bytes(method.as_bytes()).is_ok_and(|m| api::allowed(access, &m, path))
}
