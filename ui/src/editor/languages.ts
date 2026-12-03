import { EditorState, type Extension } from "@codemirror/state";
import { StreamLanguage } from "@codemirror/language";
import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { markdown } from "@codemirror/lang-markdown";
import { yaml } from "@codemirror/lang-yaml";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { semanticTokens } from "../lsp/semanticTokens";

export const isSlint = (path: string) => /\.slint$/i.test(path);

/** Syntax highlighting by file extension. `.slint` has no Lezer grammar: slint-lsp's semantic tokens colour it. */
export function languageFor(path: string): Extension[] {
  const ext = path.toLowerCase().split(".").pop() ?? "";
  switch (ext) {
    case "rs": return [rust()];
    case "ts": return [javascript({ typescript: true })];
    case "tsx": return [javascript({ typescript: true, jsx: true })];
    case "js": case "mjs": case "cjs": return [javascript()];
    case "jsx": return [javascript({ jsx: true })];
    case "json": return [json()];
    case "css": return [css()];
    case "html": case "htm": return [html()];
    case "md": case "markdown": return [markdown()];
    case "yaml": case "yml": return [yaml()];
    case "toml": return [StreamLanguage.define(toml)];
    case "slint": return [semanticTokens, EditorState.languageData.of(() => [{ commentTokens: { line: "//", block: { open: "/*", close: "*/" } } }])];
    default: return [];
  }
}

const NAMES: Record<string, string> = {
  rs: "Rust", ts: "TypeScript", tsx: "TypeScript JSX", js: "JavaScript", mjs: "JavaScript", cjs: "JavaScript", jsx: "JavaScript JSX",
  json: "JSON", css: "CSS", html: "HTML", htm: "HTML", md: "Markdown", markdown: "Markdown", yaml: "YAML", yml: "YAML", toml: "TOML", slint: "Slint",
};

/** Language name for the status bar. */
export function languageName(path: string): string {
  return NAMES[path.toLowerCase().split(".").pop() ?? ""] ?? "Texte brut";
}
