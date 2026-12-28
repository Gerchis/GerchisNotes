//! Ajustes del usuario en `config.ini`, dentro de la carpeta de configuración por defecto
//! (`%APPDATA%\local.notasdiarias.app\config`). Sustituyen a las variables de entorno:
//! un archivo es más fácil de encontrar y cambiar para el cliente.
//!
//! ```ini
//! [folders]
//! notes = D:\Obsidian\Daily
//! data =
//! config =
//!
//! [notes]
//! name = YYYY/MM/YYYY-MM-DD
//!
//! [shortcuts]
//! show_hide = Ctrl+Alt+N
//!
//! [api]
//! enabled = true
//! port = 47615
//!
//! [mcp]
//! enabled = false
//! access = write
//! ```
//!
//! Se leen solo al arrancar: cambian carpetas que ya están abiertas.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

pub const FILE: &str = "config.ini";
/// Puerto de la API si `port` está vacío.
pub const DEFAULT_PORT: u16 = 47615;
const TEMPLATE: &str = include_str!("../templates/config.ini");

/// Carpetas elegidas; `None` es la de por defecto.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub notes_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    /// Formato del nombre de las notas, sin validar (ver `notes::NameFormat`).
    pub note_name: Option<String>,
    /// Atajos cambiados, por acción y sin validar (ver `shortcuts`). Los vacíos no están.
    pub shortcuts: BTreeMap<String, String>,
    /// `[api] enabled`: la API para la CLI, los scripts y los hooks.
    pub api_enabled: bool,
    /// `[api] port`; `None`, `DEFAULT_PORT`.
    pub api_port: Option<u16>,
    /// `[mcp] enabled`: el token de `gnotes mcp`.
    pub mcp_enabled: bool,
    pub mcp_access: Access,
}

impl Settings {
    pub fn port(&self) -> u16 {
        self.api_port.unwrap_or(DEFAULT_PORT)
    }
}

/// Lo que puede hacer el agente con `gnotes mcp` (`[mcp] access`).
#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub enum Access {
    /// Solo leer notas y tareas.
    Read,
    /// También añadir a las notas y crear y cambiar tareas.
    #[default]
    Write,
    /// También sustituir notas y eliminar tareas.
    Full,
}

impl Access {
    /// `read`, `write` o `full`, sin distinguir mayúsculas.
    pub fn parse(text: &str) -> Option<Access> {
        match text.to_ascii_lowercase().as_str() {
            "read" => Some(Access::Read),
            "write" => Some(Access::Write),
            "full" => Some(Access::Full),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Write => "write",
            Access::Full => "full",
        }
    }
}

/// Lee el archivo y lo crea con la plantilla si no existe. Un archivo que no se puede
/// leer deja los valores por defecto.
pub fn load(path: &Path) -> Settings {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(path, TEMPLATE) {
            eprintln!("Cannot create {}: {e}", path.display());
        }
        return Settings::default();
    }
    match fs::read_to_string(path) {
        Ok(text) => parse(&text, path.parent().unwrap_or(Path::new("."))),
        Err(e) => {
            eprintln!("Cannot read {}: {e}", path.display());
            Settings::default()
        }
    }
}

/// `base` resuelve las rutas relativas. Las líneas que no se entienden se ignoran.
fn parse(text: &str, base: &Path) -> Settings {
    let mut settings = Settings::default();
    let mut section = String::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            eprintln!("{FILE}, line {}: expected key = value", n + 1);
            continue;
        };
        let slot = match (section.as_str(), key.trim().to_ascii_lowercase().as_str()) {
            ("folders", "notes") => &mut settings.notes_dir,
            ("folders", "data") => &mut settings.data_dir,
            ("folders", "config") => &mut settings.config_dir,
            ("shortcuts", action) => {
                let value = unquote(value);
                if !value.is_empty() {
                    settings.shortcuts.insert(action.to_string(), value.to_string());
                }
                continue;
            }
            ("notes", "name") => {
                settings.note_name = Some(unquote(value)).filter(|v| !v.is_empty()).map(str::to_string);
                continue;
            }
            ("api", "enabled") => {
                settings.api_enabled = flag(value, n);
                continue;
            }
            ("api", "port") => {
                let value = unquote(value);
                settings.api_port = match value.parse::<u16>() {
                    _ if value.is_empty() => None,
                    Ok(port) if port > 0 => Some(port),
                    _ => {
                        eprintln!("{FILE}, line {}: \"{value}\" is not a port", n + 1);
                        None
                    }
                };
                continue;
            }
            ("mcp", "enabled") => {
                settings.mcp_enabled = flag(value, n);
                continue;
            }
            ("mcp", "access") => {
                let value = unquote(value);
                settings.mcp_access = match Access::parse(value) {
                    Some(access) => access,
                    None if value.is_empty() => Access::Write,
                    None => {
                        eprintln!("{FILE}, line {}: unknown access \"{value}\", using write", n + 1);
                        Access::Write
                    }
                };
                continue;
            }
            (section, key) => {
                eprintln!("{FILE}, line {}: unknown setting [{section}] {key}", n + 1);
                continue;
            }
        };
        *slot = path(value, base);
    }
    settings
}

