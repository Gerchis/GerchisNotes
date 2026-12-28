/** Estado de la hora de una tarea (`[15:00]`, `[15:00-16:00]`) y cómo se muestra. */
import { formatTime, type ClockFormat } from "./clock.ts";
import { locale, t } from "./i18n.ts";
import type { TagTime } from "./taskTags.ts";
import { withNotice } from "./taskTimer.ts";

/** Con cuántos minutos de antelación se resalta una hora. */
export const SOON_MINUTES = 15;

export type TimeState =
  | { state: "later" }
  /** Faltan `minutes` para la hora, o para el principio del tramo. */
  | { state: "soon"; minutes: number }
  /** Dentro del tramo; una hora límite no tiene este estado. */
  | { state: "now" }
  /** Pasó hace `minutes`: la hora límite, o el final del tramo. */
  | { state: "overdue"; minutes: number };

const minuteOfDay = (time: Temporal.PlainTime) => time.hour * 60 + time.minute;

/** Solo para tareas de hoy sin completar: en las demás la hora no se resalta. */
export function timeState({ start, end }: TagTime, now: Temporal.PlainTime): TimeState {
  const at = minuteOfDay(now);
  const from = minuteOfDay(Temporal.PlainTime.from(start));
  const to = end === undefined ? from : minuteOfDay(Temporal.PlainTime.from(end));
  if (at >= to) return { state: "overdue", minutes: at - to };
  if (at >= from) return { state: "now" };
  const minutes = from - at;
  return minutes <= SOON_MINUTES ? { state: "soon", minutes } : { state: "later" };
}

/** «12 min», sin partirse en dos líneas. */
const formatMinutes = (minutes: number) =>
  new Intl.NumberFormat(locale(), { style: "unit", unit: "minute", unitDisplay: "short" })
    .format(minutes)
    .replace(/\s/g, "\u00a0");

/** «dentro de 12 minutos», «hace 2 horas», «ahora». */
function relative(minutes: number) {
  const format = new Intl.RelativeTimeFormat(locale(), { numeric: "auto" });
  if (minutes === 0) return format.format(0, "second");
  return Math.abs(minutes) < 60 ? format.format(minutes, "minute") : format.format(Math.trunc(minutes / 60), "hour");
}

/**
 * Lo que se ve en la etiqueta y su texto completo. Sin `state` (otros días y completadas),
 * solo la hora.
 */
export function timeTexts({ start, end, notifyBefore }: TagTime, state: TimeState | null, format: ClockFormat) {
  const show = (time: string) => formatTime(Temporal.PlainTime.from(time), format);
  const kind = end === undefined ? "limit" : "span";
  const time = end === undefined ? show(start) : `${show(start)}–${show(end)}`;
  const label = withNotice(
    end === undefined ? t("tags.limit", { time }) : t("tags.span", { start: show(start), end: show(end) }),
    notifyBefore,
  );
  switch (state?.state) {
    case "soon":
      return {
        text: `${time} ·\u00a0${formatMinutes(state.minutes)}`,
        label: t(`tags.${kind}Soon`, { label, relative: relative(state.minutes) }),
      };
    case "now":
      return { text: time, label: t("tags.spanNow", { label }) };
    case "overdue":
      return { text: time, label: t(`tags.${kind}Overdue`, { label, relative: relative(-state.minutes) }) };
    default:
      return { text: time, label };
  }
}
