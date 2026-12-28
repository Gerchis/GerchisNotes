import { test } from "node:test";
import assert from "node:assert/strict";
import {
  formatDay,
  formatMonth,
  localeWeekStart,
  monthWeeks,
  moveByKey,
  weekdayNames,
  type WeekStart,
} from "../src/lib/dates.ts";
import { setTranslations } from "../src/lib/i18n.ts";

setTranslations({ lang: "es", locale: "es-ES", texts: {} });

const day = (s: string) => Temporal.PlainDate.from(s);

test("el mes empieza en el primer día de la semana y cubre seis semanas", () => {
  for (const weekStart of [1, 7] as WeekStart[]) {
    // 2026-11 empieza en domingo y 2027-02 en lunes: los dos extremos.
    for (const m of ["2026-11", "2026-02", "2027-02", "2027-08", "2028-02"]) {
      const month = Temporal.PlainYearMonth.from(m);
      const days = monthWeeks(month, weekStart).flat();
      assert.equal(days.length, 42);
      assert.equal(days[0].dayOfWeek, weekStart);
      assert.equal(days.filter((d) => d.toPlainYearMonth().equals(month)).length, month.daysInMonth);
    }
  }
});

test("navegación con teclado", () => {
  assert.equal(moveByKey(day("2026-11-30"), "ArrowRight", 1)!.toString(), "2026-12-01");
  assert.equal(moveByKey(day("2026-01-31"), "PageDown", 1)!.toString(), "2026-02-28");
  assert.equal(moveByKey(day("2026-11-25"), "Home", 1)!.toString(), "2026-11-23");
  assert.equal(moveByKey(day("2026-11-25"), "End", 1)!.toString(), "2026-11-29");
  assert.equal(moveByKey(day("2026-11-25"), "a", 1), null);
  // Semana de domingo a sábado; el domingo es el primer día y el sábado el último.
  assert.equal(moveByKey(day("2026-11-25"), "Home", 7)!.toString(), "2026-11-22");
  assert.equal(moveByKey(day("2026-11-25"), "End", 7)!.toString(), "2026-11-28");
  assert.equal(moveByKey(day("2026-11-22"), "Home", 7)!.toString(), "2026-11-22");
  assert.equal(moveByKey(day("2026-11-28"), "End", 7)!.toString(), "2026-11-28");
});

test("formatos en español", () => {
  assert.equal(formatDay(day("2026-11-25")), "Miércoles, 25 de noviembre");
  assert.equal(formatMonth(Temporal.PlainYearMonth.from("2026-11")), "Noviembre de 2026");
});

test("días de la semana desde el primero, en el idioma elegido", () => {
  assert.deepEqual(weekdayNames(1).map((d) => d.short).join(""), "LMXJVSD");
  assert.deepEqual(weekdayNames(7).map((d) => d.short).join(""), "DLMXJVS");
  assert.equal(weekdayNames(1)[2].long, "miércoles");
  setTranslations({ lang: "en", locale: "en-US", texts: {} });
  assert.equal(formatDay(day("2026-11-25")), "Wednesday, November 25");
  assert.equal(weekdayNames(1)[0].long, "Monday");
  assert.equal(weekdayNames(7)[0].long, "Sunday");
  setTranslations({ lang: "es", locale: "es-ES", texts: {} });
});

test("el primer día de la semana del idioma", () => {
  assert.equal(localeWeekStart(), 1);
  setTranslations({ lang: "en", locale: "en-US", texts: {} });
  assert.equal(localeWeekStart(), 7);
  setTranslations({ lang: "en", locale: "en-GB", texts: {} });
  assert.equal(localeWeekStart(), 1);
  setTranslations({ lang: "es", locale: "es-ES", texts: {} });
});
