import { test } from "node:test";
import assert from "node:assert/strict";
import { formatTime, isClockFormat, splitTime } from "../src/lib/clock.ts";
import { setTranslations } from "../src/lib/i18n.ts";

setTranslations({ lang: "es", locale: "es-ES", texts: {} });

const time = (s: string) => Temporal.PlainTime.from(s);
// Los separadores de «p. m.» varían entre versiones de ICU: se normalizan los espacios.
const plain = (s: string) => s.replace(/\s/g, " ");

test("en 24 horas, de 0 a 23 y sin a. m. ni p. m.", () => {
  assert.equal(formatTime(time("09:05"), "24h"), "9:05");
  assert.equal(formatTime(time("00:00"), "24h"), "0:00");
  assert.equal(formatTime(time("23:59:59"), "24h"), "23:59");
});

test("en 12 horas, de 1 a 12 con a. m. o p. m.", () => {
  assert.equal(plain(formatTime(time("14:05"), "12h")), "2:05 p. m.");
  assert.equal(plain(formatTime(time("00:30"), "12h")), "12:30 a. m.");
  assert.equal(plain(formatTime(time("12:00"), "12h")), "12:00 p. m.");
});

test("solo se aceptan los formatos conocidos", () => {
  assert.ok(isClockFormat("24h"));
  assert.ok(isClockFormat("12h"));
  assert.ok(!isClockFormat("toString"));
  assert.ok(!isClockFormat(null));
});

test("a. m. y p. m. se separan de la hora", () => {
  const { clock, period } = splitTime(time("14:05"), "12h");
  assert.equal(clock, "2:05");
  assert.equal(plain(period), "p. m.");
  assert.deepEqual(splitTime(time("14:05"), "24h"), { clock: "14:05", period: "" });
});
