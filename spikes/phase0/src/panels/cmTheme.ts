import { EditorView } from "@codemirror/view";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

// Colours come from cscl-ui CSS variables, so the editor follows data-theme with no JS.
const base = EditorView.theme({
  "&": { height: "100%", backgroundColor: "var(--color-surface)", color: "var(--color-text)", fontSize: "13px" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.55" },
  ".cm-gutters": { backgroundColor: "var(--color-surface)", color: "var(--color-text-muted)", border: "none" },
  ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "var(--color-surface-hover)" },
  ".cm-cursor": { borderLeftColor: "var(--color-accent)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "color-mix(in srgb, var(--color-accent) 28%, transparent) !important",
  },
  ".cm-panels": { backgroundColor: "var(--color-surface-raised)", color: "var(--color-text)" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--color-accent-2) 35%, transparent)" },
});

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.modifier], color: "var(--color-swatch-purple)" },
  { tag: [t.string, t.special(t.string)], color: "var(--color-swatch-emerald)" },
  { tag: [t.number, t.bool, t.null], color: "var(--color-swatch-orange)" },
  { tag: [t.comment, t.lineComment, t.blockComment], color: "var(--color-text-muted)", fontStyle: "italic" },
  { tag: [t.typeName, t.className, t.namespace], color: "var(--color-swatch-cyan)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName], color: "var(--color-swatch-blue)" },
  { tag: [t.attributeName, t.propertyName], color: "var(--color-swatch-amber)" },
  { tag: [t.operator, t.punctuation], color: "var(--color-text-muted)" },
]);

export const cmTheme = [base, syntaxHighlighting(highlight)];
