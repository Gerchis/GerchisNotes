import { test } from "node:test";
import assert from "node:assert/strict";
import { filterRows, markText, sameMark, withMark } from "../src/lib/taskFilter.ts";
import type { Mark, Tags } from "../src/lib/taskTags.ts";
import { flatten } from "../src/lib/taskTree.ts";

const work: Mark = { kind: "category", name: "trabajo" };
const ana: Mark = { kind: "person", name: "Ana" };
const task = (id: number, parentId: number | null, tags: Tags = {}) => ({ id, parentId, position: id, tags });

// 1 ─ 2 ─ 3 (trabajo) ─ 4 ─ 5;  2 ─ 6;  7 (Trabajo, Ana);  8 ─ 9
const rows = flatten([
  task(1, null),
  task(2, 1),
  task(3, 2, { categories: ["trabajo"] }),
  task(4, 3),
  task(5, 4),
  task(6, 2),
  task(7, null, { categories: ["Trabajo"], people: ["Ana"] }),
  task(8, null),
  task(9, 8),
]);
const ids = (filter: Mark | null, keep?: Set<number>) => filterRows(rows, filter, keep).map((r) => r.task.id);

test("sin filtro se ve todo", () => {
  assert.deepEqual(filterRows(rows, null).map(({ direct, ...row }) => row), rows);
  assert.ok(filterRows(rows, null).every((r) => r.direct));
});

test("se ven las que coinciden, sus subtareas y sus antecesoras", () => {
  assert.deepEqual(ids(work), [1, 2, 3, 4, 5, 7]);
  assert.deepEqual(filterRows(rows, work).filter((r) => !r.direct).map((r) => r.task.id), [1, 2]);
  assert.deepEqual(ids(ana), [7]);
  assert.deepEqual(ids({ kind: "person", name: "trabajo" }), []);
  // La madre sigue teniendo las subtareas ocultas.
  assert.equal(filterRows(rows, work).find((r) => r.task.id === 2)!.hasChildren, true);
});

test("la que se edita se ve siempre, con sus antecesoras", () => {
  assert.deepEqual(ids(ana, new Set([9])), [7, 8, 9]);
  assert.equal(filterRows(rows, ana, new Set([9])).find((r) => r.task.id === 9)!.direct, false);
});

test("añade la etiqueta del filtro solo si falta", () => {
  assert.equal(withMark("Comprar", work), "Comprar #trabajo");
  assert.equal(withMark("Comprar #Trabajo, ya", work), "Comprar #Trabajo, ya");
  assert.equal(withMark("Comprar #trabajos", work), "Comprar #trabajos #trabajo");
  assert.equal(withMark("Ver https://a.com/#trabajo", work), "Ver https://a.com/#trabajo #trabajo");
  assert.equal(withMark("Llamar", ana), "Llamar [@Ana]");
  assert.equal(withMark("Llamar a [@ana] hoy", ana), "Llamar a [@ana] hoy");
});

test("compara filtros sin mayúsculas", () => {
  assert.ok(sameMark(work, { kind: "category", name: "TRABAJO" }));
  assert.ok(!sameMark(work, { kind: "person", name: "trabajo" }));
  assert.ok(!sameMark(null, work));
  assert.equal(markText(work) + markText(ana), "#trabajo@Ana");
});
