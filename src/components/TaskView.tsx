import { openUrl } from "@tauri-apps/plugin-opener";
import type { TaskTimer } from "../lib/api";
import type { ClockFormat } from "../lib/clock";
import { t } from "../lib/i18n";
import { markText, sameMark } from "../lib/taskFilter";
import { markHue, titleSegments, type Mark, type Tags, type TagTime } from "../lib/taskTags";
import { timeState, timeTexts } from "../lib/taskTime";
import type { TimerAction } from "../lib/taskTimer";
import { Bell, Overdue } from "./icons";
import { TimerTag } from "./TimerTag";

interface Props {
  title: string;
  tags: Tags;
  /** Hora actual, para resaltar la de la tarea; `null` si no toca (otros días y completadas). */
  now: Temporal.PlainTime | null;
  format: ClockFormat;
  /** El texto ya está en un `<textarea>`: no se repite a los lectores de pantalla. */
  repeated?: boolean;
  /** Cómo va el temporizador; falta en una prevista. */
  timer?: TaskTimer | null;
  done?: boolean;
  /** Falta si no se puede manejar: previstas y completadas. */
  onTimer?: (action: TimerAction) => void;
  /** El filtro de la lista, si hay. */
  filter: Mark | null;
  /** Se ha pulsado una categoría o una persona. */
  onFilter: (mark: Mark) => void;
}

/** Título de una tarea, con los enlaces cortos y las categorías y personas en su sitio, y sus etiquetas aparte, siempre en el mismo orden. */
export function TaskView({ title, tags, now, format, repeated, timer, done, onTimer, filter, onFilter }: Props) {
  return (
    <div className="task-view">
      {title && (
        <span className="task-title">
          {titleSegments(title, tags.links, tags).map(({ text, href, mark }, i) =>
            mark ? (
              <MarkButton key={i} mark={mark} active={sameMark(filter, mark)} onClick={() => onFilter(mark)} />
            ) : href ? (
              // Un botón y no `<a href>`: WebView2 abriría una ventana suya con Ctrl o la rueda.
              <button
                key={i}
                type="button"
                role="link"
                className="task-link"
                title={href}
                onClick={() => openUrl(href).catch(console.error)}
              >
                {text}
              </button>
            ) : (
              <span key={i} aria-hidden={repeated || undefined}>
                {text}
              </span>
            ),
          )}
        </span>
      )}
      {(tags.priority || tags.time || tags.timer) && (
        <span className="task-tags">
          {tags.priority && <PriorityTag priority={tags.priority} />}
          {tags.time && <TimeTag time={tags.time} now={now} format={format} done={done} />}
          {tags.timer && <TimerTag tag={tags.timer} timer={timer} done={done} onAction={onTimer} />}
        </span>
      )}
    </div>
  );
}

function MarkButton({ mark, active, onClick }: { mark: Mark; active: boolean; onClick: () => void }) {
  const label = t("tasks.filterBy", { filter: markText(mark) });
  return (
    <button
      type="button"
      className="task-mark"
      data-kind={mark.kind}
      style={mark.kind === "category" ? ({ "--hue": markHue(mark.name) } as React.CSSProperties) : undefined}
      aria-pressed={active}
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      {markText(mark)}
    </button>
  );
}

function PriorityTag({ priority }: { priority: 1 | 2 }) {
  const label = t(priority === 2 ? "tags.urgent" : "tags.high");
  return (
    <span className="tag tag-priority" role="img" aria-label={label} title={label}>
      {"!".repeat(priority)}
    </span>
  );
}

interface TimeProps extends Pick<Props, "now" | "format" | "done"> {
  time: TagTime;
}

function TimeTag({ time, now, format, done }: TimeProps) {
  const state = now && timeState(time, now);
  // Una completada no avisa.
  const notifyBefore = done ? undefined : time.notifyBefore;
  const { text, label } = timeTexts({ ...time, notifyBefore }, state, format);
  return (
    <span className="tag tag-time" role="img" data-state={state?.state} aria-label={label} title={label}>
      {state?.state === "overdue" && <Overdue />}
      {text}
      {notifyBefore !== undefined && <Bell />}
    </span>
  );
}
