mod api;
pub mod cli;
mod config;
mod context_menu;
mod day;
mod hooks;
mod i18n;
mod notes;
mod notices;
mod ops;
mod orientation;
mod recurrence;
mod reminders;
mod settings;
mod shortcuts;
mod tags;
mod tasks;
mod tray;
mod window_prefs;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use tauri::{AppHandle, Manager, State};

use crate::{
    i18n::I18n,
    ops::{Ops, ParentRef, Res, Source, Store},
};

/// Identificador de la aplicación (`tauri.conf.json`): da nombre a sus carpetas. Es anterior
/// al nombre oficial y no cambia con él: cambiarlo movería la configuración y los datos.
pub const IDENTIFIER: &str = "local.notasdiarias.app";

/// Nombre oficial de la aplicación, para los textos que ve el usuario (bandeja, ventana). No
/// se traduce.
pub const PRODUCT_NAME: &str = "Gerchis' Notes";

/// El nombre en CamelCase, para carpetas y archivos (como `productName` en `tauri.conf.json`):
/// se escribe mejor en una consola, y el instalador NSIS no admite el apóstrofo.
pub const PRODUCT_FOLDER: &str = "GerchisNotes";

/// Carpeta de notas de antes del nombre oficial (hasta la 0.4.0).
const LEGACY_NOTES_FOLDER: &str = "Notas diarias";

/// Carpeta de notas por defecto, dentro de Documentos: la del nombre oficial, o la antigua
/// si existe y la nueva no, para no perder las notas de quien no la eligió en `config.ini`.
pub fn default_notes_dir(documents: &Path) -> PathBuf {
    let dir = documents.join(PRODUCT_FOLDER);
    let legacy = documents.join(LEGACY_NOTES_FOLDER);
    if !dir.exists() && legacy.is_dir() { legacy } else { dir }
}

/// Las operaciones, tal y como las pide la interfaz.
fn ui<'a>(app: &'a AppHandle, store: &'a State<Store>, i18n: &'a State<I18n>) -> Ops<'a> {
    Ops::new(store, i18n, app, Source::Ui)
}

#[tauri::command(async)]
fn read_note(app: AppHandle, store: State<Store>, i18n: State<I18n>, date: &str) -> Res<Option<String>> {
    ui(&app, &store, &i18n).read_note(date)
}

#[tauri::command(async)]
fn write_note(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    date: &str,
    content: &str,
    base: Option<&str>,
) -> Res<bool> {
    ui(&app, &store, &i18n).write_note(date, content, base)
}

#[tauri::command(async)]
fn list_tasks(app: AppHandle, store: State<Store>, i18n: State<I18n>, date: &str) -> Res<Vec<tasks::Task>> {
    ui(&app, &store, &i18n).list_tasks(date)
}

#[tauri::command(async)]
fn add_task(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    date: &str,
    text: &str,
    parent_id: Option<i64>,
) -> Res<tasks::Task> {
    let new = ops::NewTask { text: text.into(), parent: parent_id.map(ParentRef::Id), frequency: None };
    Ok(ui(&app, &store, &i18n).create_task(date, new)?.task)
}

#[tauri::command(async)]
fn update_task(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    id: i64,
    text: &str,
    base_text: Option<&str>,
    done: bool,
    in_progress: bool,
) -> Res<tasks::Task> {
    ui(&app, &store, &i18n).update_task(id, text, base_text, done, in_progress)
}

/// `action`: `start`, `pause` o `reset`. Puede haber pausado el temporizador de otra tarea.
#[tauri::command(async)]
fn set_timer(app: AppHandle, store: State<Store>, i18n: State<I18n>, id: i64, action: &str) -> Res<tasks::Task> {
    let ops = ui(&app, &store, &i18n);
    ops.set_timer(id, ops.timer_action(action)?)
}

#[tauri::command(async)]
fn move_task(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    id: i64,
    parent_id: Option<i64>,
    index: usize,
) -> Res<()> {
    let parent = parent_id.map_or(ParentRef::Root, ParentRef::Id);
    ui(&app, &store, &i18n).move_task(id, &parent, index).map(|_| ())
}

