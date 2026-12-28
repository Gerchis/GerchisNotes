//! Preferencias de la ventana que se cambian desde el menú contextual y se recuerdan
//! entre sesiones, en `window.json` dentro de la carpeta de datos:
//!
//! ```json
//! { "alwaysOnTop": false, "contentProtected": true, "orientation": "horizontal", "language": "es" }
//! ```
//!
//! `language` es el código del idioma elegido (ver `i18n.rs`); sin él, el del sistema.
//!
//! Lo que no esté en el archivo toma el valor de `tauri.conf.json`. Si el archivo
//! no existe o no se puede leer, se usa todo de `tauri.conf.json`. Al arrancar se escriben
//! los valores de la ventana que falten (`fill_missing`), para que el archivo los muestre todos.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "window.json";

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub always_on_top: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_protected: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Forma de la ventana y disposición de la interfaz. Sin preferencia, vertical,
/// que es la forma de `tauri.conf.json`.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    #[default]
    Vertical,
    Horizontal,
}

pub fn load(path: &Path) -> WindowPrefs {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return WindowPrefs::default(),
        Err(e) => {
            eprintln!("No se pudo leer {}: {e}", path.display());
            return WindowPrefs::default();
        }
    };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        eprintln!("{} no es válido, se ignora: {e}", path.display());
        WindowPrefs::default()
    })
}

/// Lee el archivo, aplica `change` y lo vuelve a escribir.
pub fn update(path: &Path, change: impl FnOnce(&mut WindowPrefs)) -> io::Result<()> {
    let mut prefs = load(path);
    change(&mut prefs);
    let text = serde_json::to_string_pretty(&prefs).map_err(io::Error::other)?;
    fs::write(path, text + "\n")
}

/// Escribe en el archivo los valores de la ventana que aún no estén, con el estado con
/// que arranca, para que se vea siempre completo. No toca los que ya hay ni `language`,
/// que sin elección sigue al idioma del sistema. Si no falta nada, no escribe.
pub fn fill_missing(
    path: &Path,
    content_protected: bool,
    always_on_top: bool,
    orientation: Orientation,
) -> io::Result<()> {
    // Un archivo que no se puede leer o no es válido se deja como está, para no perderlo.
    let prefs: WindowPrefs = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(prefs) => prefs,
            Err(_) => return Ok(()),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => WindowPrefs::default(),
        Err(e) => return Err(e),
    };
    if prefs.content_protected.is_some() && prefs.always_on_top.is_some() && prefs.orientation.is_some() {
        return Ok(());
    }
    update(path, |p| {
        p.content_protected.get_or_insert(content_protected);
        p.always_on_top.get_or_insert(always_on_top);
        p.orientation.get_or_insert(orientation);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_missing_adds_only_absent_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, r#"{ "alwaysOnTop": false, "language": "ca" }"#).unwrap();
        fill_missing(&path, true, true, Orientation::Vertical).unwrap();
        let prefs = load(&path);
        assert_eq!(prefs.always_on_top, Some(false));
        assert_eq!(prefs.content_protected, Some(true));
        assert_eq!(prefs.orientation, Some(Orientation::Vertical));
        assert_eq!(prefs.language.as_deref(), Some("ca"));
    }

    #[test]
    fn fill_missing_leaves_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, "{ no es json").unwrap();
        fill_missing(&path, true, true, Orientation::Vertical).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ no es json");
    }

    #[test]
    fn fill_missing_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fill_missing(&path, false, true, Orientation::Horizontal).unwrap();
        let prefs = load(&path);
        assert_eq!(prefs.content_protected, Some(false));
        assert_eq!(prefs.language, None);
    }

    #[test]
    fn missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join(FILE)), WindowPrefs::default());
    }

    #[test]
    fn invalid_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, "{ no es json").unwrap();
        assert_eq!(load(&path), WindowPrefs::default());
    }

    #[test]
    fn update_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        update(&path, |p| p.always_on_top = Some(false)).unwrap();
        assert_eq!(load(&path).always_on_top, Some(false));
        update(&path, |p| p.always_on_top = Some(true)).unwrap();
        assert_eq!(load(&path).always_on_top, Some(true));
    }

    #[test]
    fn update_keeps_other_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        update(&path, |p| p.always_on_top = Some(false)).unwrap();
        update(&path, |p| p.content_protected = Some(false)).unwrap();
        let prefs = load(&path);
        assert_eq!(prefs.always_on_top, Some(false));
        assert_eq!(prefs.content_protected, Some(false));
    }

    #[test]
    fn orientation_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        update(&path, |p| p.orientation = Some(Orientation::Horizontal)).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains(r#""orientation": "horizontal""#));
        assert_eq!(load(&path).orientation, Some(Orientation::Horizontal));
    }

    #[test]
    fn unknown_orientation_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, r#"{ "orientation": "diagonal" }"#).unwrap();
        assert_eq!(load(&path), WindowPrefs::default());
    }

    #[test]
    fn keeps_unknown_fields_out_of_the_way() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        fs::write(&path, r#"{ "alwaysOnTop": false, "other": 1 }"#).unwrap();
        assert_eq!(load(&path).always_on_top, Some(false));
    }
}
