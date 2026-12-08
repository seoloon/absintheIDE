import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { IDockviewPanelProps } from "dockview-react";
import { ImageOff } from "lucide-react";
import { marked, type Token, type Tokens } from "marked";
import { onCore } from "../lib/core";
import { joinPath, parentPath } from "../lib/paths";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { slug } from "./slug";
import { COLORS, highlight } from "./highlight";
import { tr } from "../lib/i18n.ts";


type Follow = (href: string) => void;

/* Markdown as React elements, never as an HTML string: raw HTML in the file is shown as text and
 * links never navigate the window (they go through `follow`). Same principle as cscl-ui MarkdownText,
 * with what a document needs: heading levels, tables, task lists, usable links.
 * shortcut: local renderer; propose it to cscl-ui as a document variant of MarkdownText. */
function inline(tokens: Token[] | undefined, follow: Follow, fallback = ""): ReactNode {
  if (!tokens) return fallback;
  return tokens.map((tok, i) => {
    switch (tok.type) {
      case "strong": return <strong key={i} className="font-semibold">{inline((tok as Tokens.Strong).tokens, follow, tok.raw)}</strong>;
      case "em": return <em key={i}>{inline((tok as Tokens.Em).tokens, follow, tok.raw)}</em>;
      case "del": return <del key={i}>{inline((tok as Tokens.Del).tokens, follow, tok.raw)}</del>;
      case "codespan": return <code key={i} className="rounded-[4px] bg-surface-raised px-1 py-px font-mono text-[0.88em]">{(tok as Tokens.Codespan).text}</code>;
      case "br": return <br key={i} />;
      case "link": {
        const l = tok as Tokens.Link;
        return (
          <a
            key={i}
            href={l.href}
            title={l.title ?? l.href}
            onClick={(e) => { e.preventDefault(); follow(l.href); }}
            className="cursor-pointer text-accent underline decoration-[color-mix(in_srgb,var(--color-accent)_45%,transparent)] underline-offset-[3px] hover:decoration-accent"
          >
            {inline(l.tokens, follow, l.text)}
          </a>
        );
      }
      case "image": {
        // shortcut: images are not loaded (would need a scoped asset protocol); the alt text stands in.
        const img = tok as Tokens.Image;
        return (
          <span key={i} title={img.href} className="inline-flex items-center gap-1 rounded-[4px] border border-border px-1.5 text-[0.9em] text-text-muted">
            <ImageOff size={12} strokeWidth={1.75} /> {img.text || "image"}
          </span>
        );
      }
      case "text":
      case "escape": {
        const t = tok as Tokens.Text;
        return <Fragment key={i}>{t.tokens ? inline(t.tokens, follow, t.raw) : t.text}</Fragment>;
      }
      default:
        return <Fragment key={i}>{tok.raw}</Fragment>;
    }
  });
}

const headingClass = [
  "",
  "mt-2 border-b border-border pb-2 text-[26px] font-semibold leading-tight tracking-[-0.02em]",
  "mt-6 border-b border-border pb-1.5 text-xl font-semibold leading-tight",
  "mt-5 text-base font-semibold",
  "mt-4 text-[14px] font-semibold",
  "mt-3 text-[13px] font-semibold",
  "mt-3 text-[13px] font-semibold text-text-muted",
];

