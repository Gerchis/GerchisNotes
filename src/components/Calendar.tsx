import { useEffect, useRef, useState } from "react";
import type { DayMark } from "../lib/api";
import {
  formatDayShort,
  formatFull,
  formatMonth,
  formatMonthShort,
  monthWeeks,
  moveByKey,
  weekdayNames,
  type Day,
  type WeekStart,
} from "../lib/dates";
import { t, tn } from "../lib/i18n";
import type { WeekStartSetting } from "../lib/weekStart";
import { Clock } from "./Clock";
import { ChevronLeft, ChevronRight } from "./icons";
import { PanelToggle } from "./PanelToggle";

interface Props {
  open: boolean;
  onToggle: () => void;
  month: Temporal.PlainYearMonth;
  selected: Day;
  today: Day;
  marks: Record<string, DayMark>;
  weekStart: WeekStart;
  /** Lo elegido en el menú contextual, que lo lee de `data-week-start`. */
  weekStartSetting: WeekStartSetting;
  onMonthChange: (month: Temporal.PlainYearMonth) => void;
  onSelect: (day: Day) => void;
}

function describe(day: Day, isToday: boolean, mark?: DayMark) {
  const parts = [formatFull(day)];
  if (isToday) parts.push(t("calendar.isToday"));
  if (mark?.pending) parts.push(tn("calendar.pending", mark.pending));
  else if (mark?.done) parts.push(t("calendar.done"));
  if (mark?.planned) parts.push(tn("calendar.planned", mark.planned));
  if (mark?.note) parts.push(t("calendar.hasNote"));
  return parts.join(", ");
}

export function Calendar({
  open,
  onToggle,
  month,
  selected,
  today,
  marks,
  weekStart,
  weekStartSetting,
  onMonthChange,
  onSelect,
}: Props) {
  const grid = useRef<HTMLTableElement>(null);
  const moveFocus = useRef(false);
  // Las flechas mueven el foco sin cambiar de día; Enter o clic selecciona.
  const [cursor, setCursor] = useState(selected);
  useEffect(() => setCursor(selected), [selected]);

  const weeks = monthWeeks(month, weekStart);
  const visible = weeks.flat();
  const inView = (d: Day) => visible.some((v) => v.equals(d));
  const tabStop = inView(cursor) ? cursor : month.toPlainDate({ day: 1 });

  useEffect(() => {
    if (!moveFocus.current) return;
    moveFocus.current = false;
    grid.current?.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus();
  }, [cursor, month]);

  // Plegado, la cabecera muestra el día y las flechas pasan de día en día.
  const step = (n: 1 | -1) =>
    open ? onMonthChange(month.add({ months: n })) : onSelect(selected.add({ days: n }));

  const onKeyDown = (e: React.KeyboardEvent, day: Day) => {
    if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    const target = moveByKey(day, e.key, weekStart);
    if (!target) return;
    e.preventDefault();
    moveFocus.current = true;
    setCursor(target);
    if (!target.toPlainYearMonth().equals(month)) onMonthChange(target.toPlainYearMonth());
  };

  return (
    <section className="calendar" aria-label={t("calendar.label")} data-open={open || undefined}>
      <div className="calendar-head">
        <h2>
          <PanelToggle
            open={open}
            controls="calendar-body"
            onToggle={onToggle}
            label={t("calendar.toggle", { date: open ? formatMonth(month) : formatFull(selected) })}
          >
            {open ? (
              <>
                <span className="wide-only">{formatMonth(month)}</span>
                <span className="narrow-only">{formatMonthShort(month)}</span>
              </>
            ) : (
              formatDayShort(selected)
            )}
          </PanelToggle>
        </h2>
        <span className="visually-hidden" aria-live="polite">
          {open ? formatMonth(month) : formatFull(selected)}
        </span>
        <Clock />
        <button type="button" className="text-button" onClick={() => onSelect(today)}>
          {t("app.today")}
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t(open ? "calendar.prevMonth" : "calendar.prevDay")}
          onClick={() => step(-1)}
        >
          <ChevronLeft />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t(open ? "calendar.nextMonth" : "calendar.nextDay")}
          onClick={() => step(1)}
        >
          <ChevronRight />
        </button>
      </div>

      <table
        id="calendar-body"
        hidden={!open}
        role="grid"
        aria-label={formatMonth(month)}
        // Clic derecho en la cuadrícula para elegir el primer día de la semana.
        data-week-start={weekStartSetting}
        ref={grid}
      >
        <thead>
          <tr>
            {weekdayNames(weekStart).map(({ short, long }) => (
              <th key={long} scope="col" abbr={long}>
                {short}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weeks.map((week) => (
            <tr key={week[0].toString()}>
              {week.map((day) => {
                const key = day.toString();
                const mark = marks[key];
                const isToday = day.equals(today);
                const isSelected = day.equals(selected);
                return (
                  <td key={key} role="gridcell" aria-selected={isSelected}>
                    <button
                      type="button"
                      className="day"
                      tabIndex={day.equals(tabStop) ? 0 : -1}
                      aria-label={describe(day, isToday, mark)}
                      aria-current={isToday ? "date" : undefined}
                      data-selected={isSelected || undefined}
                      data-outside={!day.toPlainYearMonth().equals(month) || undefined}
                      data-date={key}
                      // El menú contextual ofrece pasar sus pendientes al día seleccionado.
                      data-importable={(!isSelected && !!mark?.pending) || undefined}
                      onClick={() => onSelect(day)}
                      onKeyDown={(e) => onKeyDown(e, day)}
                    >
                      {day.day}
                      <span className="marks" aria-hidden="true">
                        {mark && mark.pending > 0 && <i className="mark-task mark-pending" />}
                        {mark && mark.pending === 0 && mark.done > 0 && <i className="mark-done" />}
                        {mark && mark.planned > 0 && <i className="mark-planned" />}
                        {mark?.note && <i className="mark-note" />}
                      </span>
                    </button>
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
