import { test } from "node:test";
import assert from "node:assert/strict";
import { setTranslations } from "../src/lib/i18n.ts";
import { SOON_MINUTES, timeState, timeTexts } from "../src/lib/taskTime.ts";

setTranslations({
  lang: "es",
  locale: "es-ES",
  texts: {
    "tags.notify": "{label}, con aviso",
    "tags.notifyBefore": "{label}, con aviso {duration} antes",
    "tags.limit": "Límite a las {time}",
    "tags.limitSoon": "{label}, {relative}",
    "tags.limitOverdue": "{label}, ha pasado {relative}",
    "tags.span": "De {start} a {end}",
    "tags.spanSoon": "{label}, empieza {relative}",
    "tags.spanNow": "{label}, ahora",
    "tags.spanOverdue": "{label}, ha terminado {relative}",
  },
});

const at = (s: string) => Temporal.PlainTime.from(s);
// Los espacios de «p. m.» y de las unidades varían entre versiones de ICU.
const plain = (s: string) => s.replace(/\s/g, " ");

test("una hora límite se acerca y, al llegar, ya ha pasado", () => {
  const time = { start: "15:00" };
  assert.equal(SOON_MINUTES, 15);
  assert.deepEqual(timeState(time, at("00:00")), { state: "later" });
  assert.deepEqual(timeState(time, at("14:44")), { state: "later" });
  assert.deepEqual(timeState(time, at("14:45")), { state: "soon", minutes: 15 });
  assert.deepEqual(timeState(time, at("14:59")), { state: "soon", minutes: 1 });
  assert.deepEqual(timeState(time, at("15:00")), { state: "overdue", minutes: 0 });
  assert.deepEqual(timeState(time, at("17:05")), { state: "overdue", minutes: 125 });
});

test("un tramo dura desde el principio hasta antes del final", () => {
  const time = { start: "15:00", end: "16:00" };
  assert.deepEqual(timeState(time, at("14:44")), { state: "later" });
  assert.deepEqual(timeState(time, at("14:50")), { state: "soon", minutes: 10 });
  assert.deepEqual(timeState(time, at("15:00")), { state: "now" });
  assert.deepEqual(timeState(time, at("15:59")), { state: "now" });
  assert.deepEqual(timeState(time, at("16:00")), { state: "overdue", minutes: 0 });
});

test("a medianoche y a última hora", () => {
  assert.deepEqual(timeState({ start: "00:00" }, at("00:00")), { state: "overdue", minutes: 0 });
  assert.deepEqual(timeState({ start: "23:59" }, at("23:58")), { state: "soon", minutes: 1 });
});

test("textos de una hora límite", () => {
  const texts = (now: string | null, format: "24h" | "12h" = "24h") => {
    const time = { start: "15:00" };
    const { text, label } = timeTexts(time, now === null ? null : timeState(time, at(now)), format);
    return [plain(text), plain(label)];
  };
  assert.deepEqual(texts(null), ["15:00", "Límite a las 15:00"]);
  assert.deepEqual(texts("09:00"), ["15:00", "Límite a las 15:00"]);
  assert.deepEqual(texts("14:48"), ["15:00 · 12 min", "Límite a las 15:00, dentro de 12 minutos"]);
  assert.deepEqual(texts("15:00"), ["15:00", "Límite a las 15:00, ha pasado ahora"]);
  assert.deepEqual(texts("15:05"), ["15:00", "Límite a las 15:00, ha pasado hace 5 minutos"]);
  assert.deepEqual(texts("17:05"), ["15:00", "Límite a las 15:00, ha pasado hace 2 horas"]);
  assert.deepEqual(texts(null, "12h"), ["3:00 p. m.", "Límite a las 3:00 p. m."]);
});

test("una hora con aviso lo dice en su texto, no en lo que se ve", () => {
  const texts = (notifyBefore: number, end?: string) => {
    const time = { start: "15:00", end, notifyBefore };
    const { text, label } = timeTexts(time, timeState(time, at("14:48")), "24h");
    return [plain(text), plain(label)];
  };
  assert.deepEqual(texts(0), ["15:00 · 12 min", "Límite a las 15:00, con aviso, dentro de 12 minutos"]);
  assert.deepEqual(texts(90), ["15:00 · 12 min", "Límite a las 15:00, con aviso 1 hora 30 minutos antes, dentro de 12 minutos"]);
  assert.equal(texts(10, "16:00")[1], "De 15:00 a 16:00, con aviso 10 minutos antes, empieza dentro de 12 minutos");
});

test("textos de un tramo", () => {
  const texts = (now: string) => {
    const time = { start: "09:00", end: "10:30" };
    const { text, label } = timeTexts(time, timeState(time, at(now)), "24h");
    return [plain(text), plain(label)];
  };
  assert.deepEqual(texts("08:50"), ["9:00–10:30 · 10 min", "De 9:00 a 10:30, empieza dentro de 10 minutos"]);
  assert.deepEqual(texts("09:30"), ["9:00–10:30", "De 9:00 a 10:30, ahora"]);
  assert.deepEqual(texts("10:31"), ["9:00–10:30", "De 9:00 a 10:30, ha terminado hace 1 minuto"]);
});
