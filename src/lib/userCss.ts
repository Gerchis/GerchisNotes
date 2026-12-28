import { listen } from "@tauri-apps/api/event";

/**
 * `config/styles/style.css`, en la carpeta de la aplicación. `index.html` lo enlaza al final del
 * `<body>` (después de los estilos de la aplicación, para que ganen) y antes del script,
 * que no se ejecuta hasta que ha cargado: el primer pintado ya lo incluye.
 * Lo sirve Rust (`src-tauri/src/config.rs`) leyendo el disco en cada petición.
 */
const ID = "user-css";
const FILE = "styles/style.css";
const URL = `http://config.localhost/${FILE}`;

export type Kind = "style" | "palette";

/** Clave y nombre de cada paleta y estilo que define el usuario, en orden de aparición. */
export type UserChoices = Record<Kind, [key: string, name: string][]>;

interface RuleLike {
  selectorText?: string;
  style?: { getPropertyValue(name: string): string };
  cssRules?: ArrayLike<RuleLike>;
}

const SELECTOR = /\[data-(style|palette)="([^"]+)"\]/g;

/**
 * Paletas y estilos que aparecen en las reglas: `[data-palette="clave"]` o
 * `[data-style="clave"]`. El nombre sale de `--name: "…"` en esa regla; sin él, la clave.
 * Entra en `@media`, `@supports` y demás reglas que agrupan otras.
 */
export function findChoices(rules: ArrayLike<RuleLike>): UserChoices {
  const found: Record<Kind, Map<string, string>> = { style: new Map(), palette: new Map() };
  const visit = (list: ArrayLike<RuleLike>) => {
    for (const rule of Array.from(list)) {
      if (rule.cssRules) visit(rule.cssRules);
      if (!rule.selectorText) continue;
      const name = unquote(rule.style?.getPropertyValue("--name") ?? "");
      for (const [, kind, key] of rule.selectorText.matchAll(SELECTOR)) {
        const names = found[kind as Kind];
        if (name || !names.has(key)) names.set(key, name || names.get(key) || key);
      }
    }
  };
  visit(rules);
  return { style: [...found.style], palette: [...found.palette] };
}

function unquote(value: string) {
  return value.trim().replace(/^(["'])(.*)\1$/, "$2").trim();
}

function link() {
  return document.getElementById(ID) as HTMLLinkElement | null;
}

/** Lo que define el CSS del usuario ya cargado. */
export function userChoices(): UserChoices {
  try {
    const rules = link()?.sheet?.cssRules;
    if (rules) return findChoices(rules as ArrayLike<RuleLike>);
  } catch (e) {
    // Sin la cabecera CORS o el atributo `crossorigin` no se pueden leer las reglas.
    console.error(e);
  }
  return { style: [], palette: [] };
}

let lastText: string | null = null;

async function fetchText() {
  const response = await fetch(`${URL}?v=${Date.now()}`, { cache: "no-store" });
  return response.ok ? response.text() : "";
}

/**
 * Vuelve a cargar el CSS si ha cambiado. El enlace viejo sigue aplicado hasta que
 * el nuevo ha cargado, para que no se vea un instante sin los estilos del usuario.
 * Devuelve si cambió.
 */
async function reload(): Promise<boolean> {
  const old = link();
  if (!old) return false;
  const text = await fetchText();
  if (text === lastText) return false;
  lastText = text;
  const next = old.cloneNode() as HTMLLinkElement;
  next.removeAttribute("id");
  next.href = `${URL}?v=${Date.now()}`;
  await new Promise<void>((resolve) => {
    next.onload = next.onerror = () => resolve();
    old.after(next);
  });
  old.remove();
  next.id = ID;
  return true;
}

/**
 * Recarga el CSS del usuario al cambiar el archivo (lo avisa Rust) y, por si el
 * aviso no llega, al volver a la ventana. Llama a `onChange` tras cada cambio.
 */
export function watchUserCss(onChange: () => void): () => void {
  let queue = Promise.resolve();
  // En serie: dos recargas a la vez podrían dejar dos enlaces.
  const check = () => {
    queue = queue
      .then(reload)
      .then((changed) => {
        if (changed) onChange();
      })
      .catch(console.error);
  };
  // Lo que se cargó al arrancar es la referencia para saber si cambia.
  queue = fetchText()
    .then((text) => void (lastText ??= text))
    .catch(console.error);
  window.addEventListener("focus", check);
  const off = listen<string>("config-file-changed", ({ payload }) => {
    if (payload === FILE) check();
  });
  return () => {
    window.removeEventListener("focus", check);
    void off.then((f) => f());
  };
}
