import { invoke } from "@tauri-apps/api/core";
import type { Tags } from "./taskTags";
import type { TimerAction } from "./taskTimer";

/** Cada cuánto se repite una tarea recursiva. */
export type Frequency = "daily" | "weekly" | "monthly";

export const FREQUENCIES: readonly Frequency[] = ["daily", "weekly", "monthly"];

/** Cómo va el temporizador de una tarea, en segundos, en el momento de la respuesta. */
export interface TaskTimer {
  state: "idle" | "running" | "paused";
  elapsed: number;
  /** Negativo al pasar de cero; falta en un cronómetro. */
  remaining?: number;
  /** Solo en marcha: cuándo habría empezado sin pausas (ahora − `runningSince` = transcurrido). */
  runningSince?: string;
}

export interface Task {
  id: number;
  date: string;
  text: string;
  /** `text` sin las etiquetas entre corchetes; los enlaces se quedan. Puede estar vacío. */
  title: string;
  tags: Tags;
  done: boolean;
  /** En curso. Nunca a la vez que `done`. */
  inProgress: boolean;
  /** Tarea madre, del mismo día; `null` en el primer nivel. */
  parentId: number | null;
  /** Orden entre las hermanas. */
  position: number;
  /** Frecuencia si es recursiva, `null` si no. */
  recurrence: Frequency | null;
  /** `null` si el texto no tiene temporizador. */
  timer: TaskTimer | null;
}

export interface DayMark {
  pending: number;
  done: number;
  note: boolean;
  /** Tareas recursivas previstas; solo en días posteriores a hoy. */
  planned: number;
}

/** Tarea recursiva prevista para un día futuro: todavía no existe y no se puede tocar. */
export interface Planned {
  /** Id de la regla, no de una tarea. */
  id: number;
  /** Madre entre las previstas; `null` en su primer nivel. */
  parentId: number | null;
  text: string;
  title: string;
  tags: Tags;
  frequency: Frequency;
  position: number;
}

/** Error de un comando de Rust: `message` en el idioma elegido, `code` para reconocerlo. */
interface CommandError {
  code: string;
  message: string;
}

const isCommandError = (e: unknown): e is CommandError =>
  typeof e === "object" && e !== null && "message" in e && "code" in e;

/** Texto para mostrar de un error, venga de un comando o no. */
export const errorText = (e: unknown) => (isCommandError(e) ? e.message : String(e));

/** Código del error de un comando (`duplicateTask`…; ver `lib.rs`), o `null`. */
export const errorCode = (e: unknown) => (isCommandError(e) ? e.code : null);

const pendingTasks = new Set<Promise<unknown>>();

function track<T>(write: Promise<T>): Promise<T> {
  pendingTasks.add(write);
  const done = () => void pendingTasks.delete(write);
  write.then(done, done);
  return write;
}

/** Espera a los cambios de tareas en curso. Los fallos los muestra quien los pidió. */
export const tasksSettled = () => Promise.allSettled(pendingTasks);

export const api = {
  readNote: (date: string) => invoke<string | null>("read_note", { date }),
  /** `false` si el archivo ha cambiado en disco respecto a `base`; en ese caso no escribe. */
  writeNote: (date: string, content: string, base: string | null) =>
    invoke<boolean>("write_note", { date, content, base }),
  /**
   * Texto inicial de una nota que aún no existe, del hook `note.template`; `null` sin hook,
   * si falla (se apunta en `hooks.log`) o si la nota ya existe. No crea la nota.
   */
  noteTemplate: (date: string) => invoke<string | null>("note_template", { date }),
  listTasks: (date: string) => invoke<Task[]>("list_tasks", { date }),
  /** Al final del primer nivel, o de las hijas de `parentId`. */
  addTask: (date: string, text: string, parentId: number | null = null) =>
    track(invoke<Task>("add_task", { date, text, parentId })),
  /**
   * Devuelve la tarea guardada, con el título y las etiquetas de su texto. El texto puede ser
   * otro: al completarla, Rust escribe el tiempo transcurrido de su temporizador. `baseText` es
   * el que había al empezar a editar: si el usuario no cambió el tiempo, Rust conserva el que se
   * haya escrito mientras tanto.
   */
  updateTask: ({ id, text, done, inProgress }: Task, baseText: string) =>
    track(invoke<Task>("update_task", { id, text, baseText, done, inProgress })),
  /** Iniciar un temporizador pausa el que hubiera en marcha, que puede ser de otra tarea. */
  setTimer: (id: number, action: TimerAction) => track(invoke<Task>("set_timer", { id, action })),
  /** Hija de `parentId` (`null`, primer nivel) en la posición `index` entre sus hermanas. */
  moveTask: (id: number, parentId: number | null, index: number) =>
    track(invoke<void>("move_task", { id, parentId, index })),
  /** Elimina también sus subtareas. */
  deleteTask: (id: number) => track(invoke<void>("delete_task", { id })),
  /** Pasa las tareas sin completar de `from` a `to` y devuelve cuántas. */
  importPendingTasks: (from: string, to: string) =>
    track(invoke<number>("import_pending_tasks", { from, to })),
  /** Hace recursiva la tarea, con sus hijas y sus madres, y crea las copias de `today` que tocan. */
  setRecurrence: (id: number, frequency: Frequency, today: string) =>
    track(invoke<void>("set_recurrence", { id, frequency, today })),
  /** Deja de repetir la tarea y sus hijas recursivas; las copias que ya existen se quedan. */
  cancelRecurrence: (id: number) => track(invoke<void>("cancel_recurrence", { id })),
  /** Como `cancelRecurrence`, desde una tarea prevista: `rule` es su id. */
  cancelPlannedRecurrence: (rule: number) => track(invoke<void>("cancel_planned_recurrence", { rule })),
  /** Tras guardar al dejar el día o al ocultarse: los hooks reciben ya el `note.saved` que esperaba. */
  settleNoteEvents: () => invoke<void>("settle_note_events"),
  quit: () => invoke<void>("quit"),
  cancelQuit: () => invoke<void>("cancel_quit"),
  /** `today` decide desde qué día se cuentan las tareas recursivas previstas. */
  dayMarks: (from: string, to: string, today: string) =>
    invoke<Record<string, DayMark>>("day_marks", { from, to, today }),
  /** Tareas recursivas previstas para `date`, si es posterior a `today`. */
  previewRecurringTasks: (date: string, today: string) =>
    invoke<Planned[]>("preview_recurring_tasks", { date, today }),
};
