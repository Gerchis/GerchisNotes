import { useEffect, useLayoutEffect, useState } from "react";
import { userChoices, watchUserCss, type UserChoices } from "./userCss";

/**
 * Estilo (forma, sombras y tipografía) y paleta (colores en claro y oscuro) que forman la
 * base, en `:root` de `App.css`: están siempre, aunque el CSS del usuario esté vacío.
 * Las demás se definen en el CSS del usuario (`config/styles/style.css`, que parte de
 * `src-tauri/templates/style.css`) y se descubren en sus reglas.
 */
export const STYLES: Record<string, string> = { suave: "Suave" };
export const PALETTES: Record<string, string> = { menta: "Menta" };

export interface Appearance {
  style: string;
  palette: string;
}

/** Estilos y paletas que se pueden elegir: clave → nombre. */
export interface Options {
  styles: Record<string, string>;
  palettes: Record<string, string>;
}

const KEY = "appearance";
const DEFAULT: Appearance = { style: "suave", palette: "menta" };

/**
 * La base y, detrás, las del CSS del usuario en el orden del archivo. Las de la base
 * conservan su sitio, y su nombre salvo que el usuario le dé otro con `--name`.
 */
export function mergeOptions(user: UserChoices): Options {
  const add = (base: Record<string, string>, extra: [string, string][]) => {
    const all = { ...base };
    for (const [key, name] of extra) {
      if (!Object.hasOwn(base, key) || name !== key) all[key] = name;
    }
    return all;
  };
  return { styles: add(STYLES, user.style), palettes: add(PALETTES, user.palette) };
}

export function availableOptions(): Options {
  return mergeOptions(userChoices());
}

/** La elección guardada, aunque ahora no exista (el usuario puede estar editando su CSS). */
export function loadAppearance(): Appearance {
  const appearance = { ...DEFAULT };
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    if (typeof stored?.style === "string") appearance.style = stored.style;
    if (typeof stored?.palette === "string") appearance.palette = stored.palette;
  } catch (e) {
    console.error(e);
  }
  return appearance;
}

/** Lo que se aplica: la elección, o la de por defecto si ya no existe. */
export function resolveAppearance(wanted: Appearance, options: Options): Appearance {
  return {
    style: Object.hasOwn(options.styles, wanted.style) ? wanted.style : DEFAULT.style,
    palette: Object.hasOwn(options.palettes, wanted.palette) ? wanted.palette : DEFAULT.palette,
  };
}

export function applyAppearance({ style, palette }: Appearance) {
  document.documentElement.dataset.style = style;
  document.documentElement.dataset.palette = palette;
}

/**
 * Estilo y paleta elegidos, que se recuerdan entre sesiones, y los que hay para elegir,
 * que cambian al editar el CSS del usuario. Si la elección desaparece del CSS se aplica
 * la de por defecto, pero se recuerda: vuelve en cuanto reaparece.
 */
export function useAppearance() {
  const [wanted, setWanted] = useState(loadAppearance);
  const [options, setOptions] = useState(availableOptions);
  const { style, palette } = resolveAppearance(wanted, options);

  useLayoutEffect(() => applyAppearance({ style, palette }), [style, palette]);
  useEffect(() => watchUserCss(() => setOptions(availableOptions())), []);

  const change = (patch: Partial<Appearance>) => {
    const next = { ...wanted, ...patch };
    setWanted(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch (e) {
      console.error(e);
    }
  };
  return [{ style, palette }, options, change] as const;
}
