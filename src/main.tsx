import React from "react";
import ReactDOM from "react-dom/client";
import { applyAppearance, availableOptions, loadAppearance, resolveAppearance } from "./lib/appearance";
import { loadTranslations } from "./lib/i18n";
import { loadOrientation, watchOrientation } from "./lib/orientation";
import { applyTheme, loadTheme } from "./lib/theme";

// Antes del primer render, para que no parpadee el tema del sistema ni el diseño por defecto.
// El CSS del usuario ya ha cargado (ver `index.html`): sus paletas y estilos cuentan.
applyTheme(loadTheme());
applyAppearance(resolveAppearance(loadAppearance(), availableOptions()));

async function start() {
  const orientation = loadOrientation();
  const translations = loadTranslations();
  // WebView2 anterior a la 144 no trae Temporal.
  if (!("Temporal" in globalThis)) await import("temporal-polyfill/global");
  const { default: App } = await import("./App");
  await Promise.all([orientation, translations]);
  watchOrientation();

  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}

void start();
