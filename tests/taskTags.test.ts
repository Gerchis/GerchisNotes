import { test } from "node:test";
import assert from "node:assert/strict";
import { hasTags, linkLabel, markHue, titleSegments, type Tags } from "../src/lib/taskTags.ts";

test("un enlace se muestra con su dominio, sin www", () => {
  assert.equal(linkLabel("https://www.ejemplo.com/a/b?c=1#d"), "ejemplo.com");
  assert.equal(linkLabel("HTTP://Meet.Google.com/abc"), "meet.google.com");
  assert.equal(linkLabel("http://localhost:3000/x"), "localhost:3000");
  // Lo que va antes de la @ no es el dominio.
  assert.equal(linkLabel("https://banco.com@otro.com/"), "otro.com");
  assert.equal(linkLabel("https://a.com]"), null);
  assert.equal(linkLabel("https://"), null);
});

test("parte el título en texto y enlaces, en su orden", () => {
  assert.deepEqual(titleSegments("Ver https://a.com/x, y http://b.com.", ["https://a.com/x", "http://b.com"]), [
    { text: "Ver " },
    { text: "a.com", href: "https://a.com/x" },
    { text: ", y " },
    { text: "b.com", href: "http://b.com" },
    { text: "." },
  ]);
  assert.deepEqual(titleSegments("Sin enlaces"), [{ text: "Sin enlaces" }]);
  assert.deepEqual(titleSegments(""), []);
});

test("un enlace repetido, o que empieza como otro, se encuentra en su sitio", () => {
  const links = ["https://a.com/x", "https://a.com", "https://a.com"];
  assert.deepEqual(
    titleSegments("https://a.com/x https://a.com https://a.com", links).filter((s) => s.href).map((s) => s.href),
    links,
  );
});

test("una dirección no válida se queda como texto", () => {
  assert.deepEqual(titleSegments("[https://a.com] y https://b.com", ["https://a.com]", "https://b.com"]), [
    { text: "[https://a.com] y " },
    { text: "b.com", href: "https://b.com" },
  ]);
});

test("sabe si hay algo que mostrar aparte", () => {
  assert.equal(hasTags({}), false);
  assert.equal(hasTags({ links: ["https://a.com"] }), true);
  assert.equal(hasTags({ timer: { kind: "countdown", duration: 1800 } }), true);
});

const marks = (title: string, tags: Tags) =>
  titleSegments(title, tags.links, tags).filter((s) => s.mark).map((s) => s.text);

test("encuentra categorías y personas en su sitio del título", () => {
  assert.deepEqual(titleSegments("Llamar a @Ana, #ventas.", [], { categories: ["ventas"], people: ["Ana"] }), [
    { text: "Llamar a " },
    { text: "@Ana", mark: { kind: "person", name: "Ana" } },
    { text: ", " },
    { text: "#ventas", mark: { kind: "category", name: "ventas" } },
    { text: "." },
  ]);
  const at = (title: string, tags: Tags) => titleSegments(title, tags.links, tags).findIndex((s) => s.mark);
  assert.equal(at("C#dev #dev", { categories: ["dev"] }), 1);
  assert.deepEqual(marks("C#dev #dev", { categories: ["dev"] }), ["#dev"]);
  assert.deepEqual(marks("#a/b #a #A #ab", { categories: ["a", "a/b"] }), ["#a/b", "#a", "#A"]);
  assert.deepEqual(marks("@Ana García y @Ana", { people: ["Ana", "Ana García"] }), ["@Ana García", "@Ana"]);
  assert.deepEqual(marks("@Ana #jefa", { people: ["Ana #jefa"] }), ["@Ana #jefa"]);
  assert.deepEqual(marks("https://a.com/#x #x", { links: ["https://a.com/#x"], categories: ["x"] }), ["#x"]);
  // Un texto aún sin analizar: los corchetes se ven tal cual.
  assert.deepEqual(marks("a [@Ana] #x", { people: ["Ana"], categories: ["x"] }), ["#x"]);
});

test("el tono de una categoría no depende de las mayúsculas ni es el del acento", () => {
  assert.equal(markHue("Trabajo"), markHue("trabajo"));
  for (const name of ["a", "b", "trabajo", "casa", "日本"]) assert.ok(markHue(name) > 0 && markHue(name) < 360);
});
