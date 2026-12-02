/** File-type badge shown before a file name (tabs, tree): short label + colour token (design jet-01). */
export interface FileType { label: string; color: string }

const TYPES: Record<string, FileType> = {
  rs: { label: "rs", color: "var(--color-swatch-orange)" },
  ts: { label: "ts", color: "var(--absinthe-syntax-type)" },
  tsx: { label: "tsx", color: "var(--absinthe-syntax-type)" },
  js: { label: "js", color: "var(--absinthe-syntax-function)" },
  jsx: { label: "jsx", color: "var(--absinthe-syntax-function)" },
  mjs: { label: "js", color: "var(--absinthe-syntax-function)" },
  json: { label: "{}", color: "var(--absinthe-syntax-type)" },
  toml: { label: "⚙", color: "var(--color-text-muted)" },
  yaml: { label: "yml", color: "var(--color-text-muted)" },
  yml: { label: "yml", color: "var(--color-text-muted)" },
  md: { label: "md", color: "var(--color-text-muted)" },
  css: { label: "css", color: "var(--absinthe-syntax-keyword)" },
  html: { label: "<>", color: "var(--absinthe-syntax-number)" },
  slint: { label: "sl", color: "var(--color-accent)" },
};

export function fileType(name: string): FileType | null {
  const ext = name.toLowerCase().split(".").pop() ?? "";
  return name.includes(".") ? (TYPES[ext] ?? null) : null;
}
