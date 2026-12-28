/**
 * Lo que se ve de los temporizadores (`[30m]`, `[>]`). Quien los lleva es Rust (`tasks.rs`):
 * aquí solo se calcula cuánto hay que pintar y con qué texto.
 */
import type { TaskTimer } from "./api.ts";
import { locale, t } from "./i18n.ts";
import type { Tags, TagTimer } from "./taskTags.ts";
import { subtree, type TreeTask } from "./taskTree.ts";

export type TimerAction = "start" | "pause" | "reset";

/** Lo más que cuenta Rust (`MAX_ELAPSED` en `tags.rs`): `99h59m59s`. */
const MAX_ELAPSED = 100 * 3600 - 1;

/** Segundos enteros desde `runningSince`, como los cuenta Rust. */
export const elapsedSince = (runningSince: string, now: number) =>
  Math.min(Math.max(0, Math.floor((now - Date.parse(runningSince)) / 1000)), MAX_ELAPSED);

/** Transcurrido en `now` (ms desde epoch), corra o no. */
export const elapsedAt = (timer: TaskTimer, now: number) =>
  timer.runningSince === undefined ? timer.elapsed : elapsedSince(timer.runningSince, now);

/** El temporizador parado en `now`, mientras Rust no contesta con el tiempo que ha escrito. */
export function stopTimer(timer: TaskTimer, now: number): TaskTimer {
  if (timer.state !== "running") return timer;
  const elapsed = elapsedAt(timer, now);
  const stopped: TaskTimer = { state: elapsed > 0 ? "paused" : "idle", elapsed };
  if (timer.remaining !== undefined) stopped.remaining = timer.remaining + timer.elapsed - elapsed;
  return stopped;
}

/** `17:57`, `1:05:00`, `−5:10`. */
export function clockText(seconds: number) {
  const total = Math.abs(seconds);
  const [h, m, s] = [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60];
  const two = (n: number) => String(n).padStart(2, "0");
  return `${seconds < 0 ? "−" : ""}${h > 0 ? `${h}:${two(m)}` : m}:${two(s)}`;
}

/** «1 h 20 min» o «1 hora 20 minutos», sin las unidades a cero. */
export function durationText(seconds: number, unitDisplay: "short" | "long") {
  const units = [
    ["hour", Math.floor(seconds / 3600)],
    ["minute", Math.floor(seconds / 60) % 60],
    ["second", seconds % 60],
  ] as const;
  const parts = units.filter(([, n]) => n > 0);
  return (parts.length > 0 ? parts : [["second", 0] as const])
    .map(([unit, n]) => new Intl.NumberFormat(locale(), { style: "unit", unit, unitDisplay }).format(n))
    .join(" ");
}

/** «…, con aviso», o «…, con aviso 10 minutos antes»; sin aviso, lo mismo. */
export function withNotice(label: string, minutesBefore: number | undefined) {
  if (minutesBefore === undefined) return label;
  if (minutesBefore === 0) return t("tags.notify", { label });
  return t("tags.notifyBefore", { label, duration: durationText(minutesBefore * 60, "long") });
}

/** Qué temporizador es, sin decir cómo va: «Cuenta atrás de 30 minutos». */
export const timerLabel = ({ duration, notify }: TagTimer) =>
  duration === undefined
    ? t("tags.stopwatch")
    : withNotice(t("tags.countdown", { duration: durationText(duration, "long") }), notify && 0);

/** Lo que hace el botón. Sin el tiempo: cambiaría cada segundo para un lector de pantalla. */
export const actionLabel = ({ duration, notify }: TagTimer, action: "start" | "pause") =>
  duration === undefined
    ? t(`tags.stopwatch.${action}`)
    : withNotice(t(`tags.countdown.${action}`, { duration: durationText(duration, "long") }), notify && 0);

interface TimedTask extends TreeTask {
  done: boolean;
  tags: Tags;
  timer: TaskTimer | null;
}

/**
 * Segundos que quedan entre las cuentas atrás sin completar. Una pasada de cero no resta, y la
 * de una subtarea no cuenta si una antecesora sin completar tiene la suya, que ya la incluye.
 */
export function pendingTotal(tasks: TimedTask[], now: number) {
  const counting = tasks.filter((t) => !t.done && t.timer && t.tags.timer?.duration !== undefined);
  const included = new Set<number>();
  for (const { id } of counting) {
    for (const child of subtree(tasks, id)) if (child !== id) included.add(child);
  }
  return counting
    .filter((t) => !included.has(t.id))
    .reduce((sum, t) => sum + Math.max(0, t.tags.timer!.duration! - elapsedAt(t.timer!, now)), 0);
}

/** «1 h 20 min»: en minutos, hacia arriba, para que una cuenta de segundos no sea «0 min». */
export const totalText = (seconds: number) => durationText(Math.ceil(seconds / 60) * 60, "short");

/** Las cuentas atrás en marcha que han llegado a cero entre una carga de la lista y la siguiente. */
export function reachedZero<T extends TimedTask>(before: T[], after: T[]): T[] {
  const left = (t?: T) => (t?.timer?.state === "running" ? t.timer.remaining : undefined);
  return after.filter((t) => {
    const was = left(before.find((b) => b.id === t.id));
    const is = left(t);
    return was !== undefined && is !== undefined && was > 0 && is <= 0;
  });
}
