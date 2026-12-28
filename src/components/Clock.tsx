import { formatTime, splitTime, useClockFormat, useMinute } from "../lib/clock";

/** Hora actual en la cabecera del calendario. Clic derecho para elegir 12 o 24 horas. */
export function Clock() {
  const time = useMinute();
  const format = useClockFormat();
  const { clock, period } = splitTime(time, format);
  return (
    <time
      className="clock"
      dateTime={time.toString({ smallestUnit: "minute" })}
      data-format={format}
      aria-label={formatTime(time, format)}
    >
      {clock}
      {period && <span className="clock-period">{period}</span>}
    </time>
  );
}
