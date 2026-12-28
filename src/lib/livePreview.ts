/**
 * Vista en vivo al estilo Obsidian: la sintaxis Markdown se oculta salvo en las
 * líneas donde está el cursor. El documento sigue siendo siempre Markdown plano.
 */
import { syntaxTree } from "@codemirror/language";
import { EditorState, Range } from "@codemirror/state";
import {
  Decoration,
  DecorationSet,
  EditorView,
  ViewPlugin,
  ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { openUrl } from "@tauri-apps/plugin-opener";
import { t } from "./i18n";

const HIDDEN_MARKS = new Set([
  "HeaderMark",
  "EmphasisMark",
  "StrikethroughMark",
  "CodeMark",
  "QuoteMark",
]);

const LINE_CLASS: Record<string, string> = {
  ATXHeading1: "md-h1",
  ATXHeading2: "md-h2",
  ATXHeading3: "md-h3",
  ATXHeading4: "md-h4",
  ATXHeading5: "md-h4",
  ATXHeading6: "md-h4",
  Blockquote: "md-quote",
  FencedCode: "md-codeblock",
};

class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const el = document.createElement("span");
    el.className = "md-bullet";
    el.textContent = "•";
    return el;
  }
}

class CheckboxWidget extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(other: CheckboxWidget) {
    return other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const el = document.createElement("input");
    el.type = "checkbox";
    el.className = "md-check";
    el.checked = this.checked;
    el.setAttribute("aria-label", t("note.checkbox"));
    el.addEventListener("mousedown", (e) => e.preventDefault());
    el.addEventListener("change", () => {
      const from = view.posAtDOM(el);
      view.dispatch({ changes: { from: from + 1, to: from + 2, insert: el.checked ? "x" : " " } });
    });
    return el;
  }
  ignoreEvent() {
    return true;
  }
}

class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const el = document.createElement("span");
    el.className = "md-rule";
    return el;
  }
}

const hide = Decoration.replace({});
const bullet = Decoration.replace({ widget: new BulletWidget() });
const rule = Decoration.replace({ widget: new RuleWidget() });

function build(view: EditorView): DecorationSet {
  const { state } = view;
  const { doc } = state;
  const deco: Range<Decoration>[] = [];

  const editing = (from: number, to: number) =>
    view.hasFocus &&
    state.selection.ranges.some(
      (r) => r.from <= doc.lineAt(to).to && r.to >= doc.lineAt(from).from,
    );
  // Un replace no puede cruzar saltos de línea desde un ViewPlugin.
  const replace = (from: number, to: number, d: Decoration) => {
    if (from < to && to <= doc.lineAt(from).to) deco.push(d.range(from, to));
  };

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node) => {
        const lineClass = LINE_CLASS[node.name];
        if (lineClass) {
          const first = doc.lineAt(Math.max(node.from, from)).number;
          const last = doc.lineAt(Math.min(node.to, to)).number;
          for (let n = first; n <= last; n++) {
            deco.push(Decoration.line({ class: lineClass }).range(doc.line(n).from));
          }
        }
        if (node.name === "InlineCode") {
          deco.push(Decoration.mark({ class: "md-code" }).range(node.from, node.to));
        }
        if (node.name === "Link") {
          const url = node.node.getChild("URL");
          if (!url) return; // [texto] suelto: no es un enlace
          const marks = node.node.getChildren("LinkMark");
          const href = doc.sliceString(url.from, url.to);
          deco.push(
            Decoration.mark({
              class: "md-link",
              attributes: { "data-href": href, title: t("note.linkHint", { href }) },
            }).range(node.from, node.to),
          );
          if (marks.length > 1 && !editing(node.from, node.to)) {
            replace(marks[0].from, marks[0].to, hide);
            replace(marks[1].from, node.to, hide);
          }
          return;
        }
        if (editing(node.from, node.to)) return;

        if (node.name === "HorizontalRule") {
          replace(node.from, node.to, rule);
        } else if (node.name === "TaskMarker") {
          const checked = doc.sliceString(node.from + 1, node.to - 1) !== " ";
          replace(node.from, node.to, Decoration.replace({ widget: new CheckboxWidget(checked) }));
        } else if (node.name === "ListMark") {
          if (node.node.parent?.parent?.name !== "BulletList") return;
          const isTask = node.node.parent.getChild("Task");
          if (isTask) replace(node.from, isTask.from, hide);
          else replace(node.from, node.to, bullet);
        } else if (HIDDEN_MARKS.has(node.name)) {
          const isLead = node.name === "HeaderMark" || node.name === "QuoteMark";
          const space = isLead && doc.sliceString(node.to, node.to + 1) === " " ? 1 : 0;
          replace(node.from, node.to + space, hide);
        }
      },
    });
  }
  return Decoration.set(deco, true);
}

export const livePreview = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = build(view);
    }
    update(u: ViewUpdate) {
      if (
        u.docChanged ||
        u.selectionSet ||
        u.viewportChanged ||
        u.focusChanged ||
        syntaxTree(u.startState) !== syntaxTree(u.state)
      ) {
        this.decorations = build(u.view);
      }
    }
  },
  {
    decorations: (p) => p.decorations,
    eventHandlers: {
      mousedown(e) {
        if (!e.ctrlKey && !e.metaKey) return false;
        const href = (e.target as Element).closest<HTMLElement>("[data-href]")?.dataset.href;
        if (!href || !/^(https?:|mailto:)/i.test(href)) return false;
        e.preventDefault();
        openUrl(href).catch(console.error);
        return true;
      },
    },
  },
);

export const readOnly = (value: boolean) => [
  EditorState.readOnly.of(value),
  EditorView.editable.of(!value),
];
