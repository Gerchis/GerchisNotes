import { Fragment, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorCode,
  errorText,
  FREQUENCIES,
  tasksSettled,
  type Frequency,
  type Planned,
  type Task,
} from "../lib/api";
import { useClockFormat, useMinute } from "../lib/clock";
import { today } from "../lib/dates";
import { t, tn } from "../lib/i18n";
import {
  applyMove,
  dropAtEnd,
  dropTarget,
  flatten,
  isSamePlace,
  keyTarget,
  startAncestors,
  subtree,
  type Drop,
  type Place,
  type Row,
} from "../lib/taskTree";
import { filterRows, markText, matches, sameMark, withMark } from "../lib/taskFilter";
import { hasTags, keptTags, type Mark } from "../lib/taskTags";
import { pendingTotal, reachedZero, stopTimer, totalText, type TimerAction } from "../lib/taskTimer";
import { Close, Plus, Repeat } from "./icons";
import { PanelToggle } from "./PanelToggle";
import { TaskRow } from "./TaskRow";
import { TaskView } from "./TaskView";

/** Tiempo que se ve el aviso de tarea repetida. */
const DUPLICATE_ALERT_MS = 4000;
/** Duración del desvanecido; igual que la transición de `.alert` en `App.css`. */
const ALERT_FADE_MS = 400;
/** Cada cuánto se vuelve a intentar una recarga pedida desde fuera durante un arrastre. */
const EXTERNAL_RETRY_MS = 300;

interface Props {
  open: boolean;
  onToggle: () => void;
  date: string;
  onChanged: () => void;
  /** Hoy, `AAAA-MM-DD`. En los días posteriores se muestran las tareas recursivas previstas. */
  today: string;
  /** Se ha pedido el cursor en «Añadir tarea» (atajo de teclado). */
  focusRequested: boolean;
  onFocused: () => void;
}

/** Fila bajo el puntero y dónde se soltaría, o `end`: debajo de la última, al final del primer nivel. */
type Hint = { id: number; place: Place } | { end: true };

interface Drag {
  id: number;
  /** La tarea arrastrada y sus descendientes, que se mueven con ella. */
  ids: Set<number>;
  /** Desplazamiento vertical desde donde empezó, en píxeles. */
  dy: number;
  hint: Hint | null;
}

/** Madres fijadas arriba de la lista: distancia al borde de cada una y alto que ocupan juntas. */
interface Pinned {
  tops: Map<number, number>;
  height: number;
}

const NOTHING_PINNED: Pinned = { tops: new Map(), height: 0 };

/** Píxeles que hay que mover el puntero para empezar a arrastrar. */
const DRAG_THRESHOLD = 4;
/** Franja junto al borde de la lista que la desplaza al arrastrar. */
const SCROLL_EDGE = 24;
const MOVE_KEYS = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];

