import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/**
 * Atajos de la aplicación, configurables en `[shortcuts]` de `config.ini`. Rust da las
 * combinaciones (`get_shortcuts`) y avisa de los globales con el evento `shortcut`
 * (ver `src-tauri/src/shortcuts.rs`).
 */
export type ShortcutAction =
  | "go_today"
  | "prev_day"
  | "next_day"
  | "focus_tasks"
  | "focus_note"
  | "quick_task"
  | "quick_note";

export interface Combo {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  /** `KeyboardEvent.code`: la tecla física, igual con cualquier distribución del teclado. */
  code: string;
}

const MODIFIERS: Record<string, "ctrl" | "alt" | "shift" | "meta"> = {
  ctrl: "ctrl",
  control: "ctrl",
  cmdorctrl: "ctrl",
  commandorcontrol: "ctrl",
  alt: "alt",
  option: "alt",
  shift: "shift",
  win: "meta",
  super: "meta",
  meta: "meta",
  cmd: "meta",
  command: "meta",
};

const KEYS: Record<string, string> = {
  left: "ArrowLeft",
  right: "ArrowRight",
  up: "ArrowUp",
  down: "ArrowDown",
  arrowleft: "ArrowLeft",
  arrowright: "ArrowRight",
  arrowup: "ArrowUp",
  arrowdown: "ArrowDown",
  home: "Home",
  end: "End",
  pageup: "PageUp",
  pgup: "PageUp",
  pagedown: "PageDown",
  pgdn: "PageDown",
  space: "Space",
  enter: "Enter",
  return: "Enter",
  tab: "Tab",
  esc: "Escape",
  escape: "Escape",
  insert: "Insert",
  ins: "Insert",
  delete: "Delete",
  del: "Delete",
  backspace: "Backspace",
};

function keyCode(key: string): string | null {
  const k = key.toLowerCase();
  if (/^[a-z]$/.test(k)) return `Key${k.toUpperCase()}`;
  if (/^key[a-z]$/.test(k)) return `Key${k[3].toUpperCase()}`;
  if (/^\d$/.test(k)) return `Digit${k}`;
  if (/^digit\d$/.test(k)) return `Digit${k[5]}`;
  if (/^f([1-9]|1\d|2[0-4])$/.test(k)) return k.toUpperCase();
  return KEYS[k] ?? null;
}

/** `Ctrl+Alt+Left` → combinación, o `null` si no se entiende. Sin distinguir mayúsculas. */
export function parseCombo(text: string): Combo | null {
  const parts = text.split("+").map((p) => p.trim());
  const key = parts.pop();
  if (!key) return null;
  const combo: Combo = { ctrl: false, alt: false, shift: false, meta: false, code: "" };
  for (const part of parts) {
    const modifier = MODIFIERS[part.toLowerCase()];
    if (!modifier || combo[modifier]) return null;
    combo[modifier] = true;
  }
  const code = keyCode(key);
  if (!code) return null;
  combo.code = code;
  return combo;
}

type KeyLike = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

export const matches = (combo: Combo, e: KeyLike) =>
  e.code === combo.code &&
  e.ctrlKey === combo.ctrl &&
  e.altKey === combo.alt &&
  e.shiftKey === combo.shift &&
  e.metaKey === combo.meta;

/** Combinaciones válidas de cada acción. Las mal escritas o repetidas se avisan y se saltan. */
export function parseShortcuts(config: Record<string, string>): [Combo, ShortcutAction][] {
  const bindings: [Combo, ShortcutAction][] = [];
  for (const [action, text] of Object.entries(config)) {
    const combo = parseCombo(text);
    if (!combo) {
      console.error(`config.ini: shortcut ${action} = ${text} is not valid`);
      continue;
    }
    const taken = bindings.find(([c]) => sameCombo(c, combo));
    if (taken) {
      console.error(`config.ini: ${text} is already used by ${taken[1]}; ${action} skipped`);
      continue;
    }
    bindings.push([combo, action as ShortcutAction]);
  }
  return bindings;
}

const sameCombo = (a: Combo, b: Combo) =>
  a.code === b.code && a.ctrl === b.ctrl && a.alt === b.alt && a.shift === b.shift && a.meta === b.meta;

/**
 * Ejecuta la acción de cada atajo. Se escucha antes que nadie (fase de captura), así que
 * los atajos configurados ganan a los del editor de la nota. `handlers` puede cambiar en
 * cada render: siempre se usa el último.
 */
export function useShortcuts(handlers: Record<ShortcutAction, () => void>) {
  const latest = useRef(handlers);
  latest.current = handlers;

  useEffect(() => {
    let bindings: [Combo, ShortcutAction][] = [];
    let cancelled = false;
    invoke<Record<string, string>>("get_shortcuts").then((config) => {
      if (!cancelled) bindings = parseShortcuts(config);
    }, console.error);

    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      const binding = bindings.find(([combo]) => matches(combo, e));
      if (!binding) return;
      e.preventDefault();
      e.stopPropagation();
      latest.current[binding[1]]();
    };
    window.addEventListener("keydown", onKey, true);
    // Los globales los registra Rust y llegan con la ventana ya a la vista.
    const unlisten = listen<ShortcutAction>("shortcut", (e) => latest.current[e.payload]?.());
    return () => {
      cancelled = true;
      window.removeEventListener("keydown", onKey, true);
      void unlisten.then((off) => off());
    };
  }, []);
}
