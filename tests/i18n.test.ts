import { test } from "node:test";
import assert from "node:assert/strict";
import { locale, setTranslations, t, tn } from "../src/lib/i18n.ts";

const texts = {
  "tasks.moved": "{text}: posición {index} de {total}",
  "tasks.pending.one": "{count} pendiente",
  "tasks.pending.other": "{count} pendientes",
};

test("sustituye los valores y deja los que no se dan", () => {
  setTranslations({ lang: "es", locale: "es-ES", texts });
  assert.equal(t("tasks.moved", { text: "Pan", index: 1, total: 3 }), "Pan: posición 1 de 3");
  assert.equal(t("tasks.moved", { text: "Pan" }), "Pan: posición {index} de {total}");
});

test("una clave que no existe se muestra tal cual", () => {
  setTranslations({ lang: "es", locale: "es-ES", texts });
  assert.equal(t("no.existe"), "no.existe");
});

test("plurales según el idioma", () => {
  setTranslations({ lang: "es", locale: "es-ES", texts });
  assert.equal(tn("tasks.pending", 1), "1 pendiente");
  assert.equal(tn("tasks.pending", 0), "0 pendientes");
  assert.equal(tn("tasks.pending", 5), "5 pendientes");
});

test("una configuración regional no válida no rompe las fechas", () => {
  setTranslations({ lang: "xx", locale: "es_ES!!", texts });
  assert.equal(locale(), "en-US");
});
