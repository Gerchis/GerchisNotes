import { test } from "node:test";
import assert from "node:assert/strict";
import { findChoices } from "../src/lib/userCss.ts";

const rule = (selectorText: string, nombre = "") => ({
  selectorText,
  style: { getPropertyValue: (name: string) => (name === "--name" ? nombre : "") },
});

test("encuentra paletas y estilos con su nombre", () => {
  const found = findChoices([
    rule(':root[data-palette="coral"]', '"Coral"'),
    rule(':root[data-style="compacto"]'),
    rule(".tasks li"),
  ]);
  assert.deepEqual(found.palette, [["coral", "Coral"]]);
  assert.deepEqual(found.style, [["compacto", "compacto"]]);
});

test("entra en reglas que agrupan otras y no repite claves", () => {
  const found = findChoices([
    rule(':root[data-palette="coral"]', "'Coral'"),
    { cssRules: [rule(':root[data-palette="coral"] .day')] },
    rule(':root[data-palette="coral"][data-style="papel"]'),
  ]);
  assert.deepEqual(found.palette, [["coral", "Coral"]]);
  assert.deepEqual(found.style, [["papel", "papel"]]);
});

test("el último --name gana", () => {
  const found = findChoices([rule('[data-palette="a"]', '"Uno"'), rule('[data-palette="a"]', '"Dos"')]);
  assert.deepEqual(found.palette, [["a", "Dos"]]);
});

test("la plantilla define todas las paletas y estilos, con nombre", async () => {
  const { readFile } = await import("node:fs/promises");
  const css = (await readFile(new URL("../src-tauri/templates/style.css", import.meta.url), "utf8"))
    .replace(/\/\*[\s\S]*?\*\//g, "");
  // Reglas planas: basta con selector y cuerpo para findChoices.
  const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selectorText, body]) => ({
    selectorText: selectorText.trim(),
    style: {
      getPropertyValue: (name: string) => body.match(new RegExp(`${name}:\s*([^;]+)`))?.[1] ?? "",
    },
  }));
  const found = findChoices(rules);
  assert.deepEqual(found.palette.map(([k]) => k), ["menta", "arena", "lavanda", "grafito", "bosque", "oceano", "cereza", "miel", "tinta"]);
  assert.deepEqual(found.style.map(([k]) => k), ["suave", "nitido", "cristal", "papel", "bloque", "terminal"]);
  for (const [key, name] of [...found.palette, ...found.style]) assert.notEqual(name, key, key);
});
