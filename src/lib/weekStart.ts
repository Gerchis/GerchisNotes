import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { localeWeekStart, type WeekStart } from "./dates.ts";

const KEY = "weekStart";

/** «Según el idioma», lunes o domingo. */
export type WeekStartSetting = "auto" | "monday" | "sunday";

/** Claves que manda el submenú «Primer día de la semana» (`src-tauri/src/context_menu.rs`). */
const SETTINGS: readonly string[] = ["auto", "monday", "sunday"] satisfies WeekStartSetting[];

export const isWeekStartSetting = (value: unknown): value is WeekStartSetting =>
  typeof value === "string" && SETTINGS.includes(value);

/** El día en que empieza la semana; «auto» depende del idioma actual. */
export function resolveWeekStart(setting: WeekStartSetting): WeekStart {
  if (setting === "monday") return 1;
  if (setting === "sunday") return 7;
  return localeWeekStart();
}

function loadSetting(): WeekStartSetting {
  try {
    const stored = localStorage.getItem(KEY);
    if (isWeekStartSetting(stored)) return stored;
  } catch (e) {
    console.error(e);
  }
  return "auto";
}

/**
 * Primer día de la semana elegido, que se recuerda entre sesiones; por defecto, el del idioma.
 * Se cambia desde el menú contextual del calendario (`src/lib/contextMenu.ts`), que emite
 * `week-start-selected`. `weekStart` se calcula en cada render: con «auto», cambia con el
 * idioma, y la aplicación se vuelve a pintar al cambiarlo.
 */
export function useWeekStart() {
  const [setting, setSetting] = useState(loadSetting);

  useEffect(() => {
    const off = listen<string>("week-start-selected", ({ payload }) => {
      if (!isWeekStartSetting(payload)) return;
      setSetting(payload);
      try {
        localStorage.setItem(KEY, payload);
      } catch (e) {
        console.error(e);
      }
    });
    return () => void off.then((f) => f());
  }, []);

  return { setting, weekStart: resolveWeekStart(setting) };
}
