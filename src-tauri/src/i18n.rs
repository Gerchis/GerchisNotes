//! Idiomas de la interfaz: un archivo JSON por idioma en `config/lang`, con el código del
//! idioma como nombre (`es.json`, `en.json`, `pt-BR.json`…).
//!
//! ```json
//! { "language.name": "Español", "language.locale": "es-ES", "menu.theme": "Tema", … }
//! ```
//!
//! - `language.name` es el nombre en el submenú «Idioma» (si falta, el código) y
//!   `language.locale`, la configuración regional de fechas y horas (si falta, el código).
//! - Las claves que falten en un archivo toman el texto de la plantilla inglesa, que va
//!   dentro de la aplicación: un idioma a medias o un archivo roto nunca dejan huecos.
//! - `{nombre}` en un texto se sustituye por un valor (`{count}`, `{text}`…). Los plurales
//!   van en claves `.one` y `.other`, que elige la interfaz.
//!
//! Rust es la fuente de los textos: los usa en el menú contextual, la bandeja y los
//! errores, y la interfaz los pide con `get_translations`. Al elegir otro idioma en el menú,
//! o al editar el archivo del idioma actual, se emite `language-changed` con los textos nuevos.
//! La elección se recuerda en `window.json`; sin elección, se usa el idioma del sistema si hay
//! archivo para él, y si no, el inglés.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, RwLock},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// Subcarpeta de `config`.
pub const DIR: &str = "lang";
const FALLBACK: &str = "en";

/// Plantillas que se copian a `config/lang` al crearla. La primera es la de reserva.
const TEMPLATES: &[(&str, &str)] = &[
    (FALLBACK, include_str!("../templates/lang/en.json")),
    ("es", include_str!("../templates/lang/es.json")),
];

pub type Texts = BTreeMap<String, String>;

static BUILTIN: LazyLock<Texts> =
    LazyLock::new(|| parse(TEMPLATES[0].1).expect("la plantilla inglesa debe ser válida"));

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Language {
    pub code: String,
    pub name: String,
}

/// Lo que recibe la interfaz.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Translations {
    /// Código del idioma (nombre del archivo), o `en` si no hay ninguno.
    pub lang: String,
    pub locale: String,
    pub texts: Texts,
}

struct Loaded {
    /// La elección del usuario, aunque su archivo ya no exista.
    chosen: Option<String>,
    languages: Vec<Language>,
    current: Translations,
}

pub struct I18n {
    dir: PathBuf,
    /// `window.json`, donde se recuerda la elección.
    prefs: PathBuf,
    /// Idioma del sistema (`es-ES`), si se conoce.
    system: Option<String>,
    state: RwLock<Loaded>,
}

