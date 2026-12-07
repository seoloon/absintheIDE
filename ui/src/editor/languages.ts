import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { ViewPlugin } from "@codemirror/view";
import { StreamLanguage, type StreamParser } from "@codemirror/language";
import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { markdown } from "@codemirror/lang-markdown";
import { yaml } from "@codemirror/lang-yaml";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { semanticTokens } from "../lsp/semanticTokens";
import { contributions } from "../plugins/store";
import { tr } from "../lib/i18n.ts";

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
    default: return pluginHighlight(ext);
  }
}

/** The legacy modes a plugin's language may name (`highlight = "lua"`): loaded when a file needs one. */
const MODES: Record<string, () => Promise<StreamParser<unknown>>> = {
  clojure: () => import("@codemirror/legacy-modes/mode/clojure").then((m) => m.clojure),
  cmake: () => import("@codemirror/legacy-modes/mode/cmake").then((m) => m.cmake),
  crystal: () => import("@codemirror/legacy-modes/mode/crystal").then((m) => m.crystal),
  d: () => import("@codemirror/legacy-modes/mode/d").then((m) => m.d),
  diff: () => import("@codemirror/legacy-modes/mode/diff").then((m) => m.diff),
  dockerfile: () => import("@codemirror/legacy-modes/mode/dockerfile").then((m) => m.dockerFile),
  erlang: () => import("@codemirror/legacy-modes/mode/erlang").then((m) => m.erlang),
  fortran: () => import("@codemirror/legacy-modes/mode/fortran").then((m) => m.fortran),
  go: () => import("@codemirror/legacy-modes/mode/go").then((m) => m.go),
  groovy: () => import("@codemirror/legacy-modes/mode/groovy").then((m) => m.groovy),
  haskell: () => import("@codemirror/legacy-modes/mode/haskell").then((m) => m.haskell),
  julia: () => import("@codemirror/legacy-modes/mode/julia").then((m) => m.julia),
  lua: () => import("@codemirror/legacy-modes/mode/lua").then((m) => m.lua),
  nginx: () => import("@codemirror/legacy-modes/mode/nginx").then((m) => m.nginx),
  pascal: () => import("@codemirror/legacy-modes/mode/pascal").then((m) => m.pascal),
  perl: () => import("@codemirror/legacy-modes/mode/perl").then((m) => m.perl),
  powershell: () => import("@codemirror/legacy-modes/mode/powershell").then((m) => m.powerShell),
  properties: () => import("@codemirror/legacy-modes/mode/properties").then((m) => m.properties),
  protobuf: () => import("@codemirror/legacy-modes/mode/protobuf").then((m) => m.protobuf),
  python: () => import("@codemirror/legacy-modes/mode/python").then((m) => m.python),
  r: () => import("@codemirror/legacy-modes/mode/r").then((m) => m.r),
  ruby: () => import("@codemirror/legacy-modes/mode/ruby").then((m) => m.ruby),
  shell: () => import("@codemirror/legacy-modes/mode/shell").then((m) => m.shell),
  swift: () => import("@codemirror/legacy-modes/mode/swift").then((m) => m.swift),
};

function pluginHighlight(ext: string): Extension[] {
  const mode = contributions().highlights.find((h) => h.extensions.some((e) => e.toLowerCase() === ext))?.mode;
  const load = mode && Object.prototype.hasOwnProperty.call(MODES, mode) ? MODES[mode] : undefined;
  if (!load) return [];
  const slot = new Compartment();
  let asked = false;
  return [
    slot.of([]),
    ViewPlugin.define((view) => {
      if (!asked) {
        asked = true;
        void load().then((parser) => view.dispatch({ effects: slot.reconfigure(StreamLanguage.define(parser)) }));
      }
      return {};
    }),
  ];
}

const NAMES: Record<string, string> = {
  rs: "Rust", ts: "TypeScript", tsx: "TypeScript JSX", js: "JavaScript", mjs: "JavaScript", cjs: "JavaScript", jsx: "JavaScript JSX",
  json: "JSON", css: "CSS", html: "HTML", htm: "HTML", md: "Markdown", markdown: "Markdown", yaml: "YAML", yml: "YAML", toml: "TOML", slint: "Slint",
};

/** Language name for the status bar. */
export function languageName(path: string): string {
  const ext = path.toLowerCase().split(".").pop() ?? "";
  const mode = contributions().highlights.find((h) => h.extensions.some((e) => e.toLowerCase() === ext))?.mode;
  return NAMES[ext] ?? (mode ? mode[0].toUpperCase() + mode.slice(1) : tr("languages.plain_text"));
}
