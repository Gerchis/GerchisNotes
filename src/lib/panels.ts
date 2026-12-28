import { useState } from "react";

const KEY = "panels";

export interface Panels {
  calendar: boolean;
  tasks: boolean;
  note: boolean;
}

const ALL_OPEN: Panels = { calendar: true, tasks: true, note: true };

function load(): Panels {
  const panels = { ...ALL_OPEN };
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    for (const name of Object.keys(panels) as (keyof Panels)[]) {
      if (typeof stored?.[name] === "boolean") panels[name] = stored[name];
    }
  } catch (e) {
    console.error(e);
  }
  return panels;
}

/** Qué secciones están desplegadas. Se recuerda entre sesiones. */
export function usePanels() {
  const [panels, setPanels] = useState(load);
  const toggle = (name: keyof Panels) => {
    const next = { ...panels, [name]: !panels[name] };
    setPanels(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch (e) {
      console.error(e);
    }
  };
  return [panels, toggle] as const;
}
