import { useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { t } from "./i18n";

const KEY = "theme";

export type Theme = "system" | "light" | "dark";

/** Temas que se pueden elegir en el menú contextual. */
const THEMES: readonly string[] = ["system", "light", "dark"] satisfies Theme[];

/** Pares (clave, nombre en el idioma actual) para el menú contextual. */
export const themeChoices = () => THEMES.map((key) => [key, t(`theme.${key}`)]);

export const isTheme = (value: unknown): value is Theme =>
  typeof value === "string" && THEMES.includes(value);

export function loadTheme(): Theme {
  try {
    const stored = localStorage.getItem(KEY);
    if (isTheme(stored)) return stored;
  } catch (e) {
    console.error(e);
  }
  return "system";
}

/** Aplica el tema solo a esta ventana: los colores de la página y el acrílico y la barra de título. */
export function applyTheme(theme: Theme) {
  document.documentElement.style.colorScheme = theme === "system" ? "light dark" : theme;
  getCurrentWindow()
    .setTheme(theme === "system" ? null : theme)
    .catch(console.error);
}

/**
 * Tema elegido en la aplicación, independiente del sistema. Se elige en el submenú «Tema»
 * del menú contextual (`src/lib/contextMenu.ts`) y se recuerda entre sesiones.
 */
export function useTheme() {
  const [theme, setTheme] = useState(loadTheme);
  const change = (next: Theme) => {
    setTheme(next);
    applyTheme(next);
    try {
      localStorage.setItem(KEY, next);
    } catch (e) {
      console.error(e);
    }
  };
  return [theme, change] as const;
}