#[tauri::command(async)]
fn delete_task(app: AppHandle, store: State<Store>, i18n: State<I18n>, id: i64) -> Res<()> {
    ui(&app, &store, &i18n).delete_task(id)
}

#[tauri::command(async)]
fn import_pending_tasks(app: AppHandle, store: State<Store>, i18n: State<I18n>, from: &str, to: &str) -> Res<usize> {
    ui(&app, &store, &i18n).import_pending(from, to)
}

/// Texto inicial de la nota de `date`, que aún no existe: lo que responde el hook
/// `note.template` (ver `hooks.rs`). `None` si no hay hook, si falla o si la nota ya existe.
/// No escribe nada: la nota se crea cuando se escribe en ella.
#[tauri::command(async)]
fn note_template(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    hooks: State<hooks::Hooks>,
    date: &str,
) -> Res<Option<String>> {
    if ui(&app, &store, &i18n).read_note(date)?.is_some() {
        return Ok(None);
    }
    let path = store.notes.path_for(date).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(hooks.template(date, &path))
}

/// La interfaz ha dejado el día o se ha ocultado, después de guardar: salen ya los
/// `note.saved` que esperaban (ver `hooks.rs`).
#[tauri::command]
fn settle_note_events(hooks: State<hooks::Hooks>) {
    hooks.settle();
}

/// Hace recursiva la tarea (con sus hijas y sus madres) y crea en `today` las copias que tocan.
#[tauri::command(async)]
fn set_recurrence(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    id: i64,
    frequency: recurrence::Frequency,
    today: &str,
) -> Res<()> {
    ui(&app, &store, &i18n).set_recurrence(id, frequency, today)
}

/// Tareas recursivas previstas para `date` si es posterior a `today`; solo para mostrarlas.
#[tauri::command(async)]
fn preview_recurring_tasks(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    date: &str,
    today: &str,
) -> Res<Vec<recurrence::Planned>> {
    ui(&app, &store, &i18n).preview(date, today)
}

#[tauri::command(async)]
fn cancel_recurrence(app: AppHandle, store: State<Store>, i18n: State<I18n>, id: i64) -> Res<()> {
    ui(&app, &store, &i18n).cancel_recurrence(id)
}

/// Cancela la repetición desde una tarea prevista, que solo tiene el id de su regla.
#[tauri::command(async)]
fn cancel_planned_recurrence(app: AppHandle, store: State<Store>, i18n: State<I18n>, rule: i64) -> Res<()> {
    ui(&app, &store, &i18n).cancel_rule(rule)
}

