//! Orientación de la ventana: vertical (la de `tauri.conf.json`) u horizontal.
//!
//! Se elige en el menú contextual y se recuerda en `window.json`. Al cambiarla, la ventana
//! intercambia ancho y alto, sin salirse de la pantalla, y se emite `orientation-changed`
//! para que la interfaz cambie su disposición (`data-orientation` en `<html>`).
//! Al arrancar, la interfaz la pide con `get_orientation` antes de pintarse.

use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

use crate::{context_menu::MenuState, window_prefs::Orientation};

#[tauri::command]
pub fn get_orientation(state: State<MenuState>) -> Orientation {
    state.orientation()
}

/// Da a la ventana la forma de `orientation`: si no la tiene, intercambia ancho y alto.
/// También ajusta el tamaño mínimo, para que calendario, tareas y nota quepan uno al lado del otro.
pub fn shape(window: &WebviewWindow, orientation: Orientation) -> tauri::Result<()> {
    resize(window, orientation)?;
    window.set_min_size(Some(min_size(window, orientation)))
}

/// El mínimo de `tauri.conf.json` en vertical; en horizontal, el triple de ancho (tres columnas).
fn min_size(window: &WebviewWindow, orientation: Orientation) -> LogicalSize<f64> {
    let config = window.app_handle().config();
    let main = config.app.windows.iter().find(|w| w.label == window.label());
    let (w, h) = main
        .map(|w| (w.min_width.unwrap_or(0.0), w.min_height.unwrap_or(0.0)))
        .unwrap_or_default();
    match orientation {
        Orientation::Vertical => LogicalSize::new(w, h),
        Orientation::Horizontal => LogicalSize::new(w * 3.0, h),
    }
}

fn resize(window: &WebviewWindow, orientation: Orientation) -> tauri::Result<()> {
    let scale = window.scale_factor()?;
    let inner = window.inner_size()?;
    let size: LogicalSize<f64> = inner.to_logical(scale);
    let wide = size.width > size.height;
    if wide == (orientation == Orientation::Horizontal) {
        return Ok(());
    }
    // El marco no cambia con el tamaño: se calcula el exterior nuevo antes de redimensionar.
    let outer = window.outer_size()?;
    let (frame_w, frame_h) = (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    window.set_size(LogicalSize::new(size.height, size.width))?;
    let (w, h) = (inner.height + frame_w, inner.width + frame_h);
    keep_on_screen(window, w, h)
}

/// Mueve la ventana lo justo para que, con el tamaño exterior `w`×`h`, quepa en el área
/// de trabajo de su pantalla.
fn keep_on_screen(window: &WebviewWindow, w: u32, h: u32) -> tauri::Result<()> {
    let Some(monitor) = window.current_monitor()? else { return Ok(()) };
    let area = monitor.work_area();
    let pos = window.outer_position()?;
    let fit = |pos: i32, len: u32, start: i32, avail: u32| {
        let end = start + avail as i32;
        if pos + len as i32 > end { (end - len as i32).max(start) } else { pos.max(start) }
    };
    let x = fit(pos.x, w, area.position.x, area.size.width);
    let y = fit(pos.y, h, area.position.y, area.size.height);
    if (x, y) != (pos.x, pos.y) {
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

/// Cambia la orientación desde el menú: forma de la ventana, preferencia guardada y aviso a la interfaz.
pub fn change(window: &WebviewWindow, state: &MenuState, next: Orientation) {
    if let Err(e) = shape(window, next) {
        eprintln!("No se pudo cambiar la orientación: {e}");
        return;
    }
    state.set_orientation(next);
    if let Err(e) = crate::window_prefs::update(&state.prefs, |p| p.orientation = Some(next)) {
        eprintln!("No se pudo guardar la orientación: {e}");
    }
    if let Err(e) = window.emit("orientation-changed", next) {
        eprintln!("{e}");
    }
}
