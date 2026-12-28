import { useRef, useState } from "react";
import { t } from "../lib/i18n";
import { useOrientation } from "../lib/orientation";

/** Ancho mínimo de cada columna al repartir en horizontal, en píxeles. */
const MIN_WIDTH = 180;
/** Alto de la lista de tareas que se deja a la vista como mínimo: unas dos tareas. */
const MIN_LIST = 80;

const bottomSpace = (el: Element) => {
  const css = getComputedStyle(el);
  return (parseFloat(css.paddingBottom) || 0) + (parseFloat(css.marginBottom) || 0);
};

/**
 * Alto mínimo de las tareas: todo lo que no se desplaza (cabecera, avisos, campo de
 * añadir) más un trozo de lista. Se mide por posiciones, que siguen bien aunque algo desborde.
 */
function minTasksHeight(tasks: Element) {
  const top = tasks.getBoundingClientRect().top;
  const body = tasks.querySelector("#tasks-body");
  if (!body) return tasks.getBoundingClientRect().height;
  const bodyBox = body.getBoundingClientRect();
  const list = body.querySelector("ul");
  let height = bodyBox.bottom - top;
  if (list) {
    const listBox = list.getBoundingClientRect();
    height += Math.min(list.scrollHeight, MIN_LIST) - listBox.height;
  }
  return height + (parseFloat(getComputedStyle(tasks).paddingBottom) || 0);
}

/** Alto mínimo de la nota: cabecera y avisos más el alto mínimo del editor. */
function minNoteHeight(note: Element) {
  const editor = note.querySelector(".note-editor");
  if (!editor) return note.getBoundingClientRect().height;
  const css = getComputedStyle(editor);
  return (
    editor.getBoundingClientRect().top -
    note.getBoundingClientRect().top +
    (parseFloat(css.minHeight) || 0) +
    bottomSpace(editor)
  );
}
/** Paso de las flechas del teclado. */
const KEY_STEP = 0.05;
export const EVEN_SPLIT = 0.5;

interface Props {
  /** Parte del espacio para las tareas, de 0 a 1; la nota se queda el resto. */
  split: number;
  onChange: (split: number) => void;
}

/**
 * Asa entre las tareas (hermana anterior) y la nota (hermana siguiente) que reparte el
 * espacio entre ellas: arriba y abajo en vertical, a los lados en horizontal. Doble clic
 * vuelve a mitad y mitad.
 */
export function Splitter({ split, onChange }: Props) {
  const orientation = useOrientation();
  const vertical = orientation === "vertical";
  const [dragging, setDragging] = useState(false);
  const handle = useRef<HTMLDivElement>(null);

  /**
   * En el eje del reparto: dónde empiezan las tareas, cuánto miden, cuánto miden las dos
   * secciones juntas y lo mínimo que necesita cada una para no desbordar.
   */
  function measure() {
    const tasksEl = handle.current?.previousElementSibling;
    const noteEl = handle.current?.nextElementSibling;
    if (!tasksEl || !noteEl) return null;
    const tasks = tasksEl.getBoundingClientRect();
    const note = noteEl.getBoundingClientRect();
    return vertical
      ? {
          start: tasks.top,
          tasks: tasks.height,
          total: tasks.height + note.height,
          minTasks: minTasksHeight(tasksEl),
          minNote: minNoteHeight(noteEl),
        }
      : {
          start: tasks.left,
          tasks: tasks.width,
          total: tasks.width + note.width,
          minTasks: MIN_WIDTH,
          minNote: MIN_WIDTH,
        };
  }

  type Box = NonNullable<ReturnType<typeof measure>>;

  /** Reparto con `size` píxeles para las tareas, sin dejar ninguna sección por debajo de su mínimo. */
  function splitFor(size: number, { total, minTasks, minNote }: Box) {
    // Si no caben las dos, cada una se queda en proporción a lo que necesita.
    if (total < minTasks + minNote) return minTasks / (minTasks + minNote);
    return Math.min(Math.max(size, minTasks), total - minNote) / total;
  }

  function startDrag(e: React.PointerEvent<HTMLDivElement>) {
    const box = measure();
    if (e.button !== 0 || !box) return;
    // Sin esto el navegador selecciona texto mientras se arrastra.
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    // Lo que separa el puntero del final de las tareas se mantiene: el asa no salta.
    const pointer = (ev: { clientX: number; clientY: number }) => (vertical ? ev.clientY : ev.clientX);
    const grab = pointer(e) - (box.start + box.tasks);
    const target = e.currentTarget;
    setDragging(true);

    const onMove = (ev: PointerEvent) => onChange(splitFor(pointer(ev) - grab - box.start, box));
    const finish = () => {
      target.removeEventListener("pointermove", onMove);
      target.removeEventListener("pointerup", finish);
      target.removeEventListener("pointercancel", finish);
      setDragging(false);
    };
    target.addEventListener("pointermove", onMove);
    target.addEventListener("pointerup", finish);
    target.addEventListener("pointercancel", finish);
  }

  function onKeyDown(e: React.KeyboardEvent) {
    const box = measure();
    if (!box) return;
    const less = vertical ? "ArrowUp" : "ArrowLeft";
    const more = vertical ? "ArrowDown" : "ArrowRight";
    let next: number;
    if (e.key === less) next = split - KEY_STEP;
    else if (e.key === more) next = split + KEY_STEP;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = 1;
    else if (e.key === "Enter") next = EVEN_SPLIT;
    else return;
    e.preventDefault();
    onChange(splitFor(next * box.total, box));
  }

  const tasks = Math.round(split * 100);

  return (
    <div
      ref={handle}
      className="splitter"
      role="separator"
      tabIndex={0}
      // El asa es una línea a lo ancho cuando las secciones van una encima de otra.
      aria-orientation={vertical ? "horizontal" : "vertical"}
      aria-label={t("split.label")}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={tasks}
      aria-valuetext={t("split.value", { tasks, note: 100 - tasks })}
      title={t("split.hint")}
      data-dragging={dragging || undefined}
      onPointerDown={startDrag}
      onDoubleClick={() => onChange(EVEN_SPLIT)}
      onKeyDown={onKeyDown}
    />
  );
}
