//! Atajos de teclado, configurables en la sección `[shortcuts]` de `config.ini`.
//!
//! Los globales los registra Windows y funcionan aunque la ventana esté oculta o en segundo
//! plano. Los de la aplicación solo con la ventana activa: los atiende la interfaz
//! (`src/lib/shortcuts.ts`), que recibe aquí las combinaciones con `get_shortcuts`.

use std::collections::BTreeMap;

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::{settings::FILE, tray};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scope {
    Global,
    App,
}

struct Action {
    /// Nombre en `config.ini` y en la interfaz.
    name: &'static str,
    scope: Scope,
    default: &'static str,
}

const ACTIONS: &[Action] = &[
    Action { name: "show_hide", scope: Scope::Global, default: "Ctrl+Alt+N" },
    Action { name: "quick_task", scope: Scope::Global, default: "Ctrl+Alt+T" },
    Action { name: "quick_note", scope: Scope::Global, default: "Ctrl+Alt+J" },
    Action { name: "go_today", scope: Scope::App, default: "Alt+Home" },
    Action { name: "prev_day", scope: Scope::App, default: "Alt+Left" },
    Action { name: "next_day", scope: Scope::App, default: "Alt+Right" },
    Action { name: "focus_tasks", scope: Scope::App, default: "Ctrl+1" },
    Action { name: "focus_note", scope: Scope::App, default: "Ctrl+2" },
];

/// Combinación de cada acción, con lo que el usuario haya cambiado sobre las de por defecto.
/// `none` desactiva la acción; los nombres desconocidos se avisan y se ignoran.
fn resolve(scope: Scope, custom: &BTreeMap<String, String>) -> Vec<(&'static str, String)> {
    for name in custom.keys() {
        if !ACTIONS.iter().any(|a| a.name == name) {
            eprintln!("{FILE}: unknown shortcut action {name}");
        }
    }
    ACTIONS
        .iter()
        .filter(|a| a.scope == scope)
        .map(|a| (a.name, custom.get(a.name).map_or(a.default, String::as_str).trim().to_string()))
        .filter(|(_, keys)| !keys.eq_ignore_ascii_case("none"))
        .collect()
}

/// Atajos de la aplicación, para la interfaz.
pub struct AppShortcuts(BTreeMap<&'static str, String>);

/// Atajos globales registrados y su acción.
struct GlobalShortcuts(Vec<(Shortcut, &'static str)>);

#[tauri::command]
pub fn get_shortcuts(shortcuts: State<AppShortcuts>) -> BTreeMap<&'static str, String> {
    shortcuts.0.clone()
}

/// Registra los atajos globales y guarda los de la aplicación. Un atajo mal escrito, o que
/// ya usa otro programa, se avisa y se salta: no impide arrancar.
pub fn setup(app: &AppHandle, custom: &BTreeMap<String, String>) -> tauri::Result<()> {
    app.manage(AppShortcuts(resolve(Scope::App, custom).into_iter().collect()));
    app.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, shortcut, event| {
                if event.state != ShortcutState::Pressed {
                    return;
                }
                let Some(registered) = app.try_state::<GlobalShortcuts>() else { return };
                if let Some((_, action)) = registered.0.iter().find(|(s, _)| s == shortcut) {
                    run(app, action);
                }
            })
            .build(),
    )?;
    let mut registered = Vec::new();
    for (action, keys) in resolve(Scope::Global, custom) {
        let shortcut = match keys.parse::<Shortcut>() {
            Ok(shortcut) => shortcut,
            Err(e) => {
                eprintln!("{FILE}: shortcut {action} = {keys}: {e}");
                continue;
            }
        };
        match app.global_shortcut().register(shortcut) {
            Ok(()) => registered.push((shortcut, action)),
            Err(e) => eprintln!("{FILE}: cannot use {keys} for {action}: {e}"),
        }
    }
    app.manage(GlobalShortcuts(registered));
    Ok(())
}

fn run(app: &AppHandle, action: &str) {
    let Some(window) = app.get_webview_window("main") else { return };
    if action == "show_hide" {
        let active = window.is_visible().unwrap_or(false)
            && !window.is_minimized().unwrap_or(false)
            && window.is_focused().unwrap_or(false);
        if active {
            tray::hide(&window);
        } else {
            tray::show(app);
        }
        return;
    }
    // `quick_task` y `quick_note`: la interfaz va a hoy y pone el cursor donde toca.
    tray::show(app);
    if let Err(e) = window.emit("shortcut", action) {
        eprintln!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn defaults_parse() {
        for action in ACTIONS.iter().filter(|a| a.scope == Scope::Global) {
            assert!(action.default.parse::<Shortcut>().is_ok(), "{}", action.default);
        }
    }

    #[test]
    fn custom_replaces_and_none_disables() {
        let app = resolve(Scope::App, &custom(&[("go_today", " Ctrl+T "), ("prev_day", "None"), ("nope", "X")]));
        assert!(app.contains(&("go_today", "Ctrl+T".to_string())));
        assert!(!app.iter().any(|(name, _)| *name == "prev_day"));
        assert!(app.contains(&("next_day", "Alt+Right".to_string())));
        assert!(!app.iter().any(|(name, _)| *name == "show_hide"));
        let global = resolve(Scope::Global, &BTreeMap::new());
        assert_eq!(global.len(), 3);
    }
}
