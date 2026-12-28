import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Calendar } from "./components/Calendar";
import { NoteEditor, type NoteHandle } from "./components/NoteEditor";
import { EVEN_SPLIT, Splitter } from "./components/Splitter";
import { TaskList } from "./components/TaskList";
import { api, tasksSettled, type DayMark } from "./lib/api";
import { useAppearance } from "./lib/appearance";
import { useContextMenu } from "./lib/contextMenu";
import { formatDay, monthWeeks, today as getToday, type Day } from "./lib/dates";
import { t, useLanguage } from "./lib/i18n";
import { usePanels } from "./lib/panels";
import { useShortcuts } from "./lib/shortcuts";
import { useTheme } from "./lib/theme";
import { useWeekStart } from "./lib/weekStart";
import "@fontsource-variable/nunito";
import "./App.css";

export default function App() {
  const [today, setToday] = useState(getToday);
  const [selected, setSelected] = useState(today);
  const [month, setMonth] = useState(() => today.toPlainYearMonth());
  const [marks, setMarks] = useState<Record<string, DayMark>>({});
  const [panels, togglePanel] = usePanels();
  // Parte del espacio para las tareas frente a la nota. No se guarda: cada arranque, mitad y mitad.
  const [split, setSplit] = useState(EVEN_SPLIT);
  const [appearance, appearanceOptions, changeAppearance] = useAppearance();
  const [theme, changeTheme] = useTheme();
  // Al cambiar el idioma se vuelve a pintar todo: los componentes leen los textos con `t`.
  const language = useLanguage();
  useContextMenu(theme, changeTheme, appearance, appearanceOptions, changeAppearance, language);
  // El calendario y las marcas que se piden deben cubrir los mismos días.
  const { setting: weekStartSetting, weekStart } = useWeekStart();
  const note = useRef<NoteHandle>(null);
  const marksRequest = useRef(0);
  /** Sección que debe recibir el cursor (atajos de teclado); la limpia al recibirlo. */
  const [pendingFocus, setPendingFocus] = useState<"tasks" | "note" | null>(null);

  const loadMarks = useCallback(async () => {
    const request = ++marksRequest.current;
    const days = monthWeeks(month, weekStart).flat();
    try {
      const next = await api.dayMarks(days[0].toString(), days[days.length - 1].toString(), today.toString());
      if (request === marksRequest.current) setMarks(next);
    } catch (e) {
      console.error(e);
    }
  }, [month, weekStart, today]);

  useEffect(() => {
    void loadMarks();
    window.addEventListener("focus", loadMarks);
    return () => window.removeEventListener("focus", loadMarks);
  }, [loadMarks]);
  // Lo que cambia la API (`ops.rs`) puede cambiar las marcas del calendario.
  useEffect(() => {
    const offs = [listen("tasks-changed", () => void loadMarks()), listen("note-changed", () => void loadMarks())];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, [loadMarks]);

  /** `false` si no se pudo cambiar de día. */
  const select = useCallback(async (day: Day) => {
    // No se abandona un día cuya nota no se haya podido guardar.
    if (note.current && !(await note.current.flush())) return false;
    api.settleNoteEvents().catch(console.error);
    setSelected(day);
    setMonth(day.toPlainYearMonth());
    return true;
  }, []);

  /** Despliega la sección si hace falta y le pide que ponga el cursor. */
  const focusPanel = (name: "tasks" | "note") => {
    if (!panels[name]) togglePanel(name);
    setPendingFocus(name);
  };
  const openToday = async (name: "tasks" | "note") => {
    if (await select(getToday())) focusPanel(name);
  };
  useShortcuts({
    go_today: () => void select(getToday()),
    prev_day: () => void select(selected.subtract({ days: 1 })),
    next_day: () => void select(selected.add({ days: 1 })),
    focus_tasks: () => focusPanel("tasks"),
    focus_note: () => focusPanel("note"),
    quick_task: () => void openToday("tasks"),
    quick_note: () => void openToday("note"),
  });
  const focused = useCallback(() => setPendingFocus(null), []);

  // `POST /v1/ui/open` (`tray.rs`): la ventana ya está a la vista; se va al día y, como los
  // atajos, se pone el cursor en la sección pedida.
  const openDay = useRef<(date: string, focus: "tasks" | "note" | null) => void>(() => {});
  openDay.current = (date, focus) => {
    void select(Temporal.PlainDate.from(date)).then((moved) => {
      if (moved && focus) focusPanel(focus);
    });
  };
  useEffect(() => {
    const off = listen<{ date: string; focus: "tasks" | "note" | null }>("open-day", ({ payload }) =>
      openDay.current(payload.date, payload.focus),
    );
    return () => void off.then((f) => f());
  }, []);

  // La ventana puede quedar abierta varios días: el «hoy» avanza solo y, al volver a ella,
  // se pasa al día nuevo si se estaba en el que era hoy. El cambio de día lo hace Rust
  // (`day.rs`): crea las copias de las tareas recursivas, que llegan con `tasks-changed`, y
  // avisa con `today-changed`.
  useEffect(() => {
    const off = listen("today-changed", () => setToday((t) => (t.equals(getToday()) ? t : getToday())));
    return () => void off.then((f) => f());
  }, []);

  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const activeToday = useRef(today);
  useEffect(() => {
    const onFocus = () => {
      const now = getToday();
      if (now.equals(activeToday.current)) return;
      const wasOnToday = selectedRef.current.equals(activeToday.current);
      activeToday.current = now;
      setToday(now);
      if (wasOnToday) void select(now);
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [select]);

  // Cerrar la ventana solo la oculta en la bandeja; «Salir» en su menú termina la aplicación.
  useEffect(() => {
    let warnedAt = -Infinity;
    const saveAll = async () => {
      // Confirma la edición de una tarea a medias.
      (document.activeElement as HTMLElement | null)?.blur();
      const saved = (await note.current?.flush()) ?? true;
      await tasksSettled();
      await api.settleNoteEvents().catch(console.error);
      return saved;
    };
    const listeners = [
      listen("window-hidden", () => void saveAll()),
      listen("quit-requested", async () => {
        const saved = await saveAll();
        // Si no se pudo guardar se avisa; repetir «Salir» en 30 s descarta los cambios.
        if (saved || performance.now() - warnedAt < 30_000) return api.quit();
        warnedAt = performance.now();
        await api.cancelQuit();
      }),
    ];
    return () => listeners.forEach((l) => void l.then((off) => off()));
  }, []);

  const date = selected.toString();

  return (
    <main
      className="app"
      style={
        {
          "--split": split,
          "--tasks-fr": `${split}fr`,
          "--note-fr": `${1 - split}fr`,
        } as React.CSSProperties
      }
    >
      {/* Con el calendario plegado, su cabecera ya muestra el día. */}
      <h1 className={panels.calendar ? undefined : "visually-hidden"}>
        {formatDay(selected)}
        {selected.equals(today) && <span className="today-tag">{t("app.today")}</span>}
      </h1>
      <Calendar
        open={panels.calendar}
        onToggle={() => togglePanel("calendar")}
        month={month}
        selected={selected}
        today={today}
        marks={marks}
        weekStart={weekStart}
        weekStartSetting={weekStartSetting}
        onMonthChange={setMonth}
        onSelect={(day) => void select(day)}
      />
      <div className="day-panel">
        <TaskList
          key={`t-${date}`}
          open={panels.tasks}
          onToggle={() => togglePanel("tasks")}
          date={date}
          onChanged={loadMarks}
          today={today.toString()}
          focusRequested={pendingFocus === "tasks"}
          onFocused={focused}
        />
        {/* Solo hay espacio que repartir con las dos secciones desplegadas. */}
        {panels.tasks && panels.note && <Splitter split={split} onChange={setSplit} />}
        <NoteEditor
          key={`n-${date}`}
          ref={note}
          open={panels.note}
          onToggle={() => togglePanel("note")}
          date={date}
          onSaved={loadMarks}
          focusRequested={pendingFocus === "note"}
          onFocused={focused}
        />
      </div>
    </main>
  );
}
