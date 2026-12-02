import { EditorView } from "@codemirror/view";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

// Colours come from cscl-ui and --absinthe-* variables (design jet-01), so the editor follows data-theme with no JS.
const base = EditorView.theme({
  "&": { height: "100%", backgroundColor: "var(--color-surface)", color: "var(--color-text)", fontSize: "12.5px" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "var(--absinthe-code-line)" },
  ".cm-gutters": { backgroundColor: "var(--color-surface)", color: "var(--absinthe-inlay-hint)", border: "none" },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 16px 0 12px", minWidth: "44px" },
  ".cm-activeLine": { backgroundColor: "var(--absinthe-current-line)" },
  ".cm-activeLineGutter": { backgroundColor: "var(--absinthe-current-line)", color: "var(--color-text)" },
  ".cm-cursor": { borderLeftColor: "var(--color-accent)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "color-mix(in srgb, var(--color-accent) 22%, transparent) !important",
  },
  ".cm-panels": { backgroundColor: "var(--color-surface-raised)", color: "var(--color-text)", borderColor: "var(--color-border)" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--color-accent-2) 30%, transparent)" },
  ".cm-matchingBracket": { backgroundColor: "color-mix(in srgb, var(--color-accent) 18%, transparent)", outline: "none" },
});

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.modifier, t.operatorKeyword, t.definitionKeyword, t.self], color: "var(--absinthe-syntax-keyword)" },
  { tag: [t.string, t.special(t.string), t.character, t.regexp], color: "var(--absinthe-syntax-string)" },
  { tag: [t.number, t.bool, t.null, t.atom], color: "var(--absinthe-syntax-number)" },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "var(--absinthe-syntax-comment)", fontStyle: "italic" },
  { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName)], color: "var(--absinthe-syntax-type)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], color: "var(--absinthe-syntax-function)" },
  { tag: [t.macroName, t.annotation, t.meta, t.processingInstruction], color: "var(--absinthe-syntax-macro)" },
  { tag: [t.attributeName, t.propertyName, t.heading], color: "var(--absinthe-syntax-type)" },
  { tag: [t.operator, t.punctuation, t.bracket], color: "var(--color-text-muted)" },
]);

export const cmTheme = [base, syntaxHighlighting(highlight)];
