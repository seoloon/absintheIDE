import { StreamLanguage, type Language } from "@codemirror/language";
import { highlightTree, tagHighlighter, tags as t } from "@lezer/highlight";
import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { yaml } from "@codemirror/lang-yaml";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { shell } from "@codemirror/legacy-modes/mode/shell";
import { python } from "@codemirror/legacy-modes/mode/python";
import { go } from "@codemirror/legacy-modes/mode/go";
import { diff } from "@codemirror/legacy-modes/mode/diff";
import { powerShell } from "@codemirror/legacy-modes/mode/powershell";

const stream = (m: Parameters<typeof StreamLanguage.define>[0]) => StreamLanguage.define(m);

/** The grammar of a fence's language (`rust`, `ts`, `sh`…), `null` for one we do not know (shown as plain text). */
function languageOf(lang: string): Language | null {
  switch (lang.toLowerCase().split(/[\s{]/)[0]) {
    case "rust": case "rs": return rust().language;
    case "ts": case "typescript": return javascript({ typescript: true }).language;
    case "tsx": return javascript({ typescript: true, jsx: true }).language;
    case "js": case "javascript": case "mjs": case "node": return javascript().language;
    case "jsx": return javascript({ jsx: true }).language;
    case "json": case "jsonc": return json().language;
    case "css": case "scss": return css().language;
    case "html": case "xml": case "svg": case "vue": return html().language;
    case "yaml": case "yml": return yaml().language;
    case "toml": return stream(toml);
    case "sh": case "bash": case "shell": case "zsh": case "console": return stream(shell);
    case "ps1": case "powershell": case "pwsh": return stream(powerShell);
    case "py": case "python": return stream(python);
    case "go": case "golang": return stream(go);
    case "diff": case "patch": return stream(diff);
    default: return null;
  }
}

const highlighter = tagHighlighter([
  { tag: [t.keyword, t.controlKeyword, t.modifier, t.operatorKeyword, t.definitionKeyword, t.self], class: "keyword" },
  { tag: [t.string, t.special(t.string), t.character, t.regexp], class: "string" },
  { tag: [t.number, t.bool, t.null, t.atom], class: "number" },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], class: "comment" },
  { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName), t.attributeName, t.propertyName, t.heading], class: "type" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], class: "function" },
  { tag: [t.macroName, t.annotation, t.meta, t.processingInstruction], class: "macro" },
  { tag: [t.inserted], class: "string" },
  { tag: [t.deleted], class: "danger" },
]);

/** The colour of a class above: the editor's own syntax variables, so a code block reads like the editor. */
export const COLORS: Record<string, string> = {
  keyword: "var(--absinthe-syntax-keyword)", string: "var(--absinthe-syntax-string)", number: "var(--absinthe-syntax-number)",
  comment: "var(--absinthe-syntax-comment)", type: "var(--absinthe-syntax-type)", function: "var(--absinthe-syntax-function)",
  macro: "var(--absinthe-syntax-macro)", danger: "var(--color-danger)",
};

export interface Span { text: string; cls?: string }

/** `code` cut into spans with the class of each coloured piece; one plain span when the language is unknown. */
export function highlight(code: string, lang: string | undefined): Span[] {
  const language = lang ? languageOf(lang) : null;
  if (!language || code.length > 200_000) return [{ text: code }];
  const spans: Span[] = [];
  let at = 0;
  highlightTree(language.parser.parse(code), highlighter, (from, to, cls) => {
    if (from > at) spans.push({ text: code.slice(at, from) });
    spans.push({ text: code.slice(from, to), cls });
    at = to;
  });
  if (at < code.length) spans.push({ text: code.slice(at) });
  return spans;
}
