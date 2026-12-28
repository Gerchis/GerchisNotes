/**
 * Filtro de la lista por una categoría (`#trabajo`) o una persona (`[@Ana]`): qué filas se ven
 * y qué se añade a una tarea nueva para que se vea.
 */
import { sameName, titleSegments, type Mark, type Tags } from "./taskTags.ts";
import type { Row, TreeTask } from "./taskTree.ts";

/** «#trabajo» o «@Ana», como en el título. */
export const markText = ({ kind, name }: Mark) => (kind === "category" ? "#" : "@") + name;

export const sameMark = (a: Mark | null, b: Mark) => !!a && a.kind === b.kind && sameName(a.name, b.name);

export const matches = (tags: Tags, { kind, name }: Mark) =>
  ((kind === "category" ? tags.categories : tags.people) ?? []).some((n) => sameName(n, name));

export interface FilteredRow<T> extends Row<T> {
  /** Coincide con el filtro o es subtarea de una que coincide. Si no, solo da contexto. */
  direct: boolean;
}

/**
 * Las filas que se ven, en el mismo orden: las que coinciden, sus descendientes y sus antecesoras.
 * Las de `keep` se ven siempre, con sus antecesoras: son las que se están editando. Lo que hay en
 * cada fila (profundidad, si tiene subtareas) sigue siendo lo de la lista entera.
 */
export function filterRows<T extends TreeTask & { tags: Tags }>(
  rows: Row<T>[],
  filter: Mark | null,
  keep: ReadonlySet<number> = new Set(),
): FilteredRow<T>[] {
  if (!filter) return rows.map((row) => ({ ...row, direct: true }));
  const byId = new Map(rows.map(({ task }) => [task.id, task]));
  const direct = new Set<number>();
  const shown = new Set<number>();
  // Cada madre va antes que sus hijas.
  for (const { task } of rows) {
    if (matches(task.tags, filter) || (task.parentId !== null && direct.has(task.parentId))) direct.add(task.id);
    if (!direct.has(task.id) && !keep.has(task.id)) continue;
    for (let t: T | undefined = task; t && !shown.has(t.id); t = byId.get(t.parentId ?? NaN)) shown.add(t.id);
  }
  return rows.filter(({ task }) => shown.has(task.id)).map((row) => ({ ...row, direct: direct.has(row.task.id) }));
}

/** El texto con la etiqueta del filtro al final, si no la lleva ya. */
export function withMark(text: string, { kind, name }: Mark): string {
  if (kind === "person") {
    const tag = `[@${name}]`;
    return text.toLowerCase().includes(tag.toLowerCase()) ? text : `${text} ${tag}`;
  }
  const has = titleSegments(text, text.match(/https?:\/\/\S+/gi) ?? [], { categories: [name] }).some((s) => s.mark);
  return has ? text : `${text} #${name}`;
}