/// `true` o `false` (también `yes`/`no`, `on`/`off`, `1`/`0`); vacío o no válido, `false`.
fn flag(value: &str, line: usize) -> bool {
    match unquote(value).to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => true,
        "" | "false" | "no" | "off" | "0" => false,
        other => {
            eprintln!("{FILE}, line {}: \"{other}\" is not true or false", line + 1);
            false
        }
    }
}

/// Sin espacios alrededor ni comillas opcionales.
fn unquote(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
        .trim()
}

fn path(value: &str, base: &Path) -> Option<PathBuf> {
    let value = unquote(value);
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(expand(value));
    Some(if path.is_absolute() { path } else { base.join(path) })
}

/// Sustituye `%VARIABLE%` por su valor; las que no existen se dejan tal cual.
fn expand(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match env::var(&after[..end]) {
                Ok(v) => {
                    out.push_str(&v);
                    rest = &after[end + 1..];
                }
                Err(_) => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> PathBuf {
        env::temp_dir().join("notas-settings-base")
    }

    #[test]
    fn template_has_defaults() {
        assert_eq!(parse(TEMPLATE, &base()), Settings::default());
    }

    #[test]
    fn reads_folders() {
        let abs = env::temp_dir().join("notes");
        let text = format!(
            "\u{feff}; comment\n[Folders]\nnotes = \"{}\"\n Data=data\n# other\nconfig =  \n",
            abs.display()
        );
        let s = parse(&text, &base());
        assert_eq!(s.notes_dir, Some(abs));
        assert_eq!(s.data_dir, Some(base().join("data")));
        assert_eq!(s.config_dir, None);
        assert_eq!(s.note_name, None);
    }

    #[test]
    fn reads_note_name() {
        let s = parse("[notes]\nname = \" YYYY/MM/[Day] DD \"\n", &base());
        assert_eq!(s.note_name.as_deref(), Some("YYYY/MM/[Day] DD"));
        assert_eq!(parse("[notes]\nname =\n", &base()).note_name, None);
    }

    #[test]
    fn reads_shortcuts() {
        let s = parse("[Shortcuts]\nShow_Hide = \"Ctrl+Alt+H\"\nquick_note =\nfocus_note = none\n", &base());
        assert_eq!(s.shortcuts.get("show_hide").map(String::as_str), Some("Ctrl+Alt+H"));
        assert_eq!(s.shortcuts.get("quick_note"), None);
        assert_eq!(s.shortcuts.get("focus_note").map(String::as_str), Some("none"));
    }

    #[test]
    fn reads_api_and_mcp() {
        let s = parse("[api]\nenabled = True\nport = 5000\n[mcp]\nenabled = yes\naccess = FULL\n", &base());
        assert!(s.api_enabled && s.mcp_enabled);
        assert_eq!((s.port(), s.mcp_access), (5000, Access::Full));
        let s = parse("[api]\nenabled = maybe\nport = 99999\n[mcp]\naccess = admin\n", &base());
        assert!(!s.api_enabled && !s.mcp_enabled);
        assert_eq!((s.port(), s.mcp_access), (DEFAULT_PORT, Access::Write));
    }

    #[test]
    fn ignores_unknown_and_outside_section() {
        let s = parse("notes = x\n[other]\nnotes = y\n[folders]\nfoo = z\nbroken\n", &base());
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn expands_variables() {
        // SAFETY: solo este test usa la variable.
        unsafe { env::set_var("NOTAS_SETTINGS_TEST", "abc") };
        assert_eq!(expand("%NOTAS_SETTINGS_TEST%\\x"), "abc\\x");
        assert_eq!(expand("100%"), "100%");
        assert_eq!(expand("%NOPE_NOT_SET_XYZ%\\a"), "%NOPE_NOT_SET_XYZ%\\a");
        assert_eq!(expand("a%%b"), "a%%b");
    }

    #[test]
    fn creates_template() {
        let dir = env::temp_dir().join(format!("notas-settings-{}", std::process::id()));
        let file = dir.join(FILE);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(load(&file), Settings::default());
        assert_eq!(fs::read_to_string(&file).unwrap(), TEMPLATE);
        fs::write(&file, "[folders]\ndata = d\n").unwrap();
        assert_eq!(load(&file).data_dir, Some(dir.join("d")));
        let _ = fs::remove_dir_all(&dir);
    }
}
