//! Planificador de los temporizadores y de las horas de las tareas (`docs/etiquetas.md`,
//! «Planificador en Rust»): una cuenta atrás tiene que llegar a cero, y un aviso salir, a su hora
//! aunque la ventana esté oculta, y WebView2 ralentiza los temporizadores de una ventana oculta.
//! La interfaz solo pinta la cuenta.
//!
//! Un hilo duerme hasta el próximo cero o la próxima hora de hoy, pero como mucho `CHECK`
//! seguido, para ver una suspensión del equipo o un cambio de hora. Si no hay nada programado,
//! espera sin límite y no gasta nada. `Ops` lo despierta tras cada cambio de tareas y al empezar
//! el día.
//!
//! Lo que ocurre al llegar a cero está en `Ops::expire_timers`, y a la hora de una tarea, en
//! `Ops::due_tasks`.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Manager};

use crate::{
    hooks,
    i18n::I18n,
    ops::{Ops, Source, Store},
    tasks,
};

const CHECK: Duration = Duration::from_secs(60);

/// Para despertar al planificador.
pub struct Reminders(Sender<()>);

impl Reminders {
    pub fn wake(&self) {
        // Solo falla si el hilo ha terminado, al cerrar la aplicación.
        let _ = self.0.send(());
    }
}

/// Trata lo que venciera con la aplicación cerrada y vigila lo que venga.
pub fn start(app: &AppHandle) {
    let (wake, woken) = mpsc::channel();
    app.manage(Reminders(wake));
    let app = app.clone();
    let spawned = thread::Builder::new().name("reminders".into()).spawn(move || {
        // El último fallo, para no apuntar el mismo cada minuto.
        let mut failed = String::new();
        // La próxima hora de una tarea, según la última pasada.
        let mut due = Some(i64::MIN);
        watch(&woken, tasks::now_ms, || {
            let (store, i18n) = (app.state::<Store>(), app.state::<I18n>());
            let (ops, now) = (Ops::new(&store, &i18n, &app, Source::System), tasks::now_ms());
            match ops.expire_timers(now).and_then(|zero| Ok((zero, ops.due_tasks(now, due)?))) {
                Ok((zero, next)) => {
                    failed.clear();
                    due = next;
                    zero.into_iter().chain(next).min()
                }
                Err(e) => {
                    if e.message != failed
                        && let Ok(dir) = crate::config::dir(&app)
                    {
                        hooks::log(&dir, &i18n.tr("timer.error", &[("error", &e.message)]));
                    }
                    failed = e.message;
                    // Se vuelve a intentar en `CHECK`.
                    Some(i64::MAX)
                }
            }
        });
    });
    if let Err(e) = spawned {
        eprintln!("{e}");
    }
}

/// Llama a `pass`, que devuelve cuándo toca lo próximo (en ms desde epoch, `None` si no hay
/// nada), cada vez que llega ese momento o que lo despiertan. Termina cuando nadie puede hacerlo.
fn watch(woken: &Receiver<()>, now: impl Fn() -> i64, mut pass: impl FnMut() -> Option<i64>) {
    loop {
        let end = match pass() {
            None => woken.recv().is_err(),
            Some(next) => woken.recv_timeout(until(next, now())) == Err(RecvTimeoutError::Disconnected),
        };
        if end {
            return;
        }
        // Varios avisos seguidos valen por uno: la pasada lo mira todo.
        while woken.try_recv().is_ok() {}
    }
}

/// Lo que falta para `next`, como mucho `CHECK`.
fn until(next: i64, now: i64) -> Duration {
    Duration::from_millis(next.saturating_sub(now).max(0).unsigned_abs()).min(CHECK)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn sleeps_until_the_next_one() {
        assert_eq!(until(10_500, 10_000), Duration::from_millis(500));
        assert_eq!(until(10_000, 10_500), Duration::ZERO);
        assert_eq!(until(10_000_000, 0), CHECK);
        assert_eq!(until(i64::MAX, -1), CHECK);
    }

    /// Pasa al arrancar, a la hora que toca y al despertarlo; sin nada pendiente, espera.
    #[test]
    fn passes_when_due_or_woken() {
        let (wake, woken) = mpsc::channel();
        let (passed, passes) = mpsc::channel();
        let clock = Instant::now();
        let thread = thread::spawn(move || {
            let mut next = vec![None, Some(200)];
            watch(&woken, move || clock.elapsed().as_millis() as i64, move || {
                passed.send(clock.elapsed()).unwrap();
                next.pop().flatten()
            });
        });
        let wait = Duration::from_secs(10);
        assert!(passes.recv_timeout(wait).is_ok());
        assert!(passes.recv_timeout(wait).unwrap() >= Duration::from_millis(199));
        assert_eq!(passes.recv_timeout(Duration::from_millis(300)), Err(RecvTimeoutError::Timeout));
        wake.send(()).unwrap();
        assert!(passes.recv_timeout(wait).is_ok());
        drop(wake);
        thread.join().unwrap();
    }
}
