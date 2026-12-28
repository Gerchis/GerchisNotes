/** Fechas de calendario sin hora ni zona: nunca se usa `Date`, que puede desplazar el día. */

import { locale } from "./i18n.ts";

export type Day = Temporal.PlainDate;

export const today = (): Day => Temporal.Now.plainDateISO();

/** Primer día de la semana, como `dayOfWeek`: 1 es lunes y 7 domingo. */
export type WeekStart = 1 | 7;

/** Posición de `day` en su semana, de 0 a 6, si la semana empieza en `weekStart`. */
const weekIndex = (day: Day, weekStart: WeekStart) => (day.dayOfWeek - weekStart + 7) % 7;

/**
 * Primer día de la semana del idioma (`Intl.Locale` y su `weekInfo`): domingo en `en-US`,
 * lunes en `es-ES`. Solo hay lunes y domingo: los idiomas que empiezan en sábado, o si
 * `Intl` no lo sabe, se quedan con el lunes.
 */
export function localeWeekStart(): WeekStart {
  type WeekInfo = { firstDay: number };
  try {
    const loc = new Intl.Locale(locale()) as Intl.Locale & {
      getWeekInfo?: () => WeekInfo;
      weekInfo?: WeekInfo;
    };
    return (loc.getWeekInfo?.() ?? loc.weekInfo)?.firstDay === 7 ? 7 : 1;
  } catch {
    return 1;
  }
}

/** Las seis semanas, empezando en `weekStart`, que muestra el calendario para un mes. */
export function monthWeeks(month: Temporal.PlainYearMonth, weekStart: WeekStart): Day[][] {
  const first = month.toPlainDate({ day: 1 });
  const start = first.subtract({ days: weekIndex(first, weekStart) });
  return Array.from({ length: 6 }, (_, w) =>
    Array.from({ length: 7 }, (_, d) => start.add({ days: w * 7 + d })),
  );
}

/** Destino de una tecla de navegación del calendario, o `null` si no es una de ellas. */
export function moveByKey(day: Day, key: string, weekStart: WeekStart): Day | null {
  switch (key) {
    case "ArrowLeft":
      return day.subtract({ days: 1 });
    case "ArrowRight":
      return day.add({ days: 1 });
    case "ArrowUp":
      return day.subtract({ weeks: 1 });
    case "ArrowDown":
      return day.add({ weeks: 1 });
    case "Home":
      return day.subtract({ days: weekIndex(day, weekStart) });
    case "End":
      return day.add({ days: 6 - weekIndex(day, weekStart) });
    case "PageUp":
      return day.subtract({ months: 1 });
    case "PageDown":
      return day.add({ months: 1 });
    default:
      return null;
  }
}

const capitalize = (s: string) => s.charAt(0).toLocaleUpperCase(locale()) + s.slice(1);

export const formatMonth = (m: Temporal.PlainYearMonth) =>
  capitalize(
    m.toPlainDate({ day: 1 }).toLocaleString(locale(), { month: "long", year: "numeric" }),
  );

export const formatDay = (d: Day) =>
  capitalize(d.toLocaleString(locale(), { weekday: "long", day: "numeric", month: "long" }));

/** Versiones cortas, para la ventana estrecha. */
export const formatMonthShort = (m: Temporal.PlainYearMonth) =>
  capitalize(
    m.toPlainDate({ day: 1 }).toLocaleString(locale(), { month: "short", year: "numeric" }),
  );

export const formatDayShort = (d: Day) =>
  capitalize(d.toLocaleString(locale(), { weekday: "short", day: "numeric", month: "short" }));

/** Nombres de los días desde `weekStart`, en corto (una letra si el idioma la tiene) y en largo. */
export function weekdayNames(weekStart: WeekStart) {
  // 2024-01-01 fue lunes.
  const first = Temporal.PlainDate.from("2024-01-01").add({ days: weekStart - 1 });
  return Array.from({ length: 7 }, (_, i) => {
    const d = first.add({ days: i });
    return {
      short: capitalize(d.toLocaleString(locale(), { weekday: "narrow" })),
      long: d.toLocaleString(locale(), { weekday: "long" }),
    };
  });
}

export const formatFull = (d: Day) =>
  d.toLocaleString(locale(), { weekday: "long", day: "numeric", month: "long", year: "numeric" });