function blocks(tokens: Token[], follow: Follow): ReactNode {
  return tokens.map((tok, i) => {
    switch (tok.type) {
      case "heading": {
        const h = tok as Tokens.Heading;
        const Tag = `h${h.depth}` as "h1";
        return <Tag key={i} id={slug(h.text)} className={headingClass[h.depth]}>{inline(h.tokens, follow, h.text)}</Tag>;
      }
      case "paragraph": return <p key={i}>{inline((tok as Tokens.Paragraph).tokens, follow)}</p>;
      case "text": {
        const t = tok as Tokens.Text;
        return <p key={i}>{inline(t.tokens, follow, t.text)}</p>;
      }
      case "list": {
        const l = tok as Tokens.List;
        const items = l.items.map((it, j) => (
          <li key={j} className={it.task ? "flex list-none items-start gap-2" : ""}>
            {it.task && <input type="checkbox" checked={!!it.checked} readOnly disabled aria-label={it.checked ? tr("markdownPreview.done") : tr("markdownPreview.to_do")} className="mt-[5px] accent-[var(--color-accent)]" />}
            <div className="flex min-w-0 flex-col gap-1.5">{blocks(it.tokens.filter((t) => t.type !== "checkbox"), follow)}</div>
          </li>
        ));
        return l.ordered
          ? <ol key={i} start={typeof l.start === "number" ? l.start : undefined} className="flex list-decimal flex-col gap-1 pl-6 marker:text-text-muted">{items}</ol>
          : <ul key={i} className="flex list-disc flex-col gap-1 pl-6 marker:text-text-muted">{items}</ul>;
      }
      case "blockquote":
        return <blockquote key={i} className="flex flex-col gap-2 border-l-2 border-accent pl-4 text-text-muted">{blocks((tok as Tokens.Blockquote).tokens, follow)}</blockquote>;
      case "code": {
        const c = tok as Tokens.Code;
        return (
          <pre key={i} className="selectable overflow-auto rounded-md border border-border bg-surface-raised p-3 font-mono text-[12.5px] leading-[1.6]">
            {highlight(c.text, c.lang).map((s, j) => (s.cls ? <span key={j} style={{ color: COLORS[s.cls], fontStyle: s.cls === "comment" ? "italic" : undefined }}>{s.text}</span> : s.text))}
          </pre>
        );
      }
      case "table": {
        const t = tok as Tokens.Table;
        const align = (a: Tokens.TableCell["align"]) => (a === "center" ? "text-center" : a === "right" ? "text-right" : "text-left");
        return (
          <div key={i} className="overflow-auto rounded-md border border-border">
            <table className="w-full border-collapse text-[13px]">
              <thead className="bg-surface-raised">
                <tr>{t.header.map((h, j) => <th key={j} className={`border-b border-border px-3 py-2 font-semibold ${align(h.align)}`}>{inline(h.tokens, follow, h.text)}</th>)}</tr>
              </thead>
              <tbody>
                {t.rows.map((r, j) => (
                  <tr key={j} className="border-b border-border last:border-0">
                    {r.map((c, k) => <td key={k} className={`px-3 py-2 align-top ${align(c.align)}`}>{inline(c.tokens, follow, c.text)}</td>)}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      }
      case "hr": return <hr key={i} className="border-border" />;
      case "space": return null;
      case "html": return <pre key={i} className="selectable whitespace-pre-wrap font-mono text-xs text-text-muted">{tok.raw}</pre>;
      default: return <p key={i}>{tok.raw}</p>;
    }
  });
}

export function MarkdownDocument({ text, follow }: { text: string; follow: Follow }) {
  return <>{blocks(marked.lexer(text, { gfm: true }), follow)}</>;
}

/** « Aperçu » panel: the rendered document, following its edits live (even unsaved). */
export function MarkdownPreview(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const { workspace, windowLabel, openFile } = useWorkbench();
  const kind = props.params.info.kind;
  const doc = kind.type === "markdownPreview" ? kind.doc : -1;
  const path = kind.type === "markdownPreview" ? kind.path : "";
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let alive = true;
    const refresh = () => invoke<{ text: string }>("open_document", { workspace: workspace.id, doc }).then((s) => alive && setText(s.text), (e) => alive && setError(String(e)));
    void refresh();
    const off = onCore(windowLabel, (e) => {
      if (e.type !== "docChanged" || e.doc !== doc) return;
      clearTimeout(timer);
      timer = setTimeout(() => void refresh(), 120);
    });
    return () => { alive = false; clearTimeout(timer); void off.then((f) => f()); };
  }, [doc, windowLabel, workspace.id]);

  const follow: Follow = (href) => {
    if (/^(https?:|mailto:)/i.test(href)) return void openUrl(href);
    if (href.startsWith("#")) return void scroller.current?.querySelector(`#${CSS.escape(decodeURIComponent(href.slice(1)))}`)?.scrollIntoView({ behavior: "smooth" });
    // Relative link: a file of the project (the core refuses anything outside it).
    const target = decodeURIComponent(href.split("#")[0]).split("/").reduce((dir, part) => (part === ".." ? parentPath(dir) : part === "." || part === "" ? dir : joinPath(dir, part)), parentPath(path));
    openFile(target);
  };

  return (
    <div ref={scroller} className="h-full overflow-auto bg-surface">
      {error && <p className="p-4 text-xs text-danger">{error}</p>}
      {/* cscl-ui sets `user-select: none` on every element: `.selectable` alone leaves the paragraphs out. */}
      {text !== null && (
        <article className="selectable [&_*]:select-text mx-auto flex max-w-[760px] flex-col gap-3 px-8 py-6 text-[14px] leading-[1.65]">
          <MarkdownDocument text={text} follow={follow} />
        </article>
      )}
    </div>
  );
}
