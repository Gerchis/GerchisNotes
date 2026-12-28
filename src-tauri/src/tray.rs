//! Bandeja del sistema: cerrar la ventana la oculta y solo «Salir» termina la aplicación.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use serde_json::json;

use crate::{
    hooks::{self, Hooks},
    i18n::I18n,
    ops::Source,
};

use tauri::{
    AppHandle, Emitter, Manager, Runtime, State, WebviewWindow, Window, WindowEvent, Wry,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// Se ha pedido salir y la interfaz aún no ha contestado.
#[derive(Default)]
pub struct QuitPending(AtomicBool);

/// Opciones del menú de la bandeja, para cambiar su texto con el idioma.
struct TrayMenu {
    open: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// Pone los textos del idioma actual en el menú de la bandeja.
pub fn relabel<R: Runtime>(app: &AppHandle<R>, i18n: &I18n) {
    let Some(menu) = app.try_state::<TrayMenu>() else { return };
    for (item, key) in [(&menu.open, "tray.open"), (&menu.quit, "tray.quit")] {
        if let Err(e) = item.set_text(i18n.t(key)) {
            eprintln!("{e}");
        }
    }
}

pub fn show(app: &AppHandle) {
    show_from(app, Source::Ui);
}

/// Muestra la ventana; `source` es quien lo pide (la interfaz o la API), para `window.shown`.
pub fn show_from(app: &AppHandle, source: Source) {
    if let Some(window) = app.get_webview_window("main") {
        let was_visible = window.is_visible().unwrap_or(false);
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        if !was_visible {
            hooks::emit(app, "window.shown", source, json!({}));
        }
    }
}

/// Como cerrar la ventana: la oculta y la interfaz guarda lo pendiente.
pub fn hide(window: &WebviewWindow) {
    hide_from(window, Source::Ui);
}

pub fn hide_from(window: &WebviewWindow, source: Source) {
    let was_visible = window.is_visible().unwrap_or(false);
    let _ = window.emit("window-hidden", ());
    let _ = window.hide();
    if was_visible {
        hooks::emit(window.app_handle(), "window.hidden", source, json!({}));
    }
}

/// Alterna la ventana desde la API. A diferencia del atajo, no mira el foco (lo tiene el
/// programa que llama): la oculta si está a la vista, visible y sin minimizar.
pub fn toggle_from(app: &AppHandle, source: Source) {
    let Some(window) = app.get_webview_window("main") else { return };
    if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) {
        hide_from(&window, source);
    } else {
        show_from(app, source);
    }
}

/// Qué pide `open-day` a la interfaz: ir a `date` y, si se indica, poner el cursor en
/// `focus` (`tasks` o `note`), como `quick_task` y `quick_note`.
#[derive(serde::Serialize, Clone)]
struct OpenDay<'a> {
    date: &'a str,
    focus: Option<&'a str>,
}

/// Muestra la ventana en `date` (`AAAA-MM-DD`) y pone el cursor en `focus`.
pub fn open_day(app: &AppHandle, date: &str, focus: Option<&str>, source: Source) {
    show_from(app, source);
    if let Some(window) = app.get_webview_window("main")
        && let Err(e) = window.emit("open-day", OpenDay { date, focus })
    {
        eprintln!("{e}");
    }
}

/// Sale de la aplicación. Antes, los hooks reciben `app.quitting` y tienen unos segundos para
/// terminar (`Hooks::quit`); se espera en otro hilo para no bloquear el de la ventana.
fn exit(app: &AppHandle) {
    let handle = app.clone();
    let spawned = thread::Builder::new().name("quit".into()).spawn(move || {
        if let Some(hooks) = handle.try_state::<Hooks>() {
            hooks.quit();
        }
        handle.exit(0);
    });
    if spawned.is_err() {
        app.exit(0);
    }
}

/// La interfaz guarda lo pendiente y responde con `quit` o `cancel_quit`.
fn request_quit(app: &AppHandle) {
    let unanswered = app.state::<QuitPending>().0.swap(true, Ordering::SeqCst);
    // Si la interfaz no contestó a la petición anterior está bloqueada: se sale igualmente.
    if unanswered || app.emit("quit-requested", ()).is_err() {
        exit(app);
    }
}

/// La interfaz ya ha guardado.
#[tauri::command]
pub fn quit(app: AppHandle) {
    exit(&app);
}

/// No se pudo guardar: se muestra la ventana con el aviso.
#[tauri::command]
pub fn cancel_quit(app: AppHandle, pending: State<QuitPending>) {
    pending.0.store(false, Ordering::SeqCst);
    show(&app);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        let was_visible = window.is_visible().unwrap_or(false);
        let _ = window.emit("window-hidden", ());
        let _ = window.hide();
        if was_visible {
            hooks::emit(window.app_handle(), "window.hidden", Source::Ui, json!({}));
        }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let i18n = app.state::<I18n>();
    let open = MenuItem::with_id(app, "open", i18n.t("tray.open"), true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", i18n.t("tray.quit"), true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &separator, &quit])?;
    app.manage(TrayMenu { open, quit });

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(crate::PRODUCT_NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show(app),
            "quit" => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
