//! Añade al final del menú contextual nativo de WebView2 «Ir a la carpeta de configuración» e «Idioma»
//! y, tras un separador, «Tema», «Estilo», «Paleta», «Orientación», «Siempre en primer plano» y «Ocultar al compartir pantalla»,
//! conservando sus opciones (copiar, pegar, corrector, inspeccionar…). Sobre una tarea, añade además «Nueva subtarea» al principio
//! y, según sea recursiva o no, «Dejar de repetir» o el submenú «Repetir» (cada día, semana o mes); y
//! sobre un día del calendario con tareas pendientes, «Importar tareas incompletas»; sobre el reloj,
//! el submenú «Formato de hora», y sobre cualquier punto del calendario, «Primer día de la semana».
//!
//! Las opciones y la elección actual las manda la interfaz con `set_appearance_menu`,
//! que es la que las define; al elegir una se le devuelve el evento `appearance-selected`.
//! La tarea o el día bajo el menú se le preguntan a la página al abrirlo
//! (`window.__contextTask` y `window.__contextDay`, que fija `src/lib/contextMenu.ts`);
//! al elegir «Nueva subtarea» se le devuelve `subtask-requested` con el id de la tarea; al elegir
//! una frecuencia de «Repetir», `recurrence-requested` con el id y la frecuencia, y al elegir
//! «Dejar de repetir», `recurrence-cancel-requested` con el id. Si la tarea es recursiva lo
//! dice `window.__contextRecurrence` (su frecuencia, o vacío si no lo es). Sobre una tarea
//! prevista de un día futuro (`window.__contextPlanned`, el id de su regla) solo ofrece
//! «Dejar de repetir», que devuelve `planned-cancel-requested` con ese id. Si la tarea tiene un
//! temporizador con tiempo transcurrido (`window.__contextTimer`), ofrece «Reiniciar temporizador»,
//! que devuelve `timer-reset-requested` con el id;
//! y al elegir «Importar tareas incompletas», `import-requested` con la fecha del día.
//! Sobre el reloj, la página da su formato actual (`window.__contextClock`) y al elegir
//! otro se le devuelve `clock-format-selected` con la clave del formato. Sobre el calendario,
//! da el primer día de la semana elegido (`window.__contextWeekStart`) y al elegir otro se le
//! devuelve `week-start-selected` con su clave.
//!
//! Los textos son los del idioma elegido (`i18n.rs`), y los idiomas del submenú «Idioma»,
//! los archivos de `config/lang`; cada uno con su propio nombre.

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};

use crate::window_prefs::Orientation;

#[derive(Deserialize, Default, Clone)]
pub struct Choices {
    /// Pares (clave, etiqueta).
    themes: Vec<(String, String)>,
    styles: Vec<(String, String)>,
    palettes: Vec<(String, String)>,
    theme: String,
    style: String,
    palette: String,
}

pub struct MenuState {
    choices: Mutex<Choices>,
    /// Si la ventana está oculta en las capturas y al compartir pantalla. Se recuerda en `prefs`.
    protected: AtomicBool,
    /// Si la ventana está siempre por encima de las demás. Se recuerda en `prefs`.
    on_top: AtomicBool,
    /// Orientación de la ventana. Se recuerda en `prefs`.
    orientation: Mutex<Orientation>,
    /// `window.json`, donde se guardan las preferencias de la ventana.
    pub(crate) prefs: PathBuf,
}

impl MenuState {
    pub fn new(protected: bool, on_top: bool, orientation: Orientation, prefs: PathBuf) -> Self {
        Self {
            choices: Mutex::default(),
            protected: AtomicBool::new(protected),
            on_top: AtomicBool::new(on_top),
            orientation: Mutex::new(orientation),
            prefs,
        }
    }

    /// Si «Ocultar al compartir pantalla» está activado.
    pub fn protected(&self) -> bool {
        self.protected.load(Ordering::Relaxed)
    }

