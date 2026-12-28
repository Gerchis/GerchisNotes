//! El cambio de día, en Rust: así ocurre aunque la ventana esté oculta o solo se use la API.
//!
//! Al arrancar y a medianoche local se crean las copias de las tareas recursivas que tocan y,
//! la primera vez que la aplicación ve el día, se emite `day.started` (`Ops::start_day`). A
//! medianoche, antes, salen los `note.saved` que esperaban, y después se avisa a la interfaz
//! con `today-changed { date }`.
//!
//! El hilo duerme hasta la medianoche, pero como mucho `CHECK` seguido: si el equipo se
//! suspende o cambia la hora, el día nuevo se ve al despertar.

use std::{thread, time::Duration};

use chrono::{DateTime, Days, Local, NaiveTime, TimeZone};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    hooks::{self, Hooks},
    i18n::I18n,
    ops::{self, Ops, Source, Store},
};

const CHECK: Duration = Duration::from_secs(60);

#[derive(Serialize, Clone)]
struct TodayChanged {
    date: String,
}

/// Empieza el día de hoy y vigila el cambio de día.
pub fn start(app: &AppHandle) {
    begin(app);
    let app = app.clone();
    let spawned = thread::Builder::new().name("day".into()).spawn(move || {
        let mut current = ops::today();
        loop {
            thread::sleep(until_midnight(Local::now()).min(CHECK));
            let today = ops::today();
            if today == current {
                continue;
            }
            current = today;
            if let Some(hooks) = app.try_state::<Hooks>() {
                hooks.settle();
            }
            begin(&app);
            if let Err(e) = app.emit("today-changed", TodayChanged { date: today.to_string() }) {
                eprintln!("{e}");
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("{e}");
    }
}

/// Copias recursivas de hoy y `day.started`. Un fallo se apunta en `hooks.log`: la consola
/// no la ve nadie.
fn begin(app: &AppHandle) {
    let store = app.state::<Store>();
    let i18n = app.state::<I18n>();
    if let Err(e) = Ops::new(&store, &i18n, app, Source::System).start_day()
        && let Ok(dir) = crate::config::dir(app)
    {
        hooks::log(&dir, &i18n.tr("day.error", &[("error", &e.message)]));
    }
}

/// Lo que falta para la próxima medianoche local, más un segundo para caer ya en el día nuevo.
fn until_midnight(now: DateTime<Local>) -> Duration {
    let tomorrow = now.date_naive() + Days::new(1);
    let midnight = Local
        .from_local_datetime(&tomorrow.and_time(NaiveTime::MIN))
        // Si el cambio de hora se salta la medianoche, se mira enseguida.
        .earliest()
        .unwrap_or(now);
    (midnight - now).to_std().unwrap_or_default() + Duration::from_secs(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeps_until_midnight() {
        let now = Local.with_ymd_and_hms(2026, 12, 22, 23, 59, 0).earliest().unwrap();
        assert_eq!(until_midnight(now), Duration::from_secs(61));
        let now = Local.with_ymd_and_hms(2026, 12, 22, 0, 0, 0).earliest().unwrap();
        assert_eq!(until_midnight(now), Duration::from_secs(24 * 3600 + 1));
    }
}