#[tauri::command(async)]
fn day_marks(
    app: AppHandle,
    store: State<Store>,
    i18n: State<I18n>,
    from: &str,
    to: &str,
    today: &str,
) -> Res<BTreeMap<String, ops::DayMark>> {
    ui(&app, &store, &i18n).day_marks(from, to, today)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Debe ir primero: volver a abrir la aplicación muestra la que ya está en marcha.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol(config::SCHEME, config::protocol)
        .setup(|app| {
            let default_config_dir = config::default_dir(app.handle())?;
            let settings = settings::load(&default_config_dir.join(settings::FILE));
            let api_config = api::Config::from(&settings);
            app.manage(config::ConfigDir(settings.config_dir.unwrap_or(default_config_dir)));
            let notes_dir = match settings.notes_dir {
                Some(dir) => dir,
                None => default_notes_dir(&app.path().document_dir()?),
            };
            // Un formato no válido usaría otro nombre sin avisar: se queda el de por defecto.
            let note_name = match settings.note_name.as_deref().map(notes::NameFormat::parse) {
                Some(Ok(format)) => format,
                Some(Err(e)) => {
                    eprintln!("{}: {e}", settings::FILE);
                    notes::NameFormat::default()
                }
                None => notes::NameFormat::default(),
            };
            let data_dir = match settings.data_dir {
                Some(dir) => dir,
                None => app.path().app_data_dir()?,
            };
            fs::create_dir_all(&data_dir)?;
            let db = tasks::open(&data_dir.join("tareas.db"))?;
            app.manage(Store {
                notes: notes::NoteFiles { dir: notes_dir, format: note_name },
                db: Mutex::new(db),
                notes_lock: Mutex::new(()),
            });
            let prefs_path = data_dir.join(window_prefs::FILE);
            let prefs = window_prefs::load(&prefs_path);
            // Antes de vigilar la carpeta: el vigilante recarga los idiomas.
            let config_dir = config::dir(app.handle())?;
            app.manage(I18n::new(&config_dir, prefs_path.clone(), prefs.language.clone())?);
            config::setup(app.handle())?;
            // Antes que la API: lo que cambie por ella también llega a los hooks.
            let handle = app.handle().clone();
            let tr: hooks::Tr = Arc::new(move |key, args| handle.state::<I18n>().tr(key, args));
            let api_port = api_config.api.then_some(api_config.port);
            app.manage(hooks::Hooks::start(&config_dir, api_port, tr));
            // Solo si se ha activado la API o el MCP; si no, no se arranca nada.
            api::start(app.handle(), api_config, &config_dir);
            app.manage(tray::QuitPending::default());
            let main = app.config().app.windows.iter().find(|w| w.label == "main");
            let default_protected = main.is_some_and(|w| w.content_protected);
            let default_on_top = main.is_some_and(|w| w.always_on_top);
            let protected = prefs.content_protected.unwrap_or(default_protected);
            let on_top = prefs.always_on_top.unwrap_or(default_on_top);
            let orientation = prefs.orientation.unwrap_or_default();
            // Se escriben los valores que falten para que el archivo muestre siempre el estado actual.
            if let Err(e) = window_prefs::fill_missing(&prefs_path, protected, on_top, orientation) {
                eprintln!("No se pudo completar {}: {e}", prefs_path.display());
            }
            app.manage(context_menu::MenuState::new(protected, on_top, orientation, prefs_path));
            if let Some(window) = app.get_webview_window("main") {
                if protected != default_protected {
                    window.set_content_protected(protected)?;
                }
                if on_top != default_on_top {
                    window.set_always_on_top(on_top)?;
                }
                orientation::shape(&window, orientation)?;
                context_menu::install(&window)?;
            }
            tray::create(app.handle())?;
            shortcuts::setup(app.handle(), &settings.shortcuts)?;
            let version = app.package_info().version.to_string();
            hooks::emit(app.handle(), "app.started", Source::System, serde_json::json!({ "version": version }));
            // Las copias recursivas de hoy, `day.started` y el temporizador hasta medianoche.
            day::start(app.handle());
            notices::listen(app.handle())?;
            // Las cuentas atrás y las horas de las tareas de hoy: lo que venciera con la aplicación
            // cerrada y lo que venga. Después de `day::start`, que crea las copias recursivas.
            reminders::start(app.handle());
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            read_note,
            write_note,
            note_template,
            list_tasks,
            add_task,
            update_task,
            set_timer,
            move_task,
            delete_task,
            import_pending_tasks,
            settle_note_events,
            set_recurrence,
            cancel_recurrence,
            preview_recurring_tasks,
            cancel_planned_recurrence,
            day_marks,
            context_menu::set_appearance_menu,
            i18n::get_translations,
            orientation::get_orientation,
            shortcuts::get_shortcuts,
            tray::quit,
            tray::cancel_quit
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_notes_dir_keeps_the_legacy_folder_only_if_the_new_one_is_missing() {
        let docs = std::env::temp_dir().join(format!("notas-default-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&docs);
        fs::create_dir_all(&docs).unwrap();
        assert_eq!(default_notes_dir(&docs), docs.join(PRODUCT_FOLDER));
        fs::create_dir(docs.join(LEGACY_NOTES_FOLDER)).unwrap();
        assert_eq!(default_notes_dir(&docs), docs.join(LEGACY_NOTES_FOLDER));
        fs::create_dir(docs.join(PRODUCT_FOLDER)).unwrap();
        assert_eq!(default_notes_dir(&docs), docs.join(PRODUCT_FOLDER));
        fs::remove_dir_all(&docs).unwrap();
    }
}
