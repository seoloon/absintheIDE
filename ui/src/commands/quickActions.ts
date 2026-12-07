import { conflictField, resolveConflict } from "../git/conflicts.ts";
import { baseName, parentPath, relativePath } from "../lib/paths.ts";
import { dependencyIn, dependencyKeyAt, depsView, updatesOf, type Dependency } from "../deps/depsStore.ts";
import { commands, getCommand, registerCommand, type Command, type Ctx } from "./registry.ts";
import { tr } from "../lib/i18n.ts";

// Quick actions (conception phase 3 §5): `Alt+Entrée` lists, after the language server's corrections, the registry's
// commands marked `quick` whose `when` holds where the cursor is. Each needs the editor it was asked from
// (`ctx.editor`): the palette never lists them.

/** The commands `Alt+Entrée` offers in `ctx`, in the order they were declared, titled for `ctx`. */
export const contextCommands = (ctx: Ctx): Command[] => commands(ctx).filter((c) => c.quick).map((c) => (c.titleIn ? { ...c, title: c.titleIn(ctx) } : c));

/** What the window does for a quick action (set by the workbench's `BuiltinCommands`). */
export interface QuickWindow { runTask: (id: string) => void; compareWithClipboard: (text: string) => void; updateDependency: (d: Dependency, to: string) => void }
let win: QuickWindow | null = null;
export function setQuickWindow(w: QuickWindow): () => void {
  win = w;
  return () => { if (win === w) win = null; };
}

const head = (ctx: Ctx) => ctx.editor?.view?.state.selection.main.head ?? 0;
const quick = (c: Omit<Command, "category" | "quick">) => registerCommand({ ...c, category: tr("quickActions.quick_actions"), quick: true });

// A modified Git block under the cursor (the margin's marks): the actions of its mini-diff.
for (const [op, title] of [["discard", tr("quickActions.discard_hunk")], ["stage", tr("quickActions.stage_hunk")], ["diff", tr("quickActions.show_diff")]] as const) {
  quick({ id: `quick.hunk.${op}`, title, when: (ctx) => Boolean(ctx.gitHunk && ctx.editor?.hunk), run: (ctx) => ctx.editor?.hunk?.(op) });
}

/** The script named on `pos`'s line inside `"scripts": { … }` of a package.json, if any. */
export function packageScriptAt(text: string, pos: number): string | null {
  const open = /"scripts"\s*:\s*\{/.exec(text);
  if (!open) return null;
  const start = open.index + open[0].length;
  let end = start;
  // Its closing brace (braces inside the commands' strings do not count).
  for (let depth = 1, inString = false; end < text.length && depth > 0; end++) {
    const ch = text[end];
    if (inString) {
      if (ch === "\\") end++;
      else if (ch === '"') inString = false;
    } else if (ch === '"') inString = true;
    else if (ch === "{") depth++;
    else if (ch === "}") depth--;
  }
  if (pos < start || pos >= end) return null;
  const from = text.lastIndexOf("\n", pos - 1) + 1;
  const to = text.indexOf("\n", pos);
  const m = /^\s*"((?:[^"\\]|\\.)*)"\s*:/.exec(text.slice(from, to < 0 ? text.length : to));
  return m ? (JSON.parse(`"${m[1]}"`) as string) : null;
}

/** The project's task of the script under the cursor (`npm:<folder>:<name>`, as the core detects it). */
function scriptTask(ctx: Ctx): string | null {
  const view = ctx.editor?.view;
  if (!view || !ctx.file || !ctx.workspace || baseName(ctx.file) !== "package.json") return null;
  const name = packageScriptAt(view.state.doc.toString(), head(ctx));
  const folder = parentPath(ctx.file);
  const dir = folder === ctx.workspace.root ? "" : relativePath(folder, ctx.workspace.root).replace(/\\/g, "/");
  const id = `npm:${dir}:${name}`;
  return name !== null && ctx.profile?.scripts.some((s) => s.id === id) ? id : null;
}
quick({ id: "quick.runScript", title: tr("quickActions.run_script"), when: (ctx) => scriptTask(ctx) !== null, run: (ctx) => { const id = scriptTask(ctx); if (id) win?.runTask(id); } });

// A dependency of a Cargo.toml or package.json under the cursor with a newer version (once « Vérifier les mises à jour »
// ran): its command, shown and confirmed as in « Dépendances ». The compatible version first.
function dependencyUpdate(ctx: Ctx): { dep: Dependency; to: string } | null {
  const view = ctx.editor?.view;
  const file = ctx.file ? baseName(ctx.file) : "";
  if (!view || !ctx.workspace || (file !== "Cargo.toml" && file !== "package.json")) return null;
  const key = dependencyKeyAt(file, view.state.doc.toString(), head(ctx));
  const dep = key ? dependencyIn(depsView().view.sections, relativePath(ctx.file!, ctx.workspace.root).replace(/\\/g, "/"), key) : undefined;
  const { compatible, latest } = dep ? updatesOf(dep) : { compatible: null, latest: null };
  const to = compatible ?? latest;
  return dep && to ? { dep, to } : null;
}
quick({
  id: "quick.updateDependency", title: tr("quickActions.update_dependency"), titleIn: (ctx) => tr("quickActions.update_to", { value: dependencyUpdate(ctx)?.to ?? "…" }),
  when: (ctx) => dependencyUpdate(ctx) !== null,
  run: (ctx) => { const u = dependencyUpdate(ctx); if (u) win?.updateDependency(u.dep, u.to); },
});

// A conflict under the cursor: the same choices as above its markers (one undoable change).
const conflictAt = (ctx: Ctx) => {
  const state = ctx.editor?.view?.state;
  const at = head(ctx);
  return state?.field(conflictField, false)?.conflicts.find((c) => c.from <= at && at < c.to);
};
for (const [keep, title] of [["ours", tr("quickActions.keep_ours")], ["theirs", tr("quickActions.keep_theirs")], ["both", tr("quickActions.keep_both")]] as const) {
  quick({
    id: `quick.conflict.${keep}`, title, when: (ctx) => Boolean(conflictAt(ctx)),
    run: (ctx) => {
      const view = ctx.editor?.view;
      const c = conflictAt(ctx);
      if (view && c) view.dispatch({ changes: resolveConflict(view.state.doc.toString(), c, keep), userEvent: "input.resolve", scrollIntoView: true });
    },
  });
}

// A selection: « Rechercher dans le projet » takes it as its pattern (one line, as Ctrl+Maj+F); compare it.
const selected = (ctx: Ctx) => (ctx.editor ? ctx.selection?.text : undefined);
quick({
  id: "quick.searchSelection", title: tr("quickActions.search_in_project"), when: (ctx) => Boolean(selected(ctx) && !selected(ctx)!.includes("\n")),
  run: (ctx) => getCommand("shortcut.searchPanel")?.run(ctx),
});
quick({ id: "quick.compareClipboard", title: tr("quickActions.compare_with_clipboard"), when: (ctx) => Boolean(selected(ctx)), run: (ctx) => win?.compareWithClipboard(selected(ctx)!) });
