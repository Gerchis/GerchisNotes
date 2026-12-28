import { test } from "node:test";
import assert from "node:assert/strict";
import {
  applyMove,
  dropAtEnd,
  dropTarget,
  flatten,
  isSamePlace,
  keyTarget,
  startAncestors,
  subtree,
  type TreeTask,
} from "../src/lib/taskTree.ts";

// A
//   A1
//   A2
// B
// C
const sample = (): TreeTask[] => [
  { id: 1, parentId: null, position: 0 },
  { id: 2, parentId: null, position: 1 },
  { id: 3, parentId: null, position: 2 },
  { id: 11, parentId: 1, position: 0 },
  { id: 12, parentId: 1, position: 1 },
];

const outline = (tasks: TreeTask[]) => flatten(tasks).map((r) => `${"-".repeat(r.depth)}${r.task.id}`);

test("aplana en orden de lectura con profundidad", () => {
  assert.deepEqual(outline(sample()), ["1", "-11", "-12", "2", "3"]);
  assert.deepEqual(
    flatten(sample()).map((r) => r.hasChildren),
    [true, false, false, false, false],
  );
  // Una hija huérfana se muestra en el primer nivel.
  assert.deepEqual(outline([{ id: 5, parentId: 99, position: 0 }]), ["5"]);
  assert.deepEqual([...subtree(sample(), 1)].sort(), [1, 11, 12]);
});

test("soltar entre tareas reordena", () => {
  const t = sample();
  const drop = dropTarget(t, 3, 1, "before")!;
  assert.deepEqual(drop, { parent: null, index: 0 });
  assert.deepEqual(outline(applyMove(t, 3, drop)), ["3", "1", "-11", "-12", "2"]);
  // Después de una tarea sin hijas.
  assert.deepEqual(outline(applyMove(t, 1, dropTarget(t, 1, 2, "after")!)), ["2", "1", "-11", "-12", "3"]);
  // Después de una tarea con hijas: pasa a ser su primera hija.
  assert.deepEqual(dropTarget(t, 3, 1, "after"), { parent: 1, index: 0 });
});

test("soltar encima convierte en hija", () => {
  const t = sample();
  assert.deepEqual(outline(applyMove(t, 3, dropTarget(t, 3, 2, "inside")!)), ["1", "-11", "-12", "2", "-3"]);
  // Al final de las hijas que ya tenga, con sus propias hijas detrás.
  assert.deepEqual(outline(applyMove(t, 1, dropTarget(t, 1, 3, "inside")!)), ["2", "3", "-1", "--11", "--12"]);
  // Nunca dentro de sí misma ni de una descendiente.
  assert.equal(dropTarget(t, 1, 1, "inside"), null);
  assert.equal(dropTarget(t, 1, 11, "before"), null);
});

test("sacar al final del primer nivel", () => {
  const t = sample();
  assert.deepEqual(outline(applyMove(t, 11, dropAtEnd(t, 11))), ["1", "-12", "2", "3", "11"]);
});

test("detecta que no hay cambio", () => {
  const t = sample();
  assert.ok(isSamePlace(t, 2, dropTarget(t, 2, 1, "after")!) === false); // 1 tiene hijas
  assert.ok(isSamePlace(t, 2, dropTarget(t, 2, 3, "before")!));
  assert.ok(isSamePlace(t, 12, dropTarget(t, 12, 11, "after")!));
});

test("movimiento con el teclado", () => {
  const t = sample();
  assert.deepEqual(keyTarget(t, 2, "ArrowUp"), { parent: null, index: 0 });
  assert.equal(keyTarget(t, 1, "ArrowUp"), null);
  assert.equal(keyTarget(t, 3, "ArrowDown"), null);
  assert.deepEqual(outline(applyMove(t, 2, keyTarget(t, 2, "ArrowRight")!)), ["1", "-11", "-12", "-2", "3"]);
  assert.equal(keyTarget(t, 1, "ArrowRight"), null);
  assert.deepEqual(outline(applyMove(t, 11, keyTarget(t, 11, "ArrowLeft")!)), ["1", "-12", "11", "2", "3"]);
  assert.equal(keyTarget(t, 1, "ArrowLeft"), null);
});

test("completar una subtarea pone en curso a las madres sin completar", () => {
  // A > A1 > A1a, y B suelta.
  const t = [
    { id: 1, parentId: null, position: 0, done: false, inProgress: false },
    { id: 11, parentId: 1, position: 0, done: false, inProgress: false },
    { id: 111, parentId: 11, position: 0, done: true, inProgress: false },
    { id: 2, parentId: null, position: 1, done: false, inProgress: false },
  ];
  const doing = (list: typeof t) => list.filter((x) => x.inProgress).map((x) => x.id);
  assert.deepEqual(doing(startAncestors(t, 111)), [1, 11]);
  assert.deepEqual(doing(startAncestors(t, 2)), []);
  // Una madre ya hecha corta la subida.
  const doneMiddle = t.map((x) => (x.id === 11 ? { ...x, done: true } : x));
  assert.deepEqual(doing(startAncestors(doneMiddle, 111)), []);
});
