import { useEffect, useState, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { locale } from "./i18n.ts";

const KEY = "clockFormat";

export type ClockFormat = "24h" | "12h";

/** Claves que manda el submenú «Formato de hora» (`src-tauri/src/context_menu.rs`). */
const CLOCK_FORMATS: readonly string[] = ["24h", "12h"] satisfies ClockFormat[];

export const isClockFormat = (value: unknown): value is ClockFormat =>
  typeof value === "string" && CLOCK_FORMATS.includes(value);

/** Hora y minutos como se escriben en el idioma; en español, «9:05» o «14:05» en 24 horas, «2:05 p. m.» en 12. */
export const formatTime = (time: Temporal.PlainTime, format: ClockFormat) =>
  time.toLocaleString(locale(), timeOptions(format));

/** La hora separada de «a. m.» o «p. m.» (vacío en 24 horas), para mostrarlos con otro tamaño. */
export function splitTime(time: Temporal.PlainTime, format: ClockFormat) {
  const parts = new Intl.DateTimeFormat(locale(), timeOptions(format)).formatToParts(
    new Date(2000, 0, 1, time.hour, time.minute),
  );
  const period = parts.find((p) => p.type === "dayPeriod")?.value ?? "";
  const clock = parts
    .filter((p) => p.type !== "dayPeriod")
    .map((p) => p.value)
    .join("")
    .trim();
  return { clock, period };
}

const timeOptions = (format: ClockFormat): Intl.DateTimeFormatOptions => ({
  hour: "numeric",
  minute: "2-digit",
  hourCycle: format === "24h" ? "h23" : "h12",
});

function loadClockFormat(): ClockFormat {
  try {
    const stored = localStorage.getItem(KEY);
    if (isClockFormat(stored)) return stored;
  } catch (e) {
    console.error(e);
  }
  return "24h";
}

const now = () => Temporal.Now.plainTimeISO().round({ smallestUnit: "minute", roundingMode: "floor" });

// Un solo temporizador para todos los que usan `useMinute`, y solo mientras haya alguno.
let minute: Temporal.PlainTime | null = null;
let timer = 0;
const listeners = new Set<() => void>();

/** El mismo objeto durante todo el minuto, como pide `useSyncExternalStore`. */
function currentMinute() {
  const next = now();
  if (!minute?.equals(next)) minute = next;
  return minute;
}

/** Avisa y se programa para el cambio de minuto. */
function tick() {
  window.clearTimeout(timer);
  timer = window.setTimeout(tick, 60_000 - (Date.now() % 60_000) + 50);
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (listeners.size === 1) {
    tick();
    // Al volver a la ventana se corrige: WebView2 ralentiza los temporizadores de una oculta.
    window.addEventListener("focus", tick);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    window.clearTimeout(timer);
    window.removeEventListener("focus", tick);
  };
}

/** Hora actual, al minuto. */
export const useMinute = () => useSyncExternalStore(subscribe, currentMinute);

/**
 * El formato elegido, que se recuerda entre sesiones. Se cambia desde el menú contextual del
 * reloj (`src/lib/contextMenu.ts`), que emite `clock-format-selected`.
 */
export function useClockFormat() {
  const [format, setFormat] = useState(loadClockFormat);

  useEffect(() => {
    const off = listen<string>("clock-format-selected", ({ payload }) => {
      if (!isClockFormat(payload)) return;
      setFormat(payload);
      try {
        localStorage.setItem(KEY, payload);
      } catch (e) {
        console.error(e);
      }
    });
    return () => void off.then((f) => f());
  }, []);

  return format;
}
