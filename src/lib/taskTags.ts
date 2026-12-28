/**
 * Lo que dicen las etiquetas del texto de una tarea. Las saca Rust (`tags.rs`): aquí no se
 * analizan corchetes, solo se prepara lo que se muestra.
 */

/** Del día de la tarea, en hora local: `HH:MM`, siempre en 24 horas. */
export interface TagTime {
  /** Hora límite si no hay `end`. */
  start: string;
  end?: string;
  /** Minutos de antelación del aviso de Windows: 0, a la hora. Falta si no avisa. */
  notifyBefore?: number;
}

/** Temporizador: `[30m]`, cuenta atrás de `duration` segundos, o `[>]`, cronómetro. */
export interface TagTimer {
  kind: "countdown" | "stopwatch";
  duration?: number;
  /** Avisa al llegar a cero (`[30m!]`). */
  notify?: true;
}

/** Solo lleva lo que hay: `{}` sin etiquetas ni enlaces. */
export interface Tags {
  time?: TagTime;
  /** 1, alta; 2, urgente. */
  priority?: 1 | 2;
  timer?: TagTimer;
  /** Direcciones tal y como aparecen en el título, en su orden. */
  links?: string[];
  /** `#trabajo`, sin `#` y sin repetir. En el título siguen tal cual. */
  categories?: string[];
  /** `[@Ana]`, solo el nombre y sin repetir. En el título, `@Ana`. */
  people?: string[];
}

/** Una categoría o una persona: lo que se pulsa para filtrar. */
export interface Mark {
  kind: "category" | "person";
  name: string;
}

/** Como en Rust (`tags.rs`): sin distinguir mayúsculas, pero sí acentos. */
export const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/**
 * Las etiquetas que valen mientras Rust analiza un texto recién cambiado: ninguna, salvo las
 * que usa el filtro, para que la tarea no desaparezca de la lista y vuelva.
 */
export function keptTags({ categories, people }: Tags): Tags {
  return { ...(categories && { categories }), ...(people && { people }) };
}

/** Si hay algo que mostrar aparte del texto. */
export const hasTags = (tags: Tags) => Object.keys(tags).length > 0;

/** Tono de una categoría, en grados desde el del acento: uno de 8, siempre el mismo para un nombre. */
export function markHue(name: string): number {
  let hash = 0;
  for (const char of name.toLowerCase()) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  // Ninguno es el del acento, que es el de los enlaces.
  return (hash % 8) * 45 + 22.5;
}

/** Dominio de una dirección, sin `www.`; `null` si no es válida. */
export function linkLabel(href: string): string | null {
  try {
    return new URL(href).host.replace(/^www\.(?=.)/, "") || null;
  } catch {
    return null;
  }
}

/** Trozo del título: texto, un enlace si lleva `href`, o una categoría o persona si lleva `mark`. */
export interface Segment {
  text: string;
  href?: string;
  mark?: Mark;
}

/** Lo que puede ir detrás de una categoría o una persona: puntuación y un espacio, o el final. */
const CLOSES = /^[.,;:!?…)]*(\s|$)/;

/** La categoría o persona que empieza en `at`, si es una de las que ha encontrado Rust. */
function markAt(title: string, at: number, { categories = [], people = [] }: Tags): Mark | null {
  if (at > 0 && !/\s/.test(title[at - 1])) return null;
  const category = title[at] === "#";
  // Primero la más larga: «@Ana García» antes que «@Ana».
  const names = [...(category ? categories : people)].sort((a, b) => b.length - a.length);
  for (const name of names) {
    const end = at + 1 + name.length;
    const found = title.slice(at + 1, end);
    if (sameName(found, name) && CLOSES.test(title.slice(end))) return { kind: category ? "category" : "person", name: found };
  }
  return null;
}

/**
 * El título partido en texto, enlaces, categorías y personas. Una dirección que no es válida se
 * queda como texto. Los nombres se buscan mirando qué tienen al lado: en `C#dev #dev` solo
 * cuenta el segundo.
 */
export function titleSegments(title: string, links: readonly string[] = [], tags: Tags = {}): Segment[] {
  const segments: Segment[] = [];
  const pushText = (from: number, to: number) => {
    let start = from;
    for (let at = from; at < to; at++) {
      if (title[at] !== "#" && title[at] !== "@") continue;
      const mark = markAt(title, at, tags);
      if (!mark) continue;
      if (at > start) segments.push({ text: title.slice(start, at) });
      start = at + 1 + mark.name.length;
      segments.push({ text: title.slice(at, start), mark });
      at = start - 1;
    }
    if (to > start) segments.push({ text: title.slice(start, to) });
  };
  let from = 0;
  let searchFrom = 0;
  for (const href of links) {
    const at = title.indexOf(href, searchFrom);
    if (at < 0) continue;
    searchFrom = at + href.length;
    const text = linkLabel(href);
    if (!text) continue;
    pushText(from, at);
    segments.push({ text, href });
    from = searchFrom;
  }
  pushText(from, title.length);
  return segments;
}
