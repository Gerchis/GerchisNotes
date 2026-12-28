import { ChevronRight } from "./icons";

interface Props {
  open: boolean;
  controls: string;
  onToggle: () => void;
  /** Nombre accesible cuando el texto visible no dice qué sección es. */
  label?: string;
  children: React.ReactNode;
}

/** Va dentro del encabezado de la sección, que así conserva su semántica. */
export function PanelToggle({ open, controls, onToggle, label, children }: Props) {
  return (
    <button
      type="button"
      className="panel-toggle"
      aria-expanded={open}
      aria-controls={controls}
      aria-label={label}
      onClick={onToggle}
    >
      <ChevronRight />
      <span>{children}</span>
    </button>
  );
}