    pub fn orientation(&self) -> Orientation {
        *self.orientation.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_orientation(&self, orientation: Orientation) {
        *self.orientation.lock().unwrap_or_else(|e| e.into_inner()) = orientation;
    }
}

/// Petición de hacer recursiva una tarea, para `recurrence-requested`.
#[derive(Serialize, Clone)]
struct RepeatRequest {
    id: i64,
    frequency: &'static str,
}

#[derive(Serialize, Clone)]
struct Selected {
    kind: &'static str,
    key: String,
}

#[tauri::command]
pub fn set_appearance_menu(state: State<MenuState>, choices: Choices) {
    *state.choices.lock().unwrap_or_else(|e| e.into_inner()) = choices;
}

#[cfg(windows)]
pub fn install(window: &WebviewWindow) -> tauri::Result<()> {
    use tauri::Manager;
    let app = window.app_handle().clone();
    window.with_webview(move |webview| {
        if let Err(e) = win::attach(&webview.controller(), &webview.environment(), app) {
            eprintln!("No se pudo ampliar el menú contextual: {e}");
        }
    })
}

#[cfg(not(windows))]
pub fn install(_window: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

#[cfg(windows)]
mod win {
    use tauri::{AppHandle, Emitter, Manager};
    use webview2_com::{
        ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
        ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    };
    use windows::Win32::System::Com::IStream;
    use windows_core::{HSTRING, Interface, PCWSTR, Result};

    use super::{MenuState, Orientation, Ordering, RepeatRequest, Selected};
    use crate::i18n::I18n;

    pub fn attach(
        controller: &ICoreWebView2Controller,
        environment: &ICoreWebView2Environment,
        app: AppHandle,
    ) -> Result<()> {
        // SAFETY: llamadas COM sobre objetos vivos de WebView2, en el hilo de la interfaz.
        unsafe {
            let webview: ICoreWebView2_11 = controller.CoreWebView2()?.cast()?;
            let env: ICoreWebView2Environment9 = environment.cast()?;
            let handler = ContextMenuRequestedEventHandler::create(Box::new(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
                // El evento `contextmenu` de la página ya ha llegado; se le pregunta sobre qué
                // tarea o día se abrió y el menú espera a la respuesta.
                let deferral = args.GetDeferral()?;
                let (env, app) = (env.clone(), app.clone());
                let done = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
                    let target = result
                        .ok()
                        .and_then(|()| serde_json::from_str::<Target>(&json).ok())
                        .unwrap_or_default();
                    if let Err(e) = build(&env, &app, &args, target) {
                        eprintln!("No se pudo ampliar el menú contextual: {e}");
                    }
                    deferral.Complete()
                }));
                let script = HSTRING::from("[window.__contextTask ?? null, window.__contextDay ?? null, window.__contextClock ?? null, window.__contextWeekStart ?? null, window.__contextRecurrence ?? null, window.__contextPlanned ?? null, window.__contextTimer ?? null]");
                sender.ExecuteScript(PCWSTR(script.as_ptr()), &done)
            }));
            let mut token = 0;
            webview.add_ContextMenuRequested(&handler, &mut token)
        }
    }

    /// Lo que hay bajo el menú, según la página: tarea, día importable, formato del reloj,
    /// primer día de la semana del calendario, frecuencia de la tarea (vacía si no se repite),
    /// regla de la tarea prevista y si la tarea tiene un temporizador que reiniciar.
    type Target =
        (Option<i64>, Option<String>, Option<String>, Option<String>, Option<String>, Option<i64>, Option<bool>);

    /// Añade las opciones propias al menú que WebView2 va a mostrar.
    unsafe fn build(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
        (task, day, clock, week_start, recurrence, planned, timer): Target,
    ) -> Result<()> {
        unsafe {
            let state = app.state::<MenuState>();
            let i18n = app.state::<I18n>();
            let t = |key: &str| i18n.t(key);
            let choices = state.choices.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let items = args.MenuItems()?;
            // Opciones del elemento bajo el menú, al principio. Un día del calendario puede
            // ofrecer a la vez «Importar tareas incompletas» y «Primer día de la semana».
            let mut first = Vec::new();
            if let Some(id) = task {
                first.push(command(env, app, &t("menu.newSubtask"), "subtask-requested", id)?);
                if recurrence.is_some_and(|r| !r.is_empty()) {
                    first.push(command(env, app, &t("menu.stopRepeating"), "recurrence-cancel-requested", id)?);
                } else {
                    first.push(repeat(env, app, &i18n, id)?);
                }
                if timer == Some(true) {
                    first.push(command(env, app, &t("menu.resetTimer"), "timer-reset-requested", id)?);
                }
            }
            if let Some(rule) = planned {
                first.push(command(env, app, &t("menu.stopRepeating"), "planned-cancel-requested", rule)?);
            }
            if let Some(date) = day {
                first.push(command(env, app, &t("menu.importPending"), "import-requested", date)?);
            }
            if let Some(format) = clock {
                first.push(choice(
                    env,
                    app,
                    &i18n,
                    "menu.clockFormat",
                    &[("24h", "menu.clock24"), ("12h", "menu.clock12")],
                    &format,
                    "clock-format-selected",
                )?);
            }
            if let Some(setting) = week_start {
                first.push(choice(
                    env,
                    app,
                    &i18n,
                    "menu.weekStart",
                    &[
                        ("auto", "menu.weekStartAuto"),
                        ("monday", "menu.weekStartMonday"),
                        ("sunday", "menu.weekStartSunday"),
                    ],
                    &setting,
                    "week-start-selected",
                )?);
            }
            if !first.is_empty() {
                let mut count = 0;
                items.Count(&mut count)?;
                if count > 0 {
                    let separator = item(env, "", COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR)?;
                    items.InsertValueAtIndex(0, &separator)?;
                }
                for (i, entry) in first.iter().enumerate() {
                    items.InsertValueAtIndex(i as u32, entry)?;
                }
            }
            let mut count = 0;
            items.Count(&mut count)?;
            let separator = || item(env, "", COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR);
            let mut added = vec![separator()?, open_config(env, app, &t("menu.openConfig"))?];
            let (languages, current) = i18n.languages();
            if !languages.is_empty() {
                added.push(language(env, app, &t("menu.language"), &languages, &current)?);
            }
            added.push(separator()?);
            if !choices.themes.is_empty() {
                added.push(submenu(env, app, &t("menu.theme"), "theme", &choices.themes, &choices.theme)?);
            }
            if !choices.styles.is_empty() {
                added.push(submenu(env, app, &t("menu.style"), "style", &choices.styles, &choices.style)?);
                added.push(submenu(env, app, &t("menu.palette"), "palette", &choices.palettes, &choices.palette)?);
            }
            added.push(orientation(env, app, &i18n, state.orientation())?);
            added.push(always_on_top(env, app, &t("menu.alwaysOnTop"), state.on_top.load(Ordering::Relaxed))?);
            added.push(protection(env, app, &t("menu.hideOnShare"), state.protected.load(Ordering::Relaxed))?);
            for (i, entry) in added.iter().enumerate() {
                items.InsertValueAtIndex(count + i as u32, entry)?;
            }
            Ok(())
        }
    }

    /// Opción que, al elegirla, emite `event` a la interfaz con `payload`.
    unsafe fn command<T: serde::Serialize + Clone + 'static>(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
        event: &'static str,
        payload: T,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let option = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
            let app = app.clone();
            let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                if let Err(e) = app.emit(event, payload.clone()) {
                    eprintln!("{e}");
                }
                Ok(())
            }));
            let mut token = 0;
            option.add_CustomItemSelected(&handler, &mut token)?;
            Ok(option)
        }
    }

    /// Submenú «Repetir»: cada día, cada semana o cada mes. Emite `recurrence-requested`.
    unsafe fn repeat(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        i18n: &I18n,
        id: i64,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let menu = item(env, &i18n.t("menu.repeat"), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU)?;
            let children = menu.Children()?;
            let options = [("daily", "menu.repeatDaily"), ("weekly", "menu.repeatWeekly"), ("monthly", "menu.repeatMonthly")];
            for (i, (frequency, label)) in options.into_iter().enumerate() {
                let request = RepeatRequest { id, frequency };
                let option = command(env, app, &i18n.t(label), "recurrence-requested", request)?;
                children.InsertValueAtIndex(i as u32, &option)?;
            }
            Ok(menu)
        }
    }

    /// Submenú de opciones excluyentes («Formato de hora», «Primer día de la semana»): pares
    /// (clave, clave del texto). `current` es la clave elegida, y al elegir otra se emite `event` con ella.
    unsafe fn choice(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        i18n: &I18n,
        label: &str,
        options: &[(&'static str, &str)],
        current: &str,
        event: &'static str,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let menu = item(env, &i18n.t(label), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU)?;
            let children = menu.Children()?;
            for (i, &(key, label)) in options.iter().enumerate() {
                let option = item(env, &i18n.t(label), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO)?;
                option.SetIsChecked(key == current)?;
                let app = app.clone();
                let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    if let Err(e) = app.emit(event, key) {
                        eprintln!("{e}");
                    }
                    Ok(())
                }));
                let mut token = 0;
                option.add_CustomItemSelected(&handler, &mut token)?;
                children.InsertValueAtIndex(i as u32, &option)?;
            }
            Ok(menu)
        }
    }

    /// Abre la carpeta de configuración en el explorador.
    unsafe fn open_config(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let option = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
            let app = app.clone();
            let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                crate::config::open(&app);
                Ok(())
            }));
            let mut token = 0;
            option.add_CustomItemSelected(&handler, &mut token)?;
            Ok(option)
        }
    }

    unsafe fn item(
        env: &ICoreWebView2Environment9,
        label: &str,
        kind: COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        let label = HSTRING::from(label);
        unsafe { env.CreateContextMenuItem(PCWSTR(label.as_ptr()), None::<&IStream>, kind) }
    }

    /// Submenú «Orientación»: vertical u horizontal.
    unsafe fn orientation(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        i18n: &I18n,
        current: Orientation,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let menu = item(env, &i18n.t("menu.orientation"), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU)?;
            let children = menu.Children()?;
            let options = [(Orientation::Vertical, "menu.vertical"), (Orientation::Horizontal, "menu.horizontal")];
            for (i, (value, label)) in options.into_iter().enumerate() {
                let option = item(env, &i18n.t(label), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO)?;
                option.SetIsChecked(value == current)?;
                let app = app.clone();
                let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    let Some(window) = app.get_webview_window("main") else { return Ok(()) };
                    crate::orientation::change(&window, &app.state::<MenuState>(), value);
                    Ok(())
                }));
                let mut token = 0;
                option.add_CustomItemSelected(&handler, &mut token)?;
                children.InsertValueAtIndex(i as u32, &option)?;
            }
            Ok(menu)
        }
    }

    /// Casilla que alterna si la ventana está siempre por encima de las demás.
    unsafe fn always_on_top(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
        on_top: bool,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let option = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX)?;
            option.SetIsChecked(on_top)?;
            let app = app.clone();
            let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                let Some(window) = app.get_webview_window("main") else { return Ok(()) };
                let state = app.state::<MenuState>();
                let next = !state.on_top.load(Ordering::Relaxed);
                if let Err(e) = window.set_always_on_top(next) {
                    eprintln!("No se pudo cambiar «Siempre en primer plano»: {e}");
                    return Ok(());
                }
                state.on_top.store(next, Ordering::Relaxed);
                let saved = crate::window_prefs::update(&state.prefs, |p| p.always_on_top = Some(next));
                if let Err(e) = saved {
                    eprintln!("No se pudo guardar «Siempre en primer plano»: {e}");
                }
                Ok(())
            }));
            let mut token = 0;
            option.add_CustomItemSelected(&handler, &mut token)?;
            Ok(option)
        }
    }

    /// Casilla que alterna si la ventana aparece al compartir pantalla.
    unsafe fn protection(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
        protected: bool,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let option = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX)?;
            option.SetIsChecked(protected)?;
            let app = app.clone();
            let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                let Some(window) = app.get_webview_window("main") else { return Ok(()) };
                let state = app.state::<MenuState>();
                let next = !state.protected.load(Ordering::Relaxed);
                if let Err(e) = window.set_content_protected(next) {
                    eprintln!("No se pudo cambiar la protección de pantalla: {e}");
                    return Ok(());
                }
                state.protected.store(next, Ordering::Relaxed);
                let saved =
                    crate::window_prefs::update(&state.prefs, |p| p.content_protected = Some(next));
                if let Err(e) = saved {
                    eprintln!("No se pudo guardar la protección de pantalla: {e}");
                }
                Ok(())
            }));
            let mut token = 0;
            option.add_CustomItemSelected(&handler, &mut token)?;
            Ok(option)
        }
    }

    /// Submenú «Idioma»: los archivos de `config/lang`, cada uno con su nombre.
    unsafe fn language(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
        languages: &[crate::i18n::Language],
        current: &str,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let menu = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU)?;
            let children = menu.Children()?;
            for (i, lang) in languages.iter().enumerate() {
                let option = item(env, &lang.name, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO)?;
                option.SetIsChecked(lang.code == current)?;
                let (app, code) = (app.clone(), lang.code.clone());
                let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    crate::i18n::choose(&app, &code);
                    Ok(())
                }));
                let mut token = 0;
                option.add_CustomItemSelected(&handler, &mut token)?;
                children.InsertValueAtIndex(i as u32, &option)?;
            }
            Ok(menu)
        }
    }

    unsafe fn submenu(
        env: &ICoreWebView2Environment9,
        app: &AppHandle,
        label: &str,
        kind: &'static str,
        options: &[(String, String)],
        current: &str,
    ) -> Result<ICoreWebView2ContextMenuItem> {
        unsafe {
            let menu = item(env, label, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU)?;
            let children = menu.Children()?;
            for (i, (key, text)) in options.iter().enumerate() {
                let option = item(env, text, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO)?;
                option.SetIsChecked(key == current)?;
                let (app, key) = (app.clone(), key.clone());
                let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    let selected = Selected { kind, key: key.clone() };
                    if let Err(e) = app.emit("appearance-selected", selected) {
                        eprintln!("{e}");
                    }
                    Ok(())
                }));
                let mut token = 0;
                option.add_CustomItemSelected(&handler, &mut token)?;
                children.InsertValueAtIndex(i as u32, &option)?;
            }
            Ok(menu)
        }
    }
}
