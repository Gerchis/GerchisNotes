/**
 * Un cambio de tamaño entre pulsar y soltar el ratón mueve lo que hay debajo, y el clic se
 * pierde. Aquí se sabe si hay un botón pulsado, para dejar esos cambios para después.
 */
let pressed = false;

const END = ["pointerup", "pointercancel"] as const;

window.addEventListener("pointerdown", () => (pressed = true), true);
for (const type of END) window.addEventListener(type, () => (pressed = false), true);

/** Ejecuta `action` ya o, con un botón del ratón pulsado, tras soltarlo y atender el clic. */
export function afterPress(action: () => void) {
  if (!pressed) return action();
  const done = () => {
    for (const type of END) window.removeEventListener(type, done, true);
    window.setTimeout(action);
  };
  for (const type of END) window.addEventListener(type, done, true);
}
