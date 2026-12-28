import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Orientation = "vertical" | "horizontal";

const currentOrientation = (): Orientation =>
  document.documentElement.dataset.orientation === "horizontal" ? "horizontal" : "vertical";

/** La orientación actual; el componente se vuelve a pintar cuando cambia. */
export function useOrientation(): Orientation {
  const [orientation, setOrientation] = useState(currentOrientation);
  useEffect(() => {
    const observer = new MutationObserver(() => setOrientation(currentOrientation()));
    observer.observe(document.documentElement, { attributeFilter: ["data-orientation"] });
    return () => observer.disconnect();
  }, []);
  return orientation;
}

/**
 * La orientación la elige y la recuerda Rust (`src-tauri/src/orientation.rs`), que también
 * da forma a la ventana. Aquí solo se refleja en `data-orientation` de `<html>`, del que
 * depende la disposición en `App.css`.
 */
export function applyOrientation(orientation: Orientation) {
  document.documentElement.dataset.orientation = orientation;
}

/** Aplica la orientación guardada; se llama antes del primer render para que no parpadee. */
export async function loadOrientation() {
  try {
    applyOrientation(await invoke<Orientation>("get_orientation"));
  } catch (e) {
    console.error(e);
    applyOrientation("vertical");
  }
}

/** Sigue los cambios que se hagan desde el menú contextual. */
export function watchOrientation() {
  const off = listen<Orientation>("orientation-changed", ({ payload }) => applyOrientation(payload));
  return () => void off.then((f) => f());
}