impl I18n {
    /// Crea `config/lang` con las plantillas si no existe y carga el idioma.
    pub fn new(config_dir: &Path, prefs: PathBuf, chosen: Option<String>) -> io::Result<Self> {
        let dir = config_dir.join(DIR);
        if !dir.exists() {
            fs::create_dir_all(&dir)?;
            for (code, text) in TEMPLATES {
                fs::write(dir.join(format!("{code}.json")), text)?;
            }
        }
        ensure_one(&dir);
        let system = sys_locale::get_locale();
        let state = RwLock::new(load(&dir, chosen, system.as_deref()));
        Ok(Self { dir, prefs, system, state })
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Loaded> {
        self.state.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn t(&self, key: &str) -> String {
        self.tr(key, &[])
    }

    /// Texto de `key` con sus `{nombre}` sustituidos por los valores de `args`.
    pub fn tr(&self, key: &str, args: &[(&str, &str)]) -> String {
        let state = self.read();
        let text = state.current.texts.get(key).map_or(key, String::as_str);
        fill(text, args)
    }

    pub fn translations(&self) -> Translations {
        self.read().current.clone()
    }

    /// Los idiomas que hay y el código del actual.
    pub fn languages(&self) -> (Vec<Language>, String) {
        let state = self.read();
        (state.languages.clone(), state.current.lang.clone())
    }

    /// Vuelve a leer la carpeta y el idioma, con la nueva elección si la hay.
    /// `true` si los textos han cambiado.
    fn reload(&self, choose: Option<String>) -> bool {
        ensure_one(&self.dir);
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        let chosen = choose.or_else(|| state.chosen.clone());
        let next = load(&self.dir, chosen, self.system.as_deref());
        let changed = next.current != state.current;
        *state = next;
        changed
    }
}

#[tauri::command]
pub fn get_translations(i18n: State<I18n>) -> Translations {
    i18n.translations()
}

/// Ha cambiado un archivo de `config/lang`: si afecta a los textos, se avisa.
pub fn reload<R: Runtime>(app: &AppHandle<R>) {
    let i18n = app.state::<I18n>();
    if i18n.reload(None) {
        announce(app, &i18n);
    }
}

/// Elección en el submenú «Idioma».
pub fn choose<R: Runtime>(app: &AppHandle<R>, code: &str) {
    let i18n = app.state::<I18n>();
    let saved = crate::window_prefs::update(&i18n.prefs, |p| p.language = Some(code.to_string()));
    if let Err(e) = saved {
        eprintln!("No se pudo guardar el idioma: {e}");
    }
    if i18n.reload(Some(code.to_string())) {
        announce(app, &i18n);
    }
}

fn announce<R: Runtime>(app: &AppHandle<R>, i18n: &I18n) {
    crate::tray::relabel(app, i18n);
    if let Err(e) = app.emit("language-changed", i18n.translations()) {
        eprintln!("{e}");
    }
}

/// Si en la carpeta no queda ningún idioma, vuelve a crear `en.json`: sirve de plantilla
/// para traducir y mantiene el submenú «Idioma».
fn ensure_one(dir: &Path) {
    let has_any = fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| e.path().extension().is_some_and(|ext| ext == "json"))
    });
    if has_any || !dir.is_dir() {
        return;
    }
    let (code, text) = TEMPLATES[0];
    if let Err(e) = fs::write(dir.join(format!("{code}.json")), text) {
        eprintln!("No se pudo crear {code}.json: {e}");
    }
}

fn load(dir: &Path, chosen: Option<String>, system: Option<&str>) -> Loaded {
    let languages = scan(dir);
    let current = resolve(&languages, chosen.as_deref(), system)
        .and_then(|code| {
            let texts = read(&dir.join(format!("{code}.json")))?;
            Some(merge(code, texts))
        })
        .unwrap_or_else(|| merge(FALLBACK, Texts::new()));
    Loaded { chosen, languages, current }
}

/// Los idiomas de la carpeta, ordenados por nombre. Un archivo que no se puede leer no aparece.
fn scan(dir: &Path) -> Vec<Language> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut languages: Vec<Language> = entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? != "json" {
                return None;
            }
            let code = path.file_stem()?.to_str()?.to_string();
            let texts = read(&path)?;
            let name = texts.get("language.name").cloned().unwrap_or_else(|| code.clone());
            Some(Language { code, name })
        })
        .collect();
    languages.sort_by_cached_key(|l| (l.name.to_lowercase(), l.code.clone()));
    languages
}

fn read(path: &Path) -> Option<Texts> {
    let text = fs::read_to_string(path)
        .map_err(|e| eprintln!("No se pudo leer {}: {e}", path.display()))
        .ok()?;
    parse(&text)
        .map_err(|e| eprintln!("{} no es válido, se ignora: {e}", path.display()))
        .ok()
}

/// Un objeto JSON plano. Los valores que no son texto se ignoran.
fn parse(text: &str) -> serde_json::Result<Texts> {
    // Un BOM al principio (lo añaden algunos editores de Windows) no es JSON.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text)?;
    Ok(map
        .into_iter()
        .filter_map(|(k, v)| match v {
            serde_json::Value::String(s) => Some((k, s)),
            _ => None,
        })
        .collect())
}

/// Los textos del archivo sobre los de la plantilla inglesa.
fn merge(code: &str, texts: Texts) -> Translations {
    let mut all = BUILTIN.clone();
    let own_locale = texts.get("language.locale").cloned();
    all.extend(texts);
    // La configuración regional inglesa no vale para otro idioma que no la defina.
    let locale = own_locale.unwrap_or_else(|| {
        if code == FALLBACK { all["language.locale"].clone() } else { code.to_string() }
    });
    all.insert("language.locale".into(), locale.clone());
    Translations { lang: code.to_string(), locale, texts: all }
}

