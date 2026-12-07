import { useEffect, useState } from "react";
import { MarkdownText } from "@coresys/cscl-ui/markdown";
import { Button } from "@coresys/cscl-ui";
import { tr } from "../lib/i18n.ts";

/** The user guide, built into the app (the same pages as `docs/book`), readable offline. */
const PAGES = import.meta.glob<string>("../../../docs/book/src/*.md", { query: "?raw", import: "default", eager: true });
const WIT = import.meta.glob<string>("../../../crates/plugins/wit/*.wit", { query: "?raw", import: "default", eager: true });

const page = (name: string) => (PAGES[`../../../docs/book/src/${name}`] ?? "").replace(/\{\{#include [^}]*\.wit\}\}/, () => Object.values(WIT)[0] ?? "");
// The summary's links, in its order.
const SUMMARY = [...page("SUMMARY.md").matchAll(/\[([^\]]+)\]\(([^)]+\.md)\)/g)].map(([, title, file]) => ({ title, file }));

/** A cell without its code delimiters (a backtick inside `` ` `` stays). */
const unquote = (cell: string) => cell.replace(/``\s?(.*?)\s?``|`([^`]*)`/g, (_, double, single) => double ?? single);

/** The page cut at its tables: text as it is, a table as its rows of cells. */
function blocks(markdown: string): (string | string[][])[] {
  return markdown.split(/((?:^\|.*\|[ \t]*\r?\n?)+)/m).map((part) =>
    !part.startsWith("|") ? part : part.trim().split(/\r?\n/).filter((l) => !/^\|[-| :]+\|$/.test(l)).map((l) => l.slice(1, -1).split("|").map((c) => c.trim())));
}

/** Opened by F1 or the palette (`absinthe:help`). */
export function HelpDialog() {
  const [file, setFile] = useState<string | null>(null);
  useEffect(() => {
    const open = () => setFile((f) => f ?? SUMMARY[0].file);
    window.addEventListener("absinthe:help", open);
    return () => window.removeEventListener("absinthe:help", open);
  }, []);
  if (!file) return null;
  const close = () => setFile(null);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40" onMouseDown={close}>
      <div role="dialog" aria-label={tr("helpDialog.help")} className="flex h-[80vh] w-[min(960px,92vw)] overflow-hidden rounded-[14px] border border-border bg-surface-raised shadow-[var(--shadow-float)]"
        onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => e.key === "Escape" && close()}>
        <nav className="flex w-56 shrink-0 flex-col gap-0.5 overflow-auto border-r border-border p-2">
          {SUMMARY.map((p) => (
            <button key={p.file} type="button" autoFocus={p.file === file} aria-current={p.file === file ? "page" : undefined}
              className={`rounded-md px-2 py-1 text-left text-[13px] hover:bg-surface-hover ${p.file === file ? "bg-surface-hover text-text" : "text-text-muted"}`} onClick={() => setFile(p.file)}>
              {p.title}
            </button>
          ))}
          <span className="flex-1" />
          <Button size="sm" variant="ghost" onClick={close}>{tr("helpDialog.close")}</Button>
        </nav>
        <article key={file} className="selectable flex min-w-0 flex-1 flex-col gap-3 overflow-auto p-6 text-[13px] leading-relaxed">
          {blocks(page(file)).map((b, i) => typeof b === "string" ? <MarkdownText key={i} text={b} /> : (
            // `MarkdownText` has no tables.
            <table key={i} className="w-full border-collapse text-left">
              <tbody>
                {b.map((row, r) => (
                  <tr key={r} className="border-b border-border">
                    {row.map((cell, c) => { const Tag = r === 0 ? "th" : "td"; return <Tag key={c} className="py-1 pr-3 align-top">{unquote(cell)}</Tag>; })}
                  </tr>
                ))}
              </tbody>
            </table>
          ))}
        </article>
      </div>
    </div>
  );
}
