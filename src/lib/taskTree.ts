/**
 * Jerarquía y orden de las tareas de un día. Las tareas llegan como lista plana
 * con `parentId` y `position`; aquí se convierten en filas con profundidad y se
 * calculan los movimientos. La misma regla de colocación está en `tasks.rs`.
 */

export interface TreeTask {
  id: number;
  parentId: number | null;
  position: number;
}

export interface Row<T> {
  task: T;
  depth: number;
  hasChildren: boolean;
}

/** Destino de un movimiento: madre (`null`, primer nivel) e índice entre las hermanas sin contar la tarea movida. */
export interface Drop {
  parent: number | null;
  index: number;
}

/** Dónde se suelta respecto a la fila que hay bajo el puntero. */
export type Place = "before" | "after" | "inside";

const byPosition = <T extends TreeTask>(a: T, b: T) => a.position - b.position || a.id - b.id;

/**
 * Hijas de `parent` en orden, sin `exclude`. Una tarea cuya madre no está en la
 * lista cuenta como de primer nivel.
 */
function childrenOf<T extends TreeTask>(tasks: T[], parent: number | null, exclude?: number): T[] {
  const ids = new Set(tasks.map((t) => t.id));
  const parentOf = (t: T) => (t.parentId !== null && ids.has(t.parentId) ? t.parentId : null);
  return tasks.filter((t) => t.id !== exclude && parentOf(t) === parent).sort(byPosition);
}

/** Filas en orden de lectura: cada tarea seguida de sus descendientes. */
export function flatten<T extends TreeTask>(tasks: T[]): Row<T>[] {
  const rows: Row<T>[] = [];
  const visit = (parent: number | null, depth: number) => {
    for (const task of childrenOf(tasks, parent)) {
      const row = { task, depth, hasChildren: false };
      rows.push(row);
      const before = rows.length;
      visit(task.id, depth + 1);
      row.hasChildren = rows.length > before;
    }
  };
  visit(null, 0);
  return rows;
}

/** La tarea y todas sus descendientes. */
export function subtree(tasks: TreeTask[], id: number): Set<number> {
  const ids = new Set([id]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const t of tasks) {
      if (t.parentId !== null && ids.has(t.parentId) && !ids.has(t.id)) {
        ids.add(t.id);
        grew = true;
      }
    }
  }
  return ids;
}

/** Madre efectiva e índice de la tarea entre sus hermanas, sin contar `exclude`. */
function locate(tasks: TreeTask[], id: number, exclude?: number): Drop | null {
  const task = tasks.find((t) => t.id === id);
  if (!task) return null;
  const parent = task.parentId !== null && tasks.some((t) => t.id === task.parentId) ? task.parentId : null;
  return { parent, index: childrenOf(tasks, parent, exclude).findIndex((t) => t.id === id) };
}

/** Si el destino deja la tarea donde ya estaba. */
export function isSamePlace(tasks: TreeTask[], id: number, drop: Drop): boolean {
  const now = locate(tasks, id);
  return !!now && now.parent === drop.parent && now.index === drop.index;
}

/**
 * Traduce «soltar `dragged` antes, después o encima de `over`» a un destino.
 * Soltar después de una tarea con hijas la coloca como su primera hija, que es
 * lo que queda justo debajo en pantalla. `null` si `over` está dentro de lo que se arrastra.
 */
export function dropTarget(tasks: TreeTask[], dragged: number, over: number, place: Place): Drop | null {
  if (subtree(tasks, dragged).has(over)) return null;
  const target = locate(tasks, over, dragged);
  if (!target) return null;
  const kids = childrenOf(tasks, over, dragged);
  if (place === "inside") return { parent: over, index: kids.length };
  if (place === "after" && kids.length > 0) return { parent: over, index: 0 };
  return { parent: target.parent, index: target.index + (place === "after" ? 1 : 0) };
}

/** Al final del primer nivel. */
export function dropAtEnd(tasks: TreeTask[], dragged: number): Drop {
  return { parent: null, index: childrenOf(tasks, null, dragged).length };
}

/**
 * Movimiento con el teclado desde el asa: arriba y abajo entre hermanas,
 * derecha para hacerla hija de la anterior y izquierda para sacarla un nivel.
 */
export function keyTarget(tasks: TreeTask[], id: number, key: string): Drop | null {
  const now = locate(tasks, id);
  if (!now) return null;
  const siblings = childrenOf(tasks, now.parent);
  switch (key) {
    case "ArrowUp":
      return now.index > 0 ? { parent: now.parent, index: now.index - 1 } : null;
    case "ArrowDown":
      return now.index < siblings.length - 1 ? { parent: now.parent, index: now.index + 1 } : null;
    case "ArrowRight": {
      const previous = siblings[now.index - 1];
      return previous ? { parent: previous.id, index: childrenOf(tasks, previous.id).length } : null;
    }
    case "ArrowLeft": {
      if (now.parent === null) return null;
      const up = locate(tasks, now.parent)!;
      return { parent: up.parent, index: up.index + 1 };
    }
  }
  return null;
}

/**
 * Al completar `id`, pone «en curso» a sus antecesoras sin completar, subiendo
 * hasta la primera que esté completada. Igual que `tasks::update` en Rust.
 */
export function startAncestors<T extends TreeTask & { done: boolean; inProgress: boolean }>(
  tasks: T[],
  id: number,
): T[] {
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const started = new Set<number>();
  for (let p = byId.get(byId.get(id)?.parentId ?? NaN); p && !p.done; p = byId.get(p.parentId ?? NaN)) {
    started.add(p.id);
  }
  return tasks.map((t) => (started.has(t.id) ? { ...t, inProgress: true } : t));
}

/** Aplica el movimiento: cambia la madre y renumera las nuevas hermanas desde 0. */
export function applyMove<T extends TreeTask>(tasks: T[], id: number, { parent, index }: Drop): T[] {
  const moving = tasks.find((t) => t.id === id);
  if (!moving) return tasks;
  const siblings = childrenOf(tasks, parent, id);
  siblings.splice(Math.min(index, siblings.length), 0, moving);
  const placed = new Map(siblings.map((t, position) => [t.id, position]));
  return tasks.map((t) =>
    placed.has(t.id) ? { ...t, parentId: parent, position: placed.get(t.id)! } : t,
  );
}
