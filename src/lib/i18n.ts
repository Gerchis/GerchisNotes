import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/**
 * Textos de la interfaz en el idioma elegido. Los da Rust (`src-tauri/src/i18n.rs`), que los
 * lee de `config/lang/<código>.json` y rellena lo que falte con la plantilla inglesa.
 * El idioma se elige en el menú contextual; al cambiarlo, o al editar su archivo, llega
 * `language-changed` y la interfaz se vuelve a pintar.
 */
export interface Translations {
  lang: string;
  /** Configuración regional de fechas y horas (`es-ES`). */
  locale: string;
  texts: Record<string, string>;
}

const FALLBACK_LOCALE = "en-US";

let current: Translations = { lang: "en", locale: FALLBACK_LOCALE, texts: {} };
let plurals = new Intl.PluralRules(FALLBACK_LOCALE);

/** Una configuración regional mal escrita en el archivo haría fallar a `Intl`. */
function validLocale(locale: string) {
  try {
    return Intl.getCanonicalLocales(locale)[0] ?? FALLBACK_LOCALE;
  } catch {
    console.error(`Configuración regional no válida: ${locale}`);
    return FALLBACK_LOCALE;
  }
}

export function setTranslations(next: Translations) {
  current = { ...next, locale: validLocale(next.locale) };
  plurals = new Intl.PluralRules(current.locale);
  if (typeof document !== "undefined") document.documentElement.lang = current.lang;
}

export const locale = () => current.locale;

type Params = Record<string, string | number>;

const fill = (text: string, params: Params = {}) =>
  text.replace(/\{(\w+)\}/g, (all, name: string) =>
    Object.hasOwn(params, name) ? String(params[name]) : all,
  );

/** Texto de `key`, con `{nombre}` sustituido por `params.nombre`. Si no existe, la clave. */
export const t = (key: string, params?: Params) => fill(current.texts[key] ?? key, params);

/** Plural: `key.one`, `key.other`… según `count` y el idioma; `{count}` es el número. */
export function tn(key: string, count: number, params?: Params) {
  const text = current.texts[`${key}.${plurals.select(count)}`] ?? current.texts[`${key}.other`];
  return fill(text ?? `${key}.other`, { count, ...params });
}

/** Antes del primer render. Si falla se queda con las claves, pero la aplicación arranca. */
export async function loadTranslations() {
  try {
    setTranslations(await invoke<Translations>("get_translations"));
  } catch (e) {
    console.error(e);
  }
}

/** Código del idioma actual; el componente se vuelve a pintar cuando cambia el idioma o sus textos. */
export function useLanguage() {
  const [translations, setState] = useState(current);
  useEffect(() => {
    const off = listen<Translations>("language-changed", ({ payload }) => {
      setTranslations(payload);
      setState(current);
    });
    return () => void off.then((f) => f());
  }, []);
  return translations;
}
