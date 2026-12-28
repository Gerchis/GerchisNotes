import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { elapsedSince } from "./taskTimer";

// Si la ventana está a la vista. Se escucha desde el arranque, y no desde el componente, porque
// un temporizador puede empezar (desde la CLI) con la ventana ya oculta.
let shown = true;
const listeners = new Set<() => void>();
function setShown(next: boolean) {
  if (shown === next) return;
  shown = next;
  listeners.forEach((listener) => listener());
}
listen("window-hidden", () => setShown(false)).catch(console.error);
window.addEventListener("focus", () => setShown(true));
document.addEventListener("visibilitychange", () => setShown(!document.hidden));

/**
 * Segundos transcurridos desde `runningSince`; `null` sin él. Vuelve a pintar cada segundo solo
 * al componente que lo usa, y nada con la ventana oculta.
 */
export function useElapsed(runningSince: string | undefined) {
  const [, repaint] = useState(0);
  useEffect(() => {
    if (runningSince === undefined) return;
    const since = Date.parse(runningSince);
    let timer = 0;
    // Justo después del cambio de segundo, para no saltarse ninguno.
    const wait = () => {
      timer = window.setTimeout(tick, 1000 - ((Date.now() - since) % 1000) + 10);
    };
    const tick = () => {
      repaint((n) => n + 1);
      wait();
    };
    const onShown = () => {
      window.clearTimeout(timer);
      if (shown) tick();
    };
    if (shown) wait();
    listeners.add(onShown);
    return () => {
      window.clearTimeout(timer);
      listeners.delete(onShown);
    };
  }, [runningSince]);
  return runningSince === undefined ? null : elapsedSince(runningSince, Date.now());
}
