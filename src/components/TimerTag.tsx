import { useRef } from "react";
import type { TaskTimer } from "../lib/api";
import { t } from "../lib/i18n";
import type { TagTimer } from "../lib/taskTags";
import { actionLabel, clockText, durationText, timerLabel, type TimerAction } from "../lib/taskTimer";
import { useElapsed } from "../lib/useElapsed";
import { Bell, Pause, Play, Reset, Stopwatch } from "./icons";

interface Props {
  tag: TagTimer;
  /** Cómo va; falta en una prevista, que aún no existe. */
  timer?: TaskTimer | null;
  done?: boolean;
  /** Sin ella (previstas y completadas) la etiqueta solo se ve. */
  onAction?: (action: TimerAction) => void;
}

/**
 * Etiqueta de un temporizador: un botón que lo inicia y lo pausa, y otro que lo reinicia. En
 * marcha es lo único que se vuelve a pintar cada segundo.
 */
export function TimerTag({ tag, timer, done, onAction }: Props) {
  const toggle = useRef<HTMLButtonElement>(null);
  const running = !!onAction && timer?.state === "running";
  const elapsed = useElapsed(running ? timer.runningSince : undefined) ?? timer?.elapsed ?? 0;
  const { duration } = tag;

  if (!onAction) {
    const spent = done && elapsed > 0;
    // Una completada no avisa; una prevista lo hará.
    const notify = done ? undefined : tag.notify;
    const label = timerLabel({ ...tag, notify });
    const full = spent ? t("tags.timerSpent", { label, time: durationText(elapsed, "long") }) : label;
    return (
      <span className="tag tag-timer" role="img" aria-label={full} title={full}>
        <Stopwatch />
        {duration === undefined
          ? clockText(elapsed)
          : `${spent ? `${clockText(elapsed)} / ` : ""}${clockText(duration)}`}
        {notify && <Bell />}
      </span>
    );
  }

  const action = running ? "pause" : "start";
  const label = actionLabel(tag, action);
  const reset = t("tags.timerReset");
  return (
    <span className="timer">
      <button
        ref={toggle}
        type="button"
        className="tag tag-timer"
        data-state={timer?.state}
        data-over={(duration !== undefined && elapsed > duration) || undefined}
        aria-label={label}
        title={label}
        onClick={() => onAction(action)}
      >
        {running ? <Pause /> : <Play />}
        {clockText(duration === undefined ? elapsed : duration - elapsed)}
        {tag.notify && <Bell />}
      </button>
      {timer && timer.state !== "idle" && (
        <button
          type="button"
          className="tag tag-reset"
          aria-label={reset}
          title={reset}
          onClick={() => {
            // Este botón desaparece: el foco se queda en el del temporizador.
            toggle.current?.focus();
            onAction("reset");
          }}
        >
          <Reset />
        </button>
      )}
    </span>
  );
}
