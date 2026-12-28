const Icon = ({ d, weight = 1.5, className }: { d: string; weight?: number; className?: string }) => (
  <svg
    className={className}
    width="16"
    height="16"
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    strokeWidth={weight}
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={d} />
  </svg>
);

export const ChevronLeft = () => <Icon d="M10 3.5 5.5 8l4.5 4.5" />;
export const ChevronRight = () => <Icon d="M6 3.5 10.5 8 6 12.5" />;
/** Seis puntos: asa para arrastrar. */
export const Grip = () => <Icon d="M6 3.5h0M10 3.5h0M6 8h0M10 8h0M6 12.5h0M10 12.5h0" weight={2.4} />;
/** Reloj: la hora de la tarea ha pasado. */
export const Overdue = () => <Icon d="M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M8 4.8V8l2.2 1.6" weight={1.8} />;
/** Cronómetro: tiempo de una tarea, para no confundirlo con una hora. */
export const Stopwatch = () => <Icon d="M8 4.5a5 5 0 1 0 0 10 5 5 0 0 0 0-10M8 7.2v2.4M6.2 1.8h3.6M8 1.8v2.7" weight={1.8} />;
export const Play = () => <Icon d="M5 3.2v9.6L12.5 8Z" weight={1.8} />;
export const Pause = () => <Icon d="M5.5 3.5v9M10.5 3.5v9" weight={2.4} />;
/** Flecha hacia atrás: el temporizador vuelve al tiempo original. */
export const Reset = () => <Icon d="M3.4 6.2A5 5 0 1 1 3 8.6M3.2 2.6v3.7h3.7" weight={1.8} />;
/** Campana: la etiqueta da un aviso de Windows. */
export const Bell = () => <Icon d="M4 11V7a4 4 0 0 1 8 0v4l1.2 1.2H2.8ZM6.8 14.2h2.4" weight={1.8} className="bell" />;
export const Plus =() => <Icon d="M8 3v10M3 8h10" />;
export const Close =() => <Icon d="m4 4 8 8M12 4l-8 8" />;
/** Flechas en círculo: tarea recursiva. */
export const Repeat = () => (
  <Icon d="M12.5 6.5A4.75 4.75 0 0 0 3.6 5.2M3.5 9.5a4.75 4.75 0 0 0 8.9 1.3M3.4 2.6v2.8h2.8M12.6 13.4v-2.8H9.8" weight={1.4} />
);
