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
  // Language servers (jet-01 Main): wavy underlines and the diagnostic card.
  ".cm-lintRange": { backgroundImage: "none", textDecoration: "underline wavy", textUnderlineOffset: "4px", textDecorationThickness: "1px" },
  ".cm-lintRange-error": { textDecorationColor: "var(--color-danger)" },
  ".cm-lintRange-warning": { textDecorationColor: "color-mix(in srgb, var(--color-accent-2) 75%, transparent)" },
  ".cm-lintRange-info, .cm-lintRange-hint": { textDecorationColor: "var(--color-text-muted)" },
  ".cm-lintRange-active": { backgroundColor: "transparent" },
  ".cm-tooltip": {
    backgroundColor: "var(--color-surface-raised)", color: "var(--color-text)", border: "1px solid var(--color-border)",
    borderRadius: "10px", boxShadow: "var(--shadow-float)", fontFamily: "var(--font-sans)", fontSize: "12.5px", overflow: "hidden",
  },
  ".cm-tooltip-section:not(:first-child)": { borderTop: "1px solid var(--color-border)" },
  ".cm-tooltip-lint": { width: "440px", maxWidth: "80vw" },
  ".cm-diagnostic": {
    display: "grid", gridTemplateColumns: "16px 1fr", columnGap: "10px", rowGap: "4px", padding: "12px 14px",
    border: "none", borderBottom: "1px solid var(--color-border)", whiteSpace: "pre-wrap",
  },
  ".cm-diagnostic:last-child": { borderBottom: "none" },
  // « Copier » (icon button, top right), styled like the card's corrections: 6 px radius, hover background.
  ".cm-diagnostic:has(.cm-diagnostic-copy)": { position: "relative", paddingRight: "44px" },
  ".cm-diagnostic-copy": {
    position: "absolute", top: "9px", right: "10px", width: "24px", height: "24px", padding: "0", border: "none",
    borderRadius: "6px", background: "transparent", color: "var(--color-text-muted)", cursor: "pointer",
  },
  ".cm-diagnostic-copy:hover": { backgroundColor: "var(--color-surface-hover)", color: "var(--color-text)" },
  ".cm-diagnostic-copy::before": {
    content: '""', position: "absolute", inset: "5px", backgroundColor: "currentColor",
    // lucide « copy »
    mask: `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.75' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect width='14' height='14' x='8' y='8' rx='2' ry='2'/%3E%3Cpath d='M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2'/%3E%3C/svg%3E") center / contain no-repeat`,
  },
  // lucide « check » once copied
  ".cm-diagnostic-copy.cm-diagnostic-copied": { color: "var(--color-accent)" },
  ".cm-diagnostic-copied::before": {
    mask: `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.75' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M20 6 9 17l-5-5'/%3E%3C/svg%3E") center / contain no-repeat`,
  },
  ".cm-diagnostic::before": {
    content: '""', gridRow: "span 2", width: "16px", height: "16px", marginTop: "1px", backgroundColor: "currentColor",
    // lucide « circle-x »
    mask: `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.75' stroke-linecap='round'%3E%3Ccircle cx='12' cy='12' r='9.5'/%3E%3Cpath d='m15 9-6 6M9 9l6 6'/%3E%3C/svg%3E") center / contain no-repeat`,
  },
  ".cm-diagnostic-error::before": { color: "var(--color-danger)" },
  ".cm-diagnostic-warning::before": { color: "var(--color-accent-2)" },
  ".cm-diagnostic-info::before, .cm-diagnostic-hint::before": { color: "var(--color-text-muted)" },
  ".cm-diagnosticText code": { fontFamily: "var(--font-mono)", color: "var(--absinthe-syntax-type)" },
  ".cm-diagnosticSource": { gridColumn: "2", fontFamily: "var(--font-mono)", fontSize: "11px", color: "var(--color-text-muted)", opacity: "1" },
  // The selected item's documentation is a child placed beside the list: not clipped by it.
  ".cm-tooltip.cm-tooltip-autocomplete": { overflow: "visible" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul": { fontFamily: "var(--font-mono)", padding: "4px" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li": { borderRadius: "6px", padding: "2px 8px" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]": { backgroundColor: "var(--color-accent-muted)", color: "var(--color-text)" },
  ".cm-lsp-documentation": { padding: "8px 12px", maxWidth: "560px", maxHeight: "320px", overflow: "auto" },
  ".cm-lsp-documentation pre, .cm-lsp-documentation code": { fontFamily: "var(--font-mono)" },
  // A long signature wraps in the 400 px beside the completion list rather than scrolling sideways.
  ".cm-lsp-completion-documentation pre": { whiteSpace: "pre-wrap", overflowWrap: "anywhere" },
  ".cm-lsp-documentation hr": { border: "none", borderTop: "1px solid var(--color-border)", margin: "6px 0" },
  // Code actions (jet-01 Main: rows of 30 px, light bulb and `Alt ↵` on the first, the first highlighted).
  ".cm-lsp-actions": { padding: "6px" },
  ".cm-lsp-action": { display: "flex", alignItems: "center", gap: "8px", height: "30px", padding: "0 10px 0 8px", borderRadius: "6px", whiteSpace: "nowrap", cursor: "pointer" },
  ".cm-lsp-action:hover": { backgroundColor: "var(--color-surface-hover)" },
  ".cm-lsp-action[aria-selected=true]": { backgroundColor: "var(--color-accent-muted)" },
  ".cm-lsp-action-bulb": { width: "14px", flexShrink: "0", color: "var(--color-accent-2)" },
  ".cm-lsp-action-title": { flex: "1", minWidth: "0", overflow: "hidden", textOverflow: "ellipsis" },
  ".cm-lsp-action-title code": { fontFamily: "var(--font-mono)", fontSize: "12px" },
  ".cm-lsp-action-keys": { display: "flex", gap: "4px" },
  // « Actions »: the quick actions after the corrections.
  ".cm-lsp-actions-group": { padding: "6px 8px 2px", fontSize: "11px", color: "var(--color-text-muted)" },
  ".cm-lsp-actions-group:not(:first-child)": { marginTop: "4px", borderTop: "1px solid var(--color-border)" },
  ".cm-lsp-actions-popup > ul": { margin: "0", padding: "0", listStyle: "none", borderBottom: "1px solid var(--color-border)" },
  ".cm-lsp-bulb-gutter .cm-gutterElement": { width: "16px", display: "flex", alignItems: "center", justifyContent: "flex-end" },
  ".cm-lsp-bulb-gutter .cm-gutterElement span": {
    width: "12px", height: "12px", backgroundColor: "var(--color-accent-2)", cursor: "pointer",
    // lucide « lightbulb », as in the corrections list
    mask: `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.75' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5'/%3E%3Cpath d='M9 18h6M10 22h4'/%3E%3C/svg%3E") center / contain no-repeat`,
  },
  // Runnables (jet-01 ▶, the palette's play icon): accent, a click opens « Exécuter / Tester ».
  ".cm-runnables .cm-gutterElement": { width: "16px", display: "flex", alignItems: "center", justifyContent: "center" },
  ".cm-runnable": { display: "flex", width: "16px", height: "16px", alignItems: "center", justifyContent: "center", borderRadius: "4px", color: "var(--color-accent)", cursor: "pointer" },
  ".cm-runnable:hover": { backgroundColor: "var(--color-surface-hover)" },
  ".cm-runnable svg": { width: "11px", height: "11px", fill: "currentColor" },
  // Debugging: breakpoints (danger dot, a ring while no adapter took it), the stopped line (accent-2 arrow and tint).
  ".cm-breakpoints .cm-gutterElement": { width: "16px", position: "relative", display: "flex", alignItems: "center", justifyContent: "center", cursor: "pointer" },
  ".cm-breakpoints .cm-gutterElement:hover:empty::before": {
    content: '""', width: "9px", height: "9px", borderRadius: "50%", backgroundColor: "color-mix(in srgb, var(--color-danger) 35%, transparent)",
  },
  ".cm-breakpoint": { width: "9px", height: "9px", borderRadius: "50%", backgroundColor: "var(--color-danger)" },
  ".cm-breakpoint-unverified": { backgroundColor: "transparent", boxShadow: "inset 0 0 0 1.5px var(--color-text-muted)" },
  ".cm-breakpoint-condition": { borderRadius: "2px", transform: "rotate(45deg) scale(0.9)" },
  ".cm-debug-here": {
    position: "absolute", inset: "0", margin: "auto", width: "11px", height: "11px", backgroundColor: "var(--color-accent-2)",
    mask: `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E%3Cpath d='M3 6h11l7 6-7 6H3Z' fill='black'/%3E%3C/svg%3E") center / contain no-repeat`,
  },
  ".cm-debug-line": { backgroundColor: "color-mix(in srgb, var(--color-accent-2) 14%, transparent)" },
  // `.slint`: slint-lsp's semantic tokens (ui/src/lsp/semanticTokens.ts), with the colours of `highlight` below.
  ".cm-sem-keyword": { color: "var(--absinthe-syntax-keyword)" },
  ".cm-sem-string": { color: "var(--absinthe-syntax-string)" },
  ".cm-sem-number, .cm-sem-enumMember": { color: "var(--absinthe-syntax-number)" },
  ".cm-sem-comment": { color: "var(--absinthe-syntax-comment)", fontStyle: "italic" },
  ".cm-sem-type, .cm-sem-enum, .cm-sem-property": { color: "var(--absinthe-syntax-type)" },
  ".cm-sem-function": { color: "var(--absinthe-syntax-function)" },
  ".cm-sem-macro": { color: "var(--absinthe-syntax-macro)" },
  ".cm-sem-operator": { color: "var(--color-text-muted)" },
  ".cm-lsp-inlay-hint": { color: "var(--absinthe-inlay-hint)" },
  ".cm-lsp-reference-panel": { fontFamily: "var(--font-mono)" },
  ".cm-lsp-reference-panel .cm-lsp-reference[aria-selected]": { backgroundColor: "var(--color-accent-muted)" },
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
