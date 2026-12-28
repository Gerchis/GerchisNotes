import { test } from "node:test";
import assert from "node:assert/strict";
import { matches, parseCombo, parseShortcuts } from "../src/lib/shortcuts.ts";

const key = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

test("entiende modificadores y teclas sin distinguir mayúsculas", () => {
  assert.deepEqual(parseCombo("ctrl + alt + n"), { ctrl: true, alt: true, shift: false, meta: false, code: "KeyN" });
  assert.equal(parseCombo("Alt+Left")?.code, "ArrowLeft");
  assert.equal(parseCombo("Ctrl+1")?.code, "Digit1");
  assert.equal(parseCombo("Shift+F12")?.code, "F12");
  assert.equal(parseCombo("Win+PgDn")?.meta, true);
  assert.equal(parseCombo("Home")?.code, "Home");
});

test("rechaza lo que no entiende", () => {
  assert.equal(parseCombo(""), null);
  assert.equal(parseCombo("Ctrl+"), null);
  assert.equal(parseCombo("Hyper+N"), null);
  assert.equal(parseCombo("Ctrl+Ctrl+N"), null);
  assert.equal(parseCombo("Ctrl+Ñ"), null);
  assert.equal(parseCombo("F25"), null);
});

test("solo coincide con los modificadores exactos", () => {
  const combo = parseCombo("Alt+Left")!;
  assert.ok(matches(combo, key("ArrowLeft", { altKey: true })));
  assert.ok(!matches(combo, key("ArrowLeft")));
  assert.ok(!matches(combo, key("ArrowLeft", { altKey: true, shiftKey: true })));
});

test("salta las combinaciones no válidas y las repetidas", () => {
  const errors = console.error;
  console.error = () => {};
  try {
    const bindings = parseShortcuts({ go_today: "Alt+Home", prev_day: "alt+home", next_day: "Nope+X", focus_note: "Ctrl+2" });
    assert.deepEqual(bindings.map(([, action]) => action), ["go_today", "focus_note"]);
  } finally {
    console.error = errors;
  }
});
