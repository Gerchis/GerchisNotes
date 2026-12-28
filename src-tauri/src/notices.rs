//! Avisos de Windows de las etiquetas con `!` (`docs/etiquetas.md`, «Avisos»). Cuándo toca uno
//! lo decide `Ops` (`due_tasks` y `expire_timers`); aquí se escribe, se muestra y se atiende el
//! clic, que abre la ventana en el día de la tarea.
//!
//! **Privacidad.** La ventana está protegida de las capturas, pero un aviso no. Con «Ocultar al
//! compartir pantalla» activado, el aviso no lleva nada del texto de la tarea (`message`).

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::{context_menu::MenuState, i18n::I18n, ops::Source, tray};

/// Dato que lleva el aviso para el clic. No se ve en él.
const DATE: &str = "date";

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// Día de la tarea.
    pub date: String,
    /// Título de la tarea: su texto sin etiquetas. Puede estar vacío.
    pub title: String,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    /// La hora de la tarea, `HH:MM`: ahora, o dentro de poco con `!10m`.
    Time(String),
    /// Una cuenta atrás de tantos segundos ha llegado a cero.
    Zero(u32),
}

/// Título y segunda línea del aviso. Con `private`, solo la frase genérica: es el único sitio
/// que decide si el título de la tarea sale de la aplicación.
fn message(i18n: &I18n, notice: &Notice, private: bool) -> (String, Option<String>) {
    let reason = match &notice.reason {
        Reason::Time(time) => i18n.tr("notice.time", &[("time", time)]),
        Reason::Zero(duration) => i18n.tr("notice.timer", &[("duration", &duration_text(*duration))]),
    };
    if private || notice.title.is_empty() {
        (reason, None)
    } else {
        (notice.title.clone(), Some(reason))
    }
}

/// «1 h 30 min»: con los símbolos de las unidades, que no dependen del idioma.
fn duration_text(seconds: u32) -> String {
    [(seconds / 3600, "h"), (seconds / 60 % 60, "min"), (seconds % 60, "s")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}\u{a0}{unit}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn show(app: &AppHandle, notice: &Notice) {
    // Se mira en el momento de avisar. Si no se sabe, como si estuviera activado.
    let private = app.try_state::<MenuState>().is_none_or(|menu| menu.protected());
    let (title, body) = message(&app.state::<I18n>(), notice, private);
    // Sin `sound`, el complemento lo muestra en silencio.
    let mut builder = app.notification().builder().title(title).sound("Default").extra(DATE, &notice.date);
    if let Some(body) = body {
        builder = builder.body(body);
    }
    if let Err(e) = builder.show() {
        eprintln!("{e}");
    }
}

/// Pulsar un aviso muestra la ventana en el día de la tarea. Windows solo lo comunica mientras
/// el aviso está en pantalla, no desde el centro de notificaciones.
pub fn listen(app: &AppHandle) -> tauri_plugin_notification::Result<()> {
    let handle = app.clone();
    app.notification().on_action(move |action| {
        let date = action.notification().and_then(|n| n.extra().get(DATE)).and_then(|d| d.as_str());
        match date {
            Some(date) => tray::open_day(&handle, date, None, Source::Ui),
            None => tray::show(&handle),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i18n(lang: &str) -> (tempfile::TempDir, I18n) {
        let dir = tempfile::tempdir().unwrap();
        let i18n = I18n::new(dir.path(), dir.path().join("window.json"), Some(lang.into())).unwrap();
        (dir, i18n)
    }

    fn notice(title: &str, reason: Reason) -> Notice {
        Notice { date: "2026-12-23".into(), title: title.into(), reason }
    }

    /// Con «Ocultar al compartir pantalla», nada de la tarea sale en el aviso.
    #[test]
    fn private_notices_never_carry_the_task() {
        let secret = "Despido-de-Ana https://secreto.example/x";
        for lang in ["en", "es"] {
            let (_dir, i18n) = i18n(lang);
            for reason in [Reason::Time("15:00".into()), Reason::Zero(1800)] {
                let (title, body) = message(&i18n, &notice(secret, reason.clone()), true);
                assert_eq!(body, None);
                for word in ["Despido", "Ana", "secreto"] {
                    assert!(!title.contains(word), "{title}");
                }
                // El mismo que el de cualquier otra tarea.
                assert_eq!(title, message(&i18n, &notice("Otra", reason), true).0);
            }
        }
    }

    #[test]
    fn messages() {
        let (_dir, i18n) = i18n("es");
        let text = |title: &str, reason: Reason, private: bool| message(&i18n, &notice(title, reason), private);
        let time = || Reason::Time("15:00".into());
        assert_eq!(text("Reunión", time(), true), ("Tienes una tarea a las 15:00".into(), None));
        assert_eq!(text("Reunión", time(), false), ("Reunión".into(), Some("Tienes una tarea a las 15:00".into())));
        assert_eq!(
            text("Informe", Reason::Zero(1800), false),
            ("Informe".into(), Some("Ha terminado un temporizador de 30\u{a0}min".into()))
        );
        // Una tarea que es solo etiquetas no tiene título.
        assert_eq!(text("", time(), false), ("Tienes una tarea a las 15:00".into(), None));
    }

    #[test]
    fn durations() {
        assert_eq!(duration_text(45), "45\u{a0}s");
        assert_eq!(duration_text(5400), "1\u{a0}h 30\u{a0}min");
        assert_eq!(duration_text(3605), "1\u{a0}h 5\u{a0}s");
    }
}