/** Se monta con `key={date}`: cada instancia pertenece a un solo día. */
export function TaskList({
  open,
  onToggle,
  date,
  onChanged,
  today: todayDate,
  focusRequested,
  onFocused,
}: Props) {
  const [tasks, setTasks] = useState<Task[] | null>(null);
  /** Tareas recursivas previstas para este día, si es futuro. Solo se muestran. */
  const [planned, setPlanned] = useState<Planned[]>([]);
  const latestPlanned = useRef(planned);
  latestPlanned.current = planned;
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  /** El error es el aviso de tarea repetida, que se va solo. */
  const [transient, setTransient] = useState(false);
  const fail = (e: unknown) => {
    setError(errorText(e));
    setTransient(errorCode(e) === "duplicateTask");
  };
  const [drag, setDrag] = useState<Drag | null>(null);
  const [announcement, setAnnouncement] = useState("");
  /** Madre de la subtarea que se está escribiendo, pedida desde el menú contextual. */
  const [subtaskOf, setSubtaskOf] = useState<number | null>(null);
  /** Categoría o persona pulsada: solo se ven sus tareas. No se guarda, y se va con el día. */
  const [filter, setFilter] = useState<Mark | null>(null);
  /** Las filas que se editan, que el filtro no oculta: se perdería lo escrito. */
  const [editing, setEditing] = useState<ReadonlySet<number>>(new Set());
  const adding = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  // Los manejadores del arrastre viven fuera del render: leen siempre la lista actual.
  const latest = useRef(tasks);
  latest.current = tasks;
  /** Los movimientos se envían de uno en uno, en el orden en que se hicieron. */
  const moves = useRef<Promise<unknown>>(Promise.resolve());
  /** Asa que recupera el foco tras moverla con el teclado. */
  const refocus = useRef<number | null>(null);
  /** Termina un arrastre a medias si el componente se desmonta. */
  const cancelDrag = useRef<(() => void) | null>(null);

  // Espera a que la sección esté desplegada: un campo oculto no recibe el foco.
  useEffect(() => {
    if (!focusRequested || !open) return;
    input.current?.focus();
    onFocused();
  }, [focusRequested, open, onFocused]);

  /** Cuántos cambios se han hecho en pantalla, para no taparlos con una lista leída antes. */
  const changes = useRef(0);
  const load = async (): Promise<void> => {
    const seen = changes.current;
    try {
      const [list, preview] = await Promise.all([
        api.listTasks(date),
        date > todayDate ? api.previewRecurringTasks(date, todayDate) : Promise.resolve([]),
      ]);
      if (seen !== changes.current) {
        // Por ejemplo, se ha guardado un texto justo al llegar a cero su cuenta atrás.
        await tasksSettled();
        return load();
      }
      const expired = reachedZero(latest.current ?? [], list);
      setTasks(list);
      setPlanned(preview);
      setError("");
      if (expired.length > 0) {
        setAnnouncement(expired.map((task) => t("tasks.timerZero", { text: task.title || task.text })).join(". "));
      }
    } catch (e) {
      fail(e);
    }
  };

  useEffect(() => void load(), [date, todayDate]);

  // El aviso de tarea repetida (de `lib.rs`) solo informa: se desvanece y se va solo.
  const [fading, setFading] = useState(false);
  useEffect(() => {
    setFading(false);
    if (!error || !transient) return;
    const fade = window.setTimeout(() => setFading(true), DUPLICATE_ALERT_MS);
    const clear = window.setTimeout(() => setError(""), DUPLICATE_ALERT_MS + ALERT_FADE_MS);
    return () => {
      window.clearTimeout(fade);
      window.clearTimeout(clear);
    };
  }, [error, transient]);
  useEffect(() => () => cancelDrag.current?.(), []);

  // «Nueva subtarea» del menú contextual nativo (`context_menu.rs`).
  useEffect(() => {
    const off = listen<number>("subtask-requested", ({ payload }) => {
      if (latest.current?.some((t) => t.id === payload)) setSubtaskOf(payload);
    });
    return () => void off.then((f) => f());
  }, []);

  // «Repetir» y «Dejar de repetir» del menú contextual nativo, sobre una tarea.
  const repeat = useRef<(id: number, frequency: Frequency | null) => void>(() => {});
  repeat.current = (id, frequency) => {
    const task = latest.current?.find((t) => t.id === id);
    if (!task) return;
    (document.activeElement as HTMLElement | null)?.blur();
    void run(async () => {
      await moves.current;
      await tasksSettled();
      if (frequency) await api.setRecurrence(id, frequency, today().toString());
      else await api.cancelRecurrence(id);
      await load();
      setAnnouncement(
        frequency
          ? `${task.text}: ${t(`tasks.repeats.${frequency}`)}`
          : t("tasks.repeatStopped", { text: task.text }),
      );
    });
  };
  // «Dejar de repetir» sobre una tarea prevista: solo se conoce su regla.
  const stopPlanned = useRef<(rule: number) => void>(() => {});
  stopPlanned.current = (rule) => {
    const item = latestPlanned.current.find((p) => p.id === rule);
    if (!item) return;
    (document.activeElement as HTMLElement | null)?.blur();
    void run(async () => {
      await moves.current;
      await tasksSettled();
      await api.cancelPlannedRecurrence(rule);
      await load();
      setAnnouncement(t("tasks.repeatStopped", { text: item.text }));
    });
  };
  // «Reiniciar temporizador» del menú contextual nativo.
  const resetTimer = useRef<(id: number) => void>(() => {});
  resetTimer.current = (id) => {
    if (!latest.current?.some((t) => t.id === id)) return;
    (document.activeElement as HTMLElement | null)?.blur();
    setTimer(id, "reset");
  };
  useEffect(() => {
    const offs = [
      listen<number>("planned-cancel-requested", ({ payload }) => stopPlanned.current(payload)),
      listen<{ id: number; frequency: string }>("recurrence-requested", ({ payload }) => {
        const frequency = FREQUENCIES.find((f) => f === payload.frequency);
        if (frequency) repeat.current(payload.id, frequency);
      }),
      listen<number>("recurrence-cancel-requested", ({ payload }) => repeat.current(payload, null)),
      listen<number>("timer-reset-requested", ({ payload }) => resetTimer.current(payload)),
    ];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, []);

  // «Importar tareas incompletas» del menú contextual, sobre un día del calendario:
  // sus pendientes pasan a este día.
  const importFrom = useRef<(from: string) => void>(() => {});
  importFrom.current = (from) => {
    if (from === date) return;
    // Confirma una edición a medias y espera a los movimientos ya enviados.
    (document.activeElement as HTMLElement | null)?.blur();
    void run(async () => {
      await moves.current;
      await tasksSettled();
      const count = await api.importPendingTasks(from, date);
      await load();
      setAnnouncement(tn("tasks.imported", count));
    });
  };
  useEffect(() => {
    const off = listen<string>("import-requested", ({ payload }) => importFrom.current(payload));
    return () => void off.then((f) => f());
  }, []);

  // Cambios que no vienen de la interfaz (la API, `ops.rs`): se recarga si tocan este día.
  // `date: null` es que puede haber cambiado cualquiera (al activar o cancelar una recurrencia).
  const external = useRef<() => void>(() => {});
  external.current = () => {
    // En mitad de un arrastre no: se espera a que termine.
    if (cancelDrag.current) {
      window.setTimeout(() => external.current(), EXTERNAL_RETRY_MS);
      return;
    }
    void (async () => {
      await moves.current;
      await tasksSettled();
      await load();
    })();
  };
  useEffect(() => {
    const off = listen<{ date: string | null }>("tasks-changed", ({ payload }) => {
      if (payload.date === null || payload.date === date) external.current();
    });
    return () => void off.then((f) => f());
  }, [date]);

  useEffect(() => {
    const id = refocus.current;
    if (id === null) return;
    refocus.current = null;
    list.current?.querySelector<HTMLElement>(`li[data-id="${id}"] .drag-handle`)?.focus();
  }, [tasks]);

  /** Ejecuta un cambio; si falla, avisa y vuelve a lo que hay guardado. */
  async function run(action: () => Promise<unknown>) {
    try {
      await action();
      setError("");
      onChanged();
      return true;
    } catch (e) {
      await load();
      fail(e);
      return false;
    }
  }

  async function add(e: React.FormEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || adding.current) return;
    adding.current = true;
    await run(async () => {
      // Sin la etiqueta del filtro no se vería.
      const task = await api.addTask(date, filter ? withMark(text, filter) : text);
      changes.current++;
      setTasks((list) => [...(list ?? []).filter((t) => t.id !== task.id), task]);
      setDraft("");
    });
    adding.current = false;
  }

  /** Crea una subtarea al final de las hijas de `parent`. */
  function addSubtask(parent: number, text: string) {
    return run(async () => {
      const seen = rows.some((r) => r.task.id === parent && r.direct);
      const task = await api.addTask(date, filter && !seen ? withMark(text, filter) : text, parent);
      changes.current++;
      setTasks((list) => [...(list ?? []).filter((t) => t.id !== task.id), task]);
    });
  }

  /** Cierra la subtarea en borrador; con `refocus`, vuelve a la madre. */
  function closeSubtask(refocus: boolean) {
    const parent = subtaskOf;
    setSubtaskOf(null);
    if (refocus && parent !== null) {
      list.current?.querySelector<HTMLElement>(`li[data-id="${parent}"] textarea`)?.focus();
    }
  }

  /**
   * El cambio se ve al momento, pero un texto nuevo no se sabe analizar aquí: se muestra tal
   * cual hasta que Rust devuelve la tarea con sus etiquetas.
   */
  function update(change: Task, baseText: string) {
    changes.current++;
    // Al dejar de estar en curso se para: la cuenta no sigue mientras Rust contesta.
    if (change.timer && !change.inProgress) change = { ...change, timer: stopTimer(change.timer, Date.now()) };
    setTasks((list) => {
      if (!list) return null;
      const old = list.find((t) => t.id === change.id);
      const task = old?.text === change.text ? change : { ...change, title: change.text, tags: keptTags(old?.tags ?? {}) };
      const finished = task.done && !old?.done;
      const next = list.map((t) => (t.id === task.id ? task : t));
      // Completar una subtarea pone en curso a su madre si no está hecha.
      return finished ? startAncestors(next, task.id) : next;
    });
    void run(async () => {
      const { id, text, title, tags, timer } = await api.updateTask(change, baseText);
      // Si el texto ya es otro, valdrá la respuesta de ese otro cambio. El que llega puede llevar
      // el tiempo de un temporizador, escrito al completar la tarea.
      setTasks(
        (list) =>
          list &&
          list.map((t) => (t.id === id && t.text === change.text ? { ...t, text, title, tags, timer } : t)),
      );
    });
  }

  /** Se recarga la lista: iniciar uno puede haber pausado el de otra tarea. */
  function setTimer(id: number, action: TimerAction) {
    void run(async () => {
      await tasksSettled();
      await api.setTimer(id, action);
      await load();
    });
  }

  function remove(id: number) {
    void run(async () => {
      await api.deleteTask(id);
      changes.current++;
      setTasks((list) => {
        if (!list) return null;
        const gone = subtree(list, id);
        return list.filter((t) => !gone.has(t.id));
      });
    });
    input.current?.focus();
  }

  /** Mueve en pantalla al momento y guarda después. */
  function move(id: number, drop: Drop) {
    const current = latest.current;
    if (!current || isSamePlace(current, id, drop)) return;
    const next = applyMove(current, id, drop);
    changes.current++;
    latest.current = next;
    setTasks(next);
    const rows = flatten(next);
    const row = rows.find((r) => r.task.id === id)!;
    const siblings = next.filter((t) => t.parentId === drop.parent).length;
    setAnnouncement(
      t("tasks.moved", {
        text: row.task.text,
        level: row.depth === 0 ? t("tasks.topLevel") : t("tasks.level", { level: row.depth + 1 }),
        index: drop.index + 1,
        total: siblings,
      }),
    );
    moves.current = moves.current.then(() => run(() => api.moveTask(id, drop.parent, drop.index)));
  }

  function moveByKey(e: React.KeyboardEvent, id: number) {
    if (!MOVE_KEYS.includes(e.key) || !latest.current) return;
    e.preventDefault();
    const drop = keyTarget(latest.current, id, e.key);
    if (!drop) return;
    refocus.current = id;
    move(id, drop);
  }

  function startDrag(e: React.PointerEvent<HTMLButtonElement>, id: number) {
    const ul = list.current;
    if (e.button !== 0 || !ul || !latest.current) return;
    // Sin esto el navegador selecciona texto mientras se arrastra.
    e.preventDefault();
    // No se enfoca el asa: con el ratón no debe verse el anillo de foco. Basta con
    // quitar el foco de donde esté, para que un texto a medio editar se guarde.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    e.currentTarget.setPointerCapture(e.pointerId);

    const ids = subtree(latest.current, id);
    const startY = e.clientY;
    const startScroll = ul.scrollTop;
    let y = startY;
    let active = false;
    let hint: Hint | null = null;
    let frame = 0;

    const hitTest = (): Hint | null => {
      const rows = [...ul.querySelectorAll<HTMLElement>("li[data-id]")].filter(
        (li) => !ids.has(Number(li.dataset.id)),
      );
      for (const li of rows) {
        const r = li.getBoundingClientRect();
        const over = Number(li.dataset.id);
        // En el hueco de encima: entre la anterior y esta.
        if (y < r.top) return { id: over, place: "before" };
        if (y <= r.bottom) {
          const at = (y - r.top) / r.height;
          return { id: over, place: at < 0.3 ? "before" : at > 0.7 ? "after" : "inside" };
        }
      }
      return rows.length > 0 ? { end: true } : null;
    };

    const refresh = () => {
      hint = hitTest();
      setDrag({ id, ids, dy: y - startY + ul.scrollTop - startScroll, hint });
    };

    // Cerca del borde de la lista, la desplaza mientras el puntero siga ahí.
    const autoScroll = () => {
      const r = ul.getBoundingClientRect();
      const over = y < r.top + SCROLL_EDGE ? y - r.top - SCROLL_EDGE : y > r.bottom - SCROLL_EDGE ? y - r.bottom + SCROLL_EDGE : 0;
      if (over !== 0) {
        const before = ul.scrollTop;
        ul.scrollTop += Math.sign(over) * Math.min(12, Math.ceil(Math.abs(over) / 3));
        if (ul.scrollTop !== before) refresh();
      }
      frame = requestAnimationFrame(autoScroll);
    };

    const onMove = (ev: PointerEvent) => {
      y = ev.clientY;
      if (!active) {
        if (Math.abs(y - startY) < DRAG_THRESHOLD) return;
        active = true;
        frame = requestAnimationFrame(autoScroll);
      }
      refresh();
    };

    const finish = (commit: boolean) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKey, true);
      cancelAnimationFrame(frame);
      cancelDrag.current = null;
      setDrag(null);
      const current = latest.current;
      if (!commit || !active || !hint || !current) return;
      const drop = "end" in hint ? dropAtEnd(current, id) : dropTarget(current, id, hint.id, hint.place);
      if (drop) move(id, drop);
    };
    const onUp = () => finish(true);
    const onCancel = () => finish(false);
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
      finish(false);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKey, true);
    cancelDrag.current = () => finish(false);
  }

  // Al desplazar, las madres de la primera tarea visible se quedan arriba para dar contexto.
  const [pinned, setPinned] = useState<Pinned>(NOTHING_PINNED);
  const pin = useRef(() => {});
  pin.current = () => {
    const ul = list.current;
    const current = latest.current;
    const show = (next: Pinned) =>
      setPinned((prev) =>
        prev.height === next.height &&
        prev.tops.size === next.tops.size &&
        [...next.tops].every(([id, top]) => prev.tops.get(id) === top)
          ? prev
          : next,
      );
    // Durante el arrastre cada fila ha de estar en su sitio.
    if (!ul || !current || drag) return show(NOTHING_PINNED);

    const css = getComputedStyle(ul);
    const gap = parseFloat(css.rowGap) || 0;
    const padTop = parseFloat(css.paddingTop) || 0;
    // Dónde estaría cada fila sin fijar, desde la primera: las fijadas se ven en otro sitio.
    const box = new Map<number, { top: number; height: number }>();
    const order: number[] = [];
    let y = 0;
    for (const li of ul.children) {
      if (!(li instanceof HTMLElement)) continue;
      const height = li.offsetHeight;
      if (li.dataset.id) {
        box.set(Number(li.dataset.id), { top: y, height });
        order.push(Number(li.dataset.id));
      }
      y += height + gap;
    }

    const parentOf = new Map(current.map((t) => [t.id, t.parentId]));
    const ancestors = (id: number) => {
      const chain: number[] = [];
      for (let p = parentOf.get(id); p != null && box.has(p); p = parentOf.get(p)) chain.unshift(p);
      return chain;
    };
    const heightOf = (chain: number[]) => chain.reduce((sum, id) => sum + box.get(id)!.height, 0);

    // La primera fila que asoma bajo las fijadas decide cuáles se fijan; se repite
    // porque fijar más madres tapa más filas.
    let chain: number[] = [];
    for (let pass = 0; pass < 4; pass++) {
      const edge = ul.scrollTop - padTop + heightOf(chain);
      const first = order.find((id) => {
        const b = box.get(id)!;
        return !chain.includes(id) && b.top + b.height > edge;
      });
      const next = first === undefined ? [] : ancestors(first);
      if (next.join() === chain.join()) break;
      chain = next;
    }

    // `top` cuenta desde dentro del relleno de la lista: la primera sube hasta el borde.
    const tops = new Map<number, number>();
    let top = -padTop;
    for (const id of chain) {
      tops.set(id, top);
      top += box.get(id)!.height;
    }
    show({ tops, height: heightOf(chain) });
  };

  // La hora de las tareas de hoy cambia de estado con el reloj.
  const minute = useMinute();
  const clockFormat = useClockFormat();
  // Cambia también el alto de la fila.
  const onEditing = (id: number, on: boolean) =>
    setEditing((ids) => {
      const next = new Set(ids);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  // El `ResizeObserver` de abajo no ve el alto de las filas, solo el de la lista.
  useLayoutEffect(() => pin.current(), [tasks, drag === null, subtaskOf, editing, filter, minute, clockFormat]);
  useEffect(() => {
    const ul = list.current;
    if (!ul) return;
    const observer = new ResizeObserver(() => pin.current());
    observer.observe(ul);
    return () => observer.disconnect();
  }, [tasks !== null && tasks.length + planned.length > 0]);

  const pending = tasks?.filter((t) => !t.done).length ?? 0;
  const total = tasks ? pendingTotal(tasks, Date.now()) : 0;
  const rows = filterRows(tasks ? flatten(tasks) : [], filter, editing);
  const plannedRows = filterRows(flatten(planned), filter);
  const filterText = filter && markText(filter);
  // El recuento de la barra es el del filtro; el de la cabecera, el del día.
  const filtered = filter ? rows.filter((r) => r.direct).map((r) => r.task) : [];
  const filteredPending = filtered.filter((t) => !t.done).length;
  const filteredTotal = pendingTotal(filtered, Date.now());
  const countText = (count: number) => (count === 0 ? t("tasks.allDone") : tn("tasks.pending", count));

  function clearFilter() {
    setFilter(null);
    setAnnouncement(t("tasks.filterCleared"));
  }
  function toggleFilter(mark: Mark) {
    if (sameMark(filter, mark)) return clearFilter();
    setFilter(mark);
    setAnnouncement(t("tasks.filtered", { filter: markText(mark) }));
  }
  // Se quita solo cuando ya no coincide ninguna.
  const orphan = filter !== null && tasks !== null && ![...tasks, ...planned].some((t) => matches(t.tags, filter));
  useEffect(() => {
    if (orphan) clearFilter();
  }, [orphan]);
  // Esc lo quita, salvo donde ya sirve para otra cosa: al escribir y al arrastrar.
  useEffect(() => {
    if (!filter) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
      const target = e.target as HTMLElement;
      if (target.isContentEditable || target.tagName === "TEXTAREA") return;
      if (target === input.current && input.current.value) return;
      clearFilter();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [filter]);
  const hint = drag?.hint ?? null;

  // El borrador va debajo de la última descendiente de su madre.
  const parentRow = rows.find((r) => r.task.id === subtaskOf);
  let draftAfter = -1;
  if (parentRow) {
    const family = subtree(tasks!, parentRow.task.id);
    rows.forEach((r, i) => family.has(r.task.id) && (draftAfter = i));
  }

  /** Indicador de destino para una fila, con la sangría que tendrá la tarea al soltarla. */
  function dropFor(row: Row<Task>) {
    if (!drag || !hint || "end" in hint || hint.id !== row.task.id) return undefined;
    // Después de una tarea con hijas, pasa a ser la primera de ellas.
    const nests =
      hint.place === "after" && tasks!.some((t) => t.parentId === row.task.id && t.id !== drag.id);
    return { place: hint.place, nests };
  }

  return (
    <section className="tasks" aria-labelledby="tasks-title">
      <div className="section-head">
        <h2 id="tasks-title">
          <PanelToggle open={open} controls="tasks-body" onToggle={onToggle}>
            {t("tasks.title")}
          </PanelToggle>
        </h2>
        <span className="status" role="status">
          {tasks && tasks.length > 0 &&
            countText(pending)}
          {/* Baja cada minuto con un temporizador en marcha: no se anuncia. */}
          {total > 0 && (
            <>
              {" · "}
              <span className="time-left" aria-live="off" title={t("tasks.timeLeft")}>
                {totalText(total)}
              </span>
            </>
          )}
        </span>
      </div>

      {error && (
        <p className="alert" role="alert" data-fading={fading || undefined}>
          {error}
        </p>
      )}

      <p className="visually-hidden" aria-live="polite">
        {announcement}
      </p>

      <div id="tasks-body" hidden={!open}>
        <form className="add-task" onSubmit={add}>
          <button type="submit" className="icon-button" aria-label={t("tasks.add")}>
            <Plus />
          </button>
          <input
            ref={input}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder={filterText ? t("tasks.addFiltered", { filter: filterText }) : t("tasks.addPlaceholder")}
            aria-label={filterText ? t("tasks.addFiltered", { filter: filterText }) : t("tasks.new")}
            autoComplete="off"
          />
        </form>

        {filterText && (
          <div className="task-filter">
            <span>
              <strong>{filterText}</strong>
              {/* En un día futuro pueden coincidir solo previstas. */}
              {filtered.length > 0 && ` · ${countText(filteredPending)}`}
              {filteredTotal > 0 && ` · ${totalText(filteredTotal)}`}
            </span>
            <button
              type="button"
              className="icon-button"
              aria-label={t("tasks.filterClear")}
              title={t("tasks.filterClear")}
              onClick={() => {
                clearFilter();
                input.current?.focus();
              }}
            >
              <Close />
            </button>
          </div>
        )}

        {(rows.length > 0 || plannedRows.length > 0) && (
          <ul
            ref={list}
            data-dragging={drag ? "" : undefined}
            data-drop-end={hint && "end" in hint ? "" : undefined}
            // Lo que recibe el foco no queda tapado por las madres fijadas.
            style={{ scrollPaddingTop: pinned.height }}
            onScroll={() => pin.current()}
          >
            {/* Previstas: arriba y en la misma lista, para desplazarse con las tareas. Sin
                `data-id`, para que el arrastre, el menú contextual y las madres fijadas las ignoren. */}
            {plannedRows.map(({ task, depth, direct }) => (
              <li
                key={`planned-${task.id}`}
                className="planned"
                data-rule={task.id}
                data-context={!direct || undefined}
                aria-level={depth + 1}
                aria-describedby="planned-hint"
                title={t("tasks.plannedHint")}
                style={{ "--depth": depth } as React.CSSProperties}
              >
                {/* Huecos del asa y del botón de eliminar: mismo tamaño y alineación que una tarea. */}
                <span className="planned-handle" aria-hidden="true" />
                <span className="planned-check" aria-hidden="true" />
                {hasTags(task.tags) ? (
                  <TaskView title={task.title} tags={task.tags} now={null} format={clockFormat} filter={filter} onFilter={toggleFilter} />
                ) : (
                  <span className="planned-text">{task.text}</span>
                )}
                <span
                  className="recurrence"
                  role="img"
                  aria-label={t(`tasks.repeats.${task.frequency}`)}
                  title={t(`tasks.repeats.${task.frequency}`)}
                >
                  <Repeat />
                </span>
                <span className="planned-button" aria-hidden="true" />
              </li>
            ))}
            {rows.map((row, i) => (
              <Fragment key={row.task.id}>
                <TaskRow
                  row={row}
                  pinnedAt={pinned.tops.get(row.task.id)}
                  lifted={drag?.ids.has(row.task.id) ? drag.dy : undefined}
                  drop={dropFor(row)}
                  now={date === todayDate && !row.task.done ? minute : null}
                  clockFormat={clockFormat}
                  filter={filter}
                  context={!row.direct}
                  onFilter={toggleFilter}
                  onEditing={onEditing}
                  onUpdate={update}
                  onTimer={setTimer}
                  onRemove={remove}
                  onDragStart={startDrag}
                  onMoveKey={moveByKey}
                />
                {i === draftAfter && parentRow && (
                  <SubtaskDraft
                    key={`draft-${parentRow.task.id}`}
                    parent={parentRow}
                    onAdd={(text) => addSubtask(parentRow.task.id, text)}
                    onClose={closeSubtask}
                  />
                )}
              </Fragment>
            ))}
          </ul>
        )}
        {plannedRows.length > 0 && (
          <p id="planned-hint" className="visually-hidden">
            {t("tasks.plannedHint")}
          </p>
        )}
      </div>
    </section>
  );
}

interface DraftProps {
  parent: Row<Task>;
  /** `false` si no se pudo guardar. */
  onAdd: (text: string) => Promise<boolean>;
  /** `refocus`: devolver el foco a la madre. */
  onClose: (refocus: boolean) => void;
}

/**
 * Subtarea nueva, aún sin guardar. Intro la crea y deja otra lista para escribir;
 * Intro sin texto o Escape la cierran. Al salir, lo escrito se guarda.
 */
function SubtaskDraft({ parent, onAdd, onClose }: DraftProps) {
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  /** Escape o Intro ya la han cerrado: el `blur` que sigue no debe guardar. */
  const closing = useRef(false);

  useEffect(() => field.current?.focus(), []);

  async function save(value: string) {
    setText("");
    if (!(await onAdd(value))) setText(value);
  }

  return (
    <li className="subtask-draft" style={{ "--depth": parent.depth + 1 } as React.CSSProperties}>
      <span className="draft-check" aria-hidden="true" />
      <textarea
        ref={field}
        rows={1}
        value={text}
        placeholder={t("tasks.subtaskPlaceholder")}
        aria-label={t("tasks.subtaskOf", { text: parent.task.text })}
        onChange={(e) => setText(e.target.value.replace(/\s*\n\s*/g, " "))}
        onBlur={() => {
          if (closing.current) return;
          const value = text.trim();
          if (value) void onAdd(value);
          onClose(false);
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter") {
            e.preventDefault();
            const value = text.trim();
            if (value) return void save(value);
            closing.current = true;
            onClose(true);
          } else if (e.key === "Escape") {
            e.preventDefault();
            closing.current = true;
            onClose(true);
          }
        }}
      />
    </li>
  );
}
