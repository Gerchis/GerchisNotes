import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { listen } from "@tauri-apps/api/event";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdown, markdownLanguage, markdownKeymap } from "@codemirror/lang-markdown";
import { HighlightStyle, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView, keymap, placeholder } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { api, errorText } from "../lib/api";
import { t, useLanguage } from "../lib/i18n";
import { PanelToggle } from "./PanelToggle";
import { livePreview, readOnly } from "../lib/livePreview";

export interface NoteHandle {
  /** Guarda lo pendiente. `false` si no se pudo: quien llama no debe descartar el editor. */
  flush: () => Promise<boolean>;
}

type Status = "loading" | "saved" | "dirty" | "conflict" | "readError" | "saveError";

const SAVE_DELAY = 500;

const highlight = HighlightStyle.define([
  { tag: tags.strong, fontWeight: "650" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: tags.processingInstruction, color: "var(--muted)" },
  { tag: tags.url, color: "var(--accent-text)" },
]);

interface Props {
  open: boolean;
  onToggle: () => void;
  date: string;
  onSaved: () => void;
  ref: Ref<NoteHandle>;
  /** Se ha pedido el cursor al final de la nota (atajo de teclado). */
  focusRequested: boolean;
  onFocused: () => void;
}

/** Se monta con `key={date}`: cada instancia pertenece a un solo día. */
export function NoteEditor({ open, onToggle, date, onSaved, ref, focusRequested, onFocused }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const session = useRef<NoteSession | null>(null);
  const [status, setStatus] = useState<Status>("loading");
  const [error, setError] = useState("");
  const saved = useRef(onSaved);
  saved.current = onSaved;
  const language = useLanguage();

  useEffect(() => {
    const s = new NoteSession(date, host.current!, (next, message) => {
      setStatus(next);
      setError(message);
    }, () => saved.current());
    session.current = s;
    void s.load();
    const onFocus = () => void s.refresh();
    window.addEventListener("focus", onFocus);
    // Cambio desde la API (`ops.rs`): se recarga si no hay nada sin guardar; si lo hay, al
    // guardar salta el aviso de conflicto de siempre.
    const offChanged = listen<{ date: string | null }>("note-changed", ({ payload }) => {
      if (payload.date === date) void s.refresh();
    });
    return () => {
      window.removeEventListener("focus", onFocus);
      void offChanged.then((f) => f());
      s.destroy();
    };
  }, [date]);

  // Espera a que la sección esté desplegada: un editor oculto no recibe el foco.
  useEffect(() => {
    if (!focusRequested || !open) return;
    session.current?.focusEnd();
    onFocused();
  }, [focusRequested, open, onFocused]);

  // Los textos de dentro del editor no los pinta React.
  useEffect(() => session.current?.relabel(), [language]);

  useImperativeHandle(ref, () => ({
    flush: () => session.current?.flush() ?? Promise.resolve(true),
  }), []);

  return (
    <section className="note" aria-labelledby="note-title">
      <div className="section-head">
        <h2 id="note-title">
          <PanelToggle open={open} controls="note-body" onToggle={onToggle}>
            {t("note.title")}
          </PanelToggle>
        </h2>
        <span className="status" role="status">
          {status === "dirty" ? t("note.saving") : ""}
        </span>
      </div>

      {status === "conflict" && (
        <div className="alert" role="alert">
          <p>{t("note.conflict")}</p>
          <div className="alert-actions">
            <button type="button" onClick={() => void session.current?.load()}>
              {t("note.loadFile")}
            </button>
            <button type="button" onClick={() => void session.current?.keepMine()}>
              {t("note.keepMine")}
            </button>
          </div>
        </div>
      )}
      {(status === "readError" || status === "saveError") && (
        <div className="alert" role="alert">
          <p>{error}</p>
          <div className="alert-actions">
            <button
              type="button"
              onClick={() =>
                void (status === "readError" ? session.current?.load() : session.current?.flush())
              }
            >
              {t("note.retry")}
            </button>
          </div>
        </div>
      )}

      {/* Plegado sigue montado: conserva cursor, historial y guardado pendiente. */}
      <div
        id="note-body"
        ref={host}
        className="note-editor"
        hidden={!open}
        aria-busy={status === "loading"}
      />
    </section>
  );
}

/** Estado de edición de la nota de un día, fuera de React para no depender de sus renders. */
class NoteSession {
  private view: EditorView;
  private editable = new Compartment();
  private labels = new Compartment();
  /** Contenido del archivo tal y como está en disco; `null` si no existe. */
  private base: string | null = null;
  /**
   * Sin archivo, lo que se mostró al abrir el día (la plantilla de `note.template`, o nada):
   * la nota no se crea hasta que se cambia. Con saltos de línea `\n`, como el editor.
   */
  private initial = "";
  private eol = "\n";
  private loaded = false;
  private conflict = false;
  private destroyed = false;
  private timer: number | undefined;
  /** Guardado en curso: las escrituras nunca se solapan. */
  private saving: Promise<boolean> | null = null;
  private keepInPlace: ResizeObserver;
  /** Se pidió el cursor antes de cargar la nota: se pone al terminar. */
  private wantsFocus = false;

  constructor(
    private date: string,
    parent: HTMLElement,
    private report: (status: Status, message: string) => void,
    private onSaved: () => void,
  ) {
    this.view = new EditorView({ parent, state: this.createState("", true) });
    this.keepInPlace = keepTextInPlace(this.view.scrollDOM);
  }

