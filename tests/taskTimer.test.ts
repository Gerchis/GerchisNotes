import { test } from "node:test";
import assert from "node:assert/strict";
import type { TaskTimer } from "../src/lib/api.ts";
import { setTranslations } from "../src/lib/i18n.ts";
import {
  actionLabel,
  clockText,
  durationText,
  elapsedAt,
  pendingTotal,
  reachedZero,
  stopTimer,
  timerLabel,
  totalText,
} from "../src/lib/taskTimer.ts";

setTranslations({
  lang: "es",
  locale: "es-ES",
  texts: {
    "tags.notify": "{label}, con aviso",
    "tags.countdown": "Cuenta atrás de {duration}",
    "tags.countdown.start": "Iniciar la cuenta atrás de {duration}",
    "tags.stopwatch": "Cronómetro",
    "tags.stopwatch.pause": "Pausar el cronómetro",
  },
});

const NOW = Date.parse("2026-12-23T15:00:00.400+01:00");
/** En marcha desde hace `elapsed` segundos. */
const running = (elapsed: number, duration?: number): TaskTimer => ({
  state: "running",
  elapsed,
  ...(duration === undefined ? {} : { remaining: duration - elapsed }),
  runningSince: new Date(NOW - elapsed * 1000).toISOString(),
});
const stopped = (elapsed: number, duration: number): TaskTimer => ({
  state: elapsed > 0 ? "paused" : "idle",
  elapsed,
  remaining: duration - elapsed,
});
const task = (id: number, duration: number | undefined, timer: TaskTimer | null, more = {}) => ({
  id,
  parentId: null as number | null,
  position: id,
  done: false,
  tags: timer ? { timer: { kind: duration === undefined ? ("stopwatch" as const) : ("countdown" as const), duration } } : {},
  timer,
  ...more,
});

test("cómo se ve el tiempo", () => {
  const cases: [number, string][] = [
    [0, "0:00"], [5, "0:05"], [1077, "17:57"], [1800, "30:00"], [3600, "1:00:00"], [3905, "1:05:05"], [359_999, "99:59:59"],
    [-1, "−0:01"], [-310, "−5:10"], [-3600, "−1:00:00"],
  ];
  for (const [seconds, text] of cases) assert.equal(clockText(seconds), text);
});

test("lo transcurrido son segundos enteros desde runningSince", () => {
  const timer = running(723);
  assert.equal(elapsedAt(timer, NOW), 723);
  assert.equal(elapsedAt(timer, NOW + 999), 723);
  assert.equal(elapsedAt(timer, NOW + 1000), 724);
  // Con el reloj atrasado no baja de cero, y tiene el mismo tope que en Rust.
  assert.equal(elapsedAt(timer, NOW - 3_600_000), 0);
  assert.equal(elapsedAt(timer, NOW + 1e10), 359_999);
  assert.equal(elapsedAt(stopped(60, 1800), NOW), 60);
});

test("parar uno en marcha deja lo transcurrido", () => {
  assert.deepEqual(stopTimer(running(50, 60), NOW + 50_000), { state: "paused", elapsed: 100, remaining: -40 });
  assert.deepEqual(stopTimer(running(0, 60), NOW), { state: "idle", elapsed: 0, remaining: 60 });
  assert.deepEqual(stopTimer(running(5), NOW), { state: "paused", elapsed: 5 });
  const paused = stopped(5, 60);
  assert.equal(stopTimer(paused, NOW), paused);
});

test("textos de la duración y del botón", () => {
  assert.equal(durationText(5400, "long"), "1 hora 30 minutos");
  assert.equal(durationText(3605, "short"), "1 h 5 s");
  assert.equal(durationText(0, "long"), "0 segundos");
  assert.equal(timerLabel({ kind: "countdown", duration: 1800 }), "Cuenta atrás de 30 minutos");
  assert.equal(actionLabel({ kind: "countdown", duration: 60 }, "start"), "Iniciar la cuenta atrás de 1 minuto");
  assert.equal(actionLabel({ kind: "stopwatch" }, "pause"), "Pausar el cronómetro");
  assert.equal(timerLabel({ kind: "countdown", duration: 1800, notify: true }), "Cuenta atrás de 30 minutos, con aviso");
  assert.equal(
    actionLabel({ kind: "countdown", duration: 60, notify: true }, "start"),
    "Iniciar la cuenta atrás de 1 minuto, con aviso",
  );
});

test("el total suma lo que queda de las cuentas atrás sin completar", () => {
  assert.equal(pendingTotal([], NOW), 0);
  const list = [
    task(1, 1800, stopped(0, 1800)),
    task(2, 3600, running(600, 3600)),
    task(3, 60, stopped(100, 60)), // pasada de cero: no resta
    task(4, 1800, stopped(0, 1800), { done: true }),
    task(5, undefined, running(500)), // un cronómetro no suma
    task(6, undefined, null),
  ];
  assert.equal(pendingTotal(list, NOW), 1800 + 3000);
  assert.equal(pendingTotal(list, NOW + 60_000), 1800 + 2940);
});

test("la cuenta de una antecesora incluye las de sus descendientes", () => {
  const child = (id: number, parentId: number) => task(id, 600, stopped(0, 600), { parentId });
  const none = task(2, undefined, null, { parentId: 1 });
  // Nieta de la que tiene la cuenta, con una madre sin ella.
  assert.equal(pendingTotal([task(1, 1800, stopped(0, 1800)), none, child(3, 2)], NOW), 1800);
  assert.equal(pendingTotal([task(1, undefined, null), none, child(3, 2), child(4, 1)], NOW), 1200);
  // Pasada de cero sigue siendo la que cuenta; completada, ya no.
  assert.equal(pendingTotal([task(1, 60, stopped(90, 60)), child(3, 1)], NOW), 0);
  assert.equal(pendingTotal([task(1, 1800, stopped(0, 1800), { done: true }), child(3, 1)], NOW), 600);
});

test("el total se ve en minutos, hacia arriba", () => {
  assert.equal(totalText(4800), "1 h 20 min");
  assert.equal(totalText(4741), "1 h 20 min");
  assert.equal(totalText(1), "1 min");
  assert.equal(totalText(3541), "1 h");
});

test("llegar a cero se nota una sola vez", () => {
  const at = (elapsed: number) => [task(1, 60, running(elapsed, 60))];
  assert.deepEqual(reachedZero(at(50), at(60)).map((t) => t.id), [1]);
  assert.deepEqual(reachedZero(at(60), at(61)), []);
  assert.deepEqual(reachedZero(at(50), at(59)), []);
  // Al abrir el día ya pasada, o pausada, no se dice nada.
  assert.deepEqual(reachedZero([], at(60)), []);
  assert.deepEqual(reachedZero(at(50), [task(1, 60, stopped(70, 60))]), []);
  assert.deepEqual(reachedZero([task(1, undefined, running(5))], [task(1, undefined, running(6))]), []);
});
