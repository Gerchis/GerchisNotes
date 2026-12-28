import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Appearance, Options } from "./appearance";
import { isTheme, themeChoices, type Theme } from "./theme";

declare global {
  interface Window {
    /** Tarea sobre la que se abrió el último menú contextual; la lee el menú nativo. */
    __contextTask?: number | null;
    /** Día del calendario cuyas tareas pendientes se pueden importar; lo lee el menú nativo. */
    __contextDay?: string | null;
    /** Formato del reloj si el último menú contextual se abrió sobre él; lo lee el menú nativo. */
    __contextClock?: string | null;
    /** Primer día de la semana elegido si el menú se abrió sobre el calendario; lo lee el menú nativo. */
    __contextWeekStart?: string | null;
    /** Frecuencia de la tarea bajo el menú, `""` si no es recursiva; lo lee el menú nativo. */
    __contextRecurrence?: string | null;
    /** Si la tarea bajo el menú tiene un temporizador que reiniciar; lo lee el menú nativo. */
    __contextTimer?: boolean | null;
    /** Regla de la tarea prevista bajo el menú (días futuros); lo lee el menú nativo. */
    __contextPlanned?: number | null;
  }
}

type Selected = { kind: "theme" | "style" | "palette"; key: string };

/**
 * «Tema», «Estilo» y «Paleta» se añaden al menú contextual nativo de WebView2 desde Rust
 * (`src-tauri/src/context_menu.rs`), que conserva sus opciones. Aquí se le mandan
 * las opciones y la elección actual, y se atiende lo que se elija. Las opciones
 * incluyen las del CSS del usuario y cambian al editarlo.
 *
 * Sobre una tarea el menú ofrece además «Nueva subtarea»: el evento `contextmenu`
 * llega antes que el menú nativo, que lee la tarea en `window.__contextTask`.
 * Lo que se elija lo atiende la lista de tareas (`subtask-requested`). También ofrece
 * «Repetir» (cada día, semana o mes) o, si ya es recursiva, «Dejar de repetir»: su
 * frecuencia se deja en `window.__contextRecurrence` y lo atiende la lista de tareas
 * (`recurrence-requested` y `recurrence-cancel-requested`). Sobre una tarea prevista de un
 * día futuro solo ofrece «Dejar de repetir»: su regla se deja en `window.__contextPlanned`
 * y lo atiende la lista de tareas (`planned-cancel-requested`). Si la tarea tiene un temporizador
 * con tiempo transcurrido (`window.__contextTimer`), ofrece «Reiniciar temporizador», que atiende
 * también la lista (`timer-reset-requested`).
 *
 * Sobre un día del calendario con tareas pendientes (que no sea el seleccionado)
 * ofrece «Importar tareas incompletas», que las pasa al día seleccionado. El día
 * se deja en `window.__contextDay` y lo atiende la lista de tareas (`import-requested`).
 *
 * Sobre el reloj ofrece «Formato de hora» (12 o 24 horas). El formato actual se deja en
 * `window.__contextClock` y lo que se elija lo atiende el reloj (`clock-format-selected`).
 *
 * Sobre la cuadrícula del calendario ofrece «Primer día de la semana» (según el idioma, lunes
 * o domingo), también sobre un día que ofrezca importar. Lo elegido se deja en
 * `window.__contextWeekStart` y lo atiende `useWeekStart` (`week-start-selected`).
 */
export function useContextMenu(
  theme: Theme,
  changeTheme: (theme: Theme) => void,
  appearance: Appearance,
  options: Options,
  change: (patch: Partial<Appearance>) => void,
  /** Idioma actual: los nombres de los temas cambian con él. */
  lang: unknown,
) {
  useEffect(() => {
    invoke("set_appearance_menu", {
      choices: {
        themes: themeChoices(),
        theme,
        styles: Object.entries(options.styles),
        palettes: Object.entries(options.palettes),
        style: appearance.style,
        palette: appearance.palette,
      },
    }).catch(console.error);
  }, [theme, appearance.style, appearance.palette, options, lang]);

  useEffect(() => {
    const note = (e: MouseEvent) => {
      const li = e.target instanceof Element ? e.target.closest<HTMLElement>(".tasks li[data-id]") : null;
      window.__contextTask = li ? Number(li.dataset.id) : null;
      window.__contextRecurrence = li ? (li.dataset.recurrence ?? "") : null;
      window.__contextTimer = li ? li.dataset.timer !== undefined : null;
      const planned = e.target instanceof Element ? e.target.closest<HTMLElement>(".tasks li[data-rule]") : null;
      window.__contextPlanned = planned ? Number(planned.dataset.rule) : null;
      const day = e.target instanceof Element ? e.target.closest<HTMLElement>(".calendar .day[data-importable]") : null;
      window.__contextDay = day?.dataset.date ?? null;
      const clock = e.target instanceof Element ? e.target.closest<HTMLElement>(".clock") : null;
      window.__contextClock = clock?.dataset.format ?? null;
      const grid = e.target instanceof Element ? e.target.closest<HTMLElement>(".calendar [data-week-start]") : null;
      window.__contextWeekStart = grid?.dataset.weekStart ?? null;
    };
    document.addEventListener("contextmenu", note, true);
    return () => document.removeEventListener("contextmenu", note, true);
  }, []);

  const changeRef = useRef(change);
  changeRef.current = change;
  const changeThemeRef = useRef(changeTheme);
  changeThemeRef.current = changeTheme;
  const optionsRef = useRef(options);
  optionsRef.current = options;
  useEffect(() => {
    const off = listen<Selected>("appearance-selected", ({ payload }) => {
      if (payload.kind === "theme" && isTheme(payload.key)) {
        changeThemeRef.current(payload.key);
      } else if (payload.kind === "style" && Object.hasOwn(optionsRef.current.styles, payload.key)) {
        changeRef.current({ style: payload.key });
      } else if (payload.kind === "palette" && Object.hasOwn(optionsRef.current.palettes, payload.key)) {
        changeRef.current({ palette: payload.key });
      }
    });
    return () => void off.then((f) => f());
  }, []);
}
