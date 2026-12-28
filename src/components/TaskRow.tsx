import { useEffect, useRef, useState } from "react";
import type { Task } from "../lib/api";
import type { ClockFormat } from "../lib/clock";
import { t } from "../lib/i18n";
import { afterPress } from "../lib/press";
import { hasTags, type Mark } from "../lib/taskTags";
import type { TimerAction } from "../lib/taskTimer";
import type { Place, Row } from "../lib/taskTree";
import { Close, Grip, Repeat } from "./icons";
import { TaskView } from "./TaskView";

interface RowProps {
  row: Row<Task>;
  /** Fijada arriba como madre de lo que se ve, a esta distancia del borde. */
  pinnedAt?: number;
  /** Desplazamiento mientras se arrastra esta fila o una de sus antecesoras. */
  lifted?: number;
  drop?: { place: Place; nests: boolean };
  /** Hora actual, para resaltar la de la tarea; `null` si no toca (otros días y completadas). */
  now: Temporal.PlainTime | null;
  clockFormat: ClockFormat;
  /** El filtro de la lista, si hay. Con él no se mueven las tareas. */
  filter: Mark | null;
  /** Con un filtro, solo se ve porque una subtarea suya coincide: no se puede eliminar. */
  context?: boolean;
  onFilter: (mark: Mark) => void;
  /** La fila entra o sale de la edición, y cambia de alto en el mismo render. */
  onEditing: (id: number, on: boolean) => void;
  /** `baseText`: el texto que había al empezar el cambio (ver `api.updateTask`). */
  onUpdate: (task: Task, baseText: string) => void;
  onTimer: (id: number, action: TimerAction) => void;
  onRemove: (id: number) => void;
  onDragStart: (e: React.PointerEvent<HTMLButtonElement>, id: number) => void;
  onMoveKey: (e: React.KeyboardEvent, id: number) => void;
}

/**
 * Una tarea. Con etiquetas o enlaces tiene dos vistas: sin foco, el título y las etiquetas
 * (`TaskView`), con el `<textarea>` encima, transparente; al editar, solo el `<textarea>` con el
 * texto entero. No se desmonta nunca: de él dependen el tabulador, volver a la madre tras una
 * subtarea y el `blur` que guarda antes de arrastrar.
 */