/// El idioma que se usa: el elegido, el del sistema (`es-ES`, y si no `es`), el inglés
/// o el primero que haya; `None` si la carpeta está vacía.
fn resolve<'a>(languages: &'a [Language], chosen: Option<&str>, system: Option<&str>) -> Option<&'a str> {
    let primary = system.and_then(|s| s.split(['-', '_']).next());
    let system = system.map(|s| s.replace('_', "-"));
    let find = |code: &str| languages.iter().find(|l| l.code.eq_ignore_ascii_case(code));
    [chosen, system.as_deref(), primary, Some(FALLBACK)]
        .into_iter()
        .flatten()
        .find_map(find)
        .or(languages.first())
        .map(|l| l.code.as_str())
}

/// Sustituye `{nombre}` por su valor. Lo que no está en `args` se deja tal cual.
fn fill(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = text.to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(code: &str) -> Language {
        Language { code: code.into(), name: code.into() }
    }

    #[test]
    fn templates_have_the_same_keys() {
        let keys = |text| parse(text).unwrap().into_keys().collect::<Vec<_>>();
        let english = keys(TEMPLATES[0].1);
        for (code, text) in TEMPLATES {
            assert_eq!(keys(text), english, "{code}.json");
        }
    }

    #[test]
    fn resolves_in_order() {
        let all = [lang("en"), lang("es"), lang("pt-BR")];
        assert_eq!(resolve(&all, Some("es"), Some("en-US")), Some("es"));
        assert_eq!(resolve(&all, Some("fr"), Some("pt_BR")), Some("pt-BR"));
        assert_eq!(resolve(&all, None, Some("es-MX")), Some("es"));
        assert_eq!(resolve(&all, None, Some("de-DE")), Some("en"));
        assert_eq!(resolve(&[lang("es")], None, None), Some("es"));
        assert_eq!(resolve(&[], Some("es"), None), None);
    }

    #[test]
    fn fills_placeholders() {
        assert_eq!(fill("Ya hay «{text}» ({text})", &[("text", "pan")]), "Ya hay «pan» (pan)");
        assert_eq!(fill("{count} y {other}", &[("count", "2")]), "2 y {other}");
    }

    #[test]
    fn missing_keys_fall_back_to_english() {
        let texts = parse(r#"{ "menu.theme": "Thème", "x": 1 }"#).unwrap();
        let t = merge("fr", texts);
        assert_eq!(t.texts["menu.theme"], "Thème");
        assert_eq!(t.texts["menu.style"], "Style");
        assert_eq!(t.locale, "fr");
        assert!(!t.texts.contains_key("x"));
    }

    #[test]
    fn creates_templates_and_loads_them() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = dir.path().join("window.json");
        let i18n = I18n::new(dir.path(), prefs, Some("es".into())).unwrap();
        assert!(dir.path().join("lang/en.json").exists());
        assert_eq!(i18n.t("menu.theme"), "Tema");
        assert_eq!(i18n.tr("error.invalidDate", &[("date", "x")]), "Fecha no válida: x");
        let (languages, current) = i18n.languages();
        assert_eq!(current, "es");
        assert_eq!(languages, [lang("en").with_name("English"), lang("es").with_name("Español")]);
    }

    #[test]
    fn broken_file_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(DIR)).unwrap();
        fs::write(dir.path().join("lang/es.json"), "{ roto").unwrap();
        fs::write(dir.path().join("lang/fr.json"), "\u{feff}{ \"menu.theme\": \"Thème\" }").unwrap();
        let i18n = I18n::new(dir.path(), dir.path().join("window.json"), Some("es".into())).unwrap();
        assert_eq!(i18n.languages().0, [lang("fr")]);
        assert_eq!(i18n.t("menu.theme"), "Thème");
    }

    #[test]
    fn empty_folder_gets_english_back() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(DIR)).unwrap();
        let i18n = I18n::new(dir.path(), dir.path().join("window.json"), None).unwrap();
        assert!(dir.path().join("lang/en.json").exists());
        assert!(!dir.path().join("lang/es.json").exists());
        assert_eq!(i18n.t("menu.theme"), "Theme");
        assert_eq!(i18n.translations().locale, "en-US");
        // También si se borran con la aplicación abierta.
        fs::remove_file(dir.path().join("lang/en.json")).unwrap();
        i18n.reload(None);
        assert!(dir.path().join("lang/en.json").exists());
        assert_eq!(i18n.languages().0, [lang("en").with_name("English")]);
    }

    impl Language {
        fn with_name(mut self, name: &str) -> Self {
            self.name = name.into();
            self
        }
    }
}