  private createState(doc: string, locked: boolean) {
    return EditorState.create({
      doc,
      extensions: [
        history(),
        keymap.of([
          { key: "Mod-s", preventDefault: true, run: () => (void this.flush(), true) },
          ...markdownKeymap,
          ...defaultKeymap,
          ...historyKeymap,
          // Tab / Mayús+Tab sangran la línea (listas anidadas). Para salir del editor con
          // el teclado: Esc y luego Tab, como en cualquier editor CodeMirror.
          indentWithTab,
        ]),
        // Tabulador real, como Obsidian por defecto: anida bien bajo "- " y bajo "1. ".
        indentUnit.of("\t"),
        markdown({ base: markdownLanguage, addKeymap: false }),
        syntaxHighlighting(highlight),
        livePreview,
        EditorView.lineWrapping,
        this.labels.of(labels()),
        this.editable.of(readOnly(locked)),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) this.schedule();
        }),
      ],
    });
  }

  /** Textos del editor en el idioma actual. */
  relabel() {
    this.view.dispatch({ effects: this.labels.reconfigure(labels()) });
  }

  private set(status: Status, message = "") {
    if (!this.destroyed) this.report(status, message);
  }

  private content() {
    return this.view.state.doc.toString().replaceAll("\n", this.eol);
  }

  private isDirty() {
    if (!this.loaded) return false;
    if (this.base === null) return this.view.state.doc.toString() !== this.initial;
    return this.content() !== this.base;
  }

  async load() {
    window.clearTimeout(this.timer);
    try {
      const text = await api.readNote(this.date);
      // Un día sin nota empieza con la plantilla del hook, si lo hay. Si falla, vacía.
      const template = text === null ? await api.noteTemplate(this.date).catch(() => null) : null;
      if (this.destroyed) return;
      this.show(text, template);
    } catch (e) {
      // El editor queda bloqueado: escribir sobre algo que no se pudo leer lo destruiría.
      this.set("readError", errorText(e));
    }
  }

  private show(text: string | null, template: string | null = null) {
    this.base = text;
    const doc = text ?? template ?? "";
    this.eol = doc.includes("\r\n") ? "\r\n" : "\n";
    this.initial = text === null ? doc.replace(/\r\n?/g, "\n") : "";
    this.loaded = true;
    this.conflict = false;
    this.view.setState(this.createState(doc, false));
    this.set("saved");
    if (this.wantsFocus) this.focusEnd();
  }

  /** Cursor al final de la nota. Si aún no está cargada, al cargarla. */
  focusEnd() {
    if (!this.loaded) {
      this.wantsFocus = true;
      return;
    }
    this.wantsFocus = false;
    const end = this.view.state.doc.length;
    this.view.dispatch({ selection: { anchor: end }, scrollIntoView: true });
    this.view.focus();
  }

  /** Al volver a la ventana, recoge los cambios hechos desde Obsidian u otro editor. */
  async refresh() {
    if (!this.loaded || this.conflict || this.saving || this.isDirty()) return;
    try {
      const text = await api.readNote(this.date);
      if (this.destroyed || this.saving || this.isDirty() || text === this.base) return;
      this.show(text);
    } catch (e) {
      console.error(e);
    }
  }

  private schedule() {
    if (!this.loaded || this.conflict) return;
    this.set("dirty");
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.flush(), SAVE_DELAY);
  }

  async flush(): Promise<boolean> {
    window.clearTimeout(this.timer);
    if (this.conflict) return false;
    if (this.saving && !(await this.saving)) return false;
    // Pudo escribirse más texto, o empezar otro guardado, durante la espera.
    if (this.saving) return this.flush();
    if (!this.isDirty()) {
      if (this.loaded) this.set("saved");
      return true;
    }
    this.saving = this.save().finally(() => (this.saving = null));
    return this.saving;
  }

  private async save(): Promise<boolean> {
    const content = this.content();
    try {
      if (!(await api.writeNote(this.date, content, this.base))) {
        this.conflict = true;
        this.set("conflict");
        return false;
      }
    } catch (e) {
      this.set("saveError", errorText(e));
      return false;
    }
    this.base = content;
    if (!this.isDirty()) this.set("saved");
    this.onSaved();
    return true;
  }

  /** Conflicto resuelto a favor del editor: la versión del disco pasa a ser la base. */
  async keepMine() {
    try {
      this.base = await api.readNote(this.date);
      this.conflict = false;
      await this.flush();
    } catch (e) {
      this.set("saveError", errorText(e));
    }
  }

  destroy() {
    this.destroyed = true;
    window.clearTimeout(this.timer);
    this.keepInPlace.disconnect();
    this.view.destroy();
  }
}

const labels = () => [
  EditorView.contentAttributes.of({ "aria-label": t("note.label"), spellcheck: "true" }),
  placeholder(t("note.placeholder")),
];

/**
 * Plegar o desplegar lo que hay encima (tareas, calendario) mueve el borde superior de la
 * nota. Se compensa el desplazamiento para que el texto no se mueva en pantalla: la nota
 * destapa o tapa líneas por arriba en lugar de arrastrar su contenido.
 */
function keepTextInPlace(scroller: HTMLElement) {
  let lastTop: number | null = null;
  const observer = new ResizeObserver(() => {
    const rect = scroller.getBoundingClientRect();
    // Plegada no tiene posición: al volver a mostrarse solo se toma la referencia.
    if (rect.height === 0) {
      lastTop = null;
      return;
    }
    if (lastTop !== null && rect.top !== lastTop) scroller.scrollTop += rect.top - lastTop;
    lastTop = rect.top;
  });
  observer.observe(scroller);
  return observer;
}