export function TaskRow({
  row,
  pinnedAt,
  lifted,
  drop,
  now,
  clockFormat,
  filter,
  context,
  onFilter,
  onEditing,
  onUpdate,
  onTimer,
  onRemove,
  onDragStart,
  onMoveKey,
}: RowProps) {
  const { task, depth, hasChildren } = row;
  /**
   * Lo que se está escribiendo; `null` si no se edita. Mientras tanto no se mira `task.text`, que
   * puede cambiar solo: una cuenta atrás que llega a cero, o la CLI.
   */
  const [draft, setDraft] = useState<string | null>(null);
  /** El texto que había al empezar a editar. */
  const base = useRef(task.text);
  const text = draft ?? task.text;

  // «En curso» no existe como atributo HTML: se pinta con `indeterminate`.
  const checkbox = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (checkbox.current) checkbox.current.indeterminate = task.inProgress;
  }, [task.inProgress]);

  const field = useRef<HTMLTextAreaElement>(null);
  const focused = useRef(false);
  const [editing, setEditing] = useState(false);
  const viewing = hasTags(task.tags) && !editing;

  function edit(on: boolean) {
    focused.current = on;
    const apply = () => {
      if (focused.current !== on) return;
      setEditing(on);
      onEditing(task.id, on);
    };
    // Al salir pulsando en otro sitio, la fila encoge después del clic, para que no se pierda.
    if (on) apply();
    else afterPress(apply);
  }

  /** El punto pulsado no es el mismo carácter en las dos vistas: el cursor va al final. */
  function editFromView(e: React.MouseEvent) {
    if (!viewing || !field.current || (e.target as Element).closest("button")) return;
    e.preventDefault();
    field.current.focus();
    field.current.setSelectionRange(text.length, text.length);
  }

  const baseText = () => (draft === null ? task.text : base.current);

  /** Cambia el estado, con lo que haya a medio escribir. */
  const setState = (state: Pick<Task, "done" | "inProgress">) =>
    onUpdate({ ...task, text: text.trim() || task.text, ...state }, baseText());

  /**
   * Guarda solo si el usuario ha cambiado algo: el texto puede ser otro que el del principio sin
   * que él lo haya tocado. Vaciarlo no borra la tarea: se queda como estaba.
   */
  const commit = () => {
    const next = text.trim();
    if (next && next !== base.current) onUpdate({ ...task, text: next }, base.current);
    setDraft(null);
  };

  const style = { "--depth": depth } as React.CSSProperties;
  if (lifted !== undefined) style.translate = `0 ${lifted}px`;
  if (pinnedAt !== undefined) style.top = `${pinnedAt}px`;

  return (
    <li
      data-id={task.id}
      aria-level={depth + 1}
      style={style}
      data-pinned={pinnedAt !== undefined || undefined}
      data-done={task.done || undefined}
      data-progress={task.inProgress || undefined}
      data-recurrence={task.recurrence ?? undefined}
      data-timer={(task.timer && task.timer.state !== "idle") || undefined}
      data-lifted={lifted !== undefined || undefined}
      data-context={context || undefined}
      data-drop={drop?.place}
      data-drop-nests={drop?.nests || undefined}
    >
      <button
        type="button"
        className="drag-handle"
        aria-label={t("tasks.move", { text: task.text })}
        aria-keyshortcuts="ArrowUp ArrowDown ArrowLeft ArrowRight"
        disabled={filter !== null}
        title={t(filter ? "tasks.moveFiltered" : "tasks.moveHint")}
        onPointerDown={(e) => onDragStart(e, task.id)}
        onKeyDown={(e) => onMoveKey(e, task.id)}
      >
        <Grip />
      </button>
      <input
        ref={checkbox}
        type="checkbox"
        checked={task.done}
        aria-label={t("tasks.complete", { text: task.text })}
        title={t("tasks.progressHint")}
        onChange={(e) => setState({ done: e.target.checked, inProgress: false })}
        // Clic derecho alterna «en curso»; sobre una tarea hecha, la reabre en curso.
        onContextMenu={(e) => {
          e.preventDefault();
          setState({ done: false, inProgress: !task.inProgress });
        }}
      />
      <div className="task-text" data-viewing={viewing || undefined} onMouseDown={editFromView}>
        {viewing && (
          <TaskView
            title={task.title}
            tags={task.tags}
            now={now}
            format={clockFormat}
            repeated
            timer={task.timer}
            done={task.done}
            filter={filter}
            onFilter={onFilter}
            onTimer={task.done ? undefined : (action) => onTimer(task.id, action)}
          />
        )}
        <textarea
          ref={field}
          rows={1}
          value={text}
          aria-label={t("tasks.text")}
          // Una tarea es una sola línea, también al pegar.
          onChange={(e) => setDraft(e.target.value.replace(/\s*\n\s*/g, " "))}
          onFocus={() => {
            base.current = task.text;
            setDraft(task.text);
            edit(true);
          }}
          onBlur={() => {
            commit();
            edit(false);
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === "Enter") {
              e.preventDefault();
              e.currentTarget.blur();
            } else if (e.key === "Escape") {
              setDraft(base.current);
            }
          }}
        />
      </div>
      {task.recurrence && (
        <span className="recurrence" role="img" aria-label={t(`tasks.repeats.${task.recurrence}`)} title={t(`tasks.repeats.${task.recurrence}`)}>
          <Repeat />
        </span>
      )}
      {context ? (
        // Se llevaría también las subtareas que el filtro oculta. El hueco conserva la alineación.
        <span className="planned-button" aria-hidden="true" />
      ) : (
        <button
          type="button"
          className="icon-button"
          aria-label={t(hasChildren ? "tasks.deleteWithSubtasks" : "tasks.delete", { text: task.text })}
          onClick={() => onRemove(task.id)}
        >
          <Close />
        </button>
      )}
    </li>
  );
}
