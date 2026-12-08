import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { Lightbulb } from "lucide-react";
import { Kbd } from "@coresys/cscl-ui";
import { Facet, Prec, StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import { EditorView, GutterMarker, closeHoverTooltips, gutter, hoverTooltip, keymap, showTooltip, type Command, type Tooltip } from "@codemirror/view";
import { forEachDiagnostic, type Diagnostic } from "@codemirror/lint";
import { LSPPlugin, type LSPClient } from "@codemirror/lsp-client";
import { applyEdit } from "./applyEdit";
import { bindingOf, comboKeys, isMac, shortcutLabel } from "../workbench/keymap";
import { editorShortcuts } from "../workbench/editorKeys";
import { contextCommands } from "../commands/quickActions";
import type { Command as QuickCommand, Ctx } from "../commands/registry";
import { copyButton, originOf, type LspDiagnostic } from "./diagnostics";
import { tr } from "../lib/i18n.ts";

// Code actions (jet-01 Main: the corrections under the diagnostic, a light bulb, `Alt ↵` on the first).
// The library has none: the list is ours and edits are applied by the core (`lsp_apply_edit`). Alt+Entrée's list
// also has the registry's quick actions (`contextCommands`), after the corrections, in every editor.

interface LspCommand { title: string; command: string; arguments?: unknown[] }
interface CodeAction { title: string; kind?: string; isPreferred?: boolean; disabled?: { reason: string }; edit?: unknown; command?: LspCommand; data?: unknown }
/** What `textDocument/codeAction` returns: code actions, or bare commands (`command` is then a string). */
type Action = CodeAction | LspCommand;

/** The server keys (`id@root`) behind the editor's channel: only their diagnostics are sent back to it. */
export const channelServers = Facet.define<string[], string[]>({ combine: (v) => v[0] ?? [] });

interface Found { from: number; to: number; diagnostic: Diagnostic; lsp: LspDiagnostic }

/** The channel's diagnostics touching `from..to`. With several servers, each is tagged with its server: the core
 * gives each server its own (`absintheServer`, removed before it is sent). */
function diagnosticsIn(state: EditorState, from: number, to: number): Found[] {
  const servers = state.facet(channelServers);
  const found: Found[] = [];
  forEachDiagnostic(state, (diagnostic, f, t) => {
    const origin = originOf(diagnostic);
    if (!origin || !servers.includes(origin.server) || f > to || t < from) return;
    const lsp = servers.length > 1 ? { ...origin.diagnostic, absintheServer: origin.server } : origin.diagnostic;
    found.push({ from: f, to: t, diagnostic, lsp });
  });
  return found;
}

const isCommand = (a: Action): a is LspCommand => typeof a.command === "string";
const rank = (a: Action) => (isCommand(a) ? 2 : a.isPreferred ? 0 : a.kind?.startsWith("quickfix") ? 1 : 2);

/** `textDocument/codeAction` on `from..to` with the diagnostics covering it; quick fixes first. */
async function fetchActions(view: EditorView, from: number, to: number, diagnostics: LspDiagnostic[], invoked: boolean): Promise<Action[]> {
  const plugin = LSPPlugin.get(view);
  if (!plugin?.client.serverCapabilities?.codeActionProvider) return [];
  plugin.client.sync();
  const params = {
    textDocument: { uri: plugin.uri },
    range: { start: plugin.toPosition(from), end: plugin.toPosition(to) },
    context: { diagnostics, triggerKind: invoked ? 1 : 2 },
  };
  try {
    const actions = await plugin.client.request<typeof params, Action[] | null>("textDocument/codeAction", params);
    return (actions ?? []).filter((a) => isCommand(a) || !a.disabled).sort((a, b) => rank(a) - rank(b));
  } catch (e) {
    // ContentModified (-32801): the text changed meanwhile. A hover stays quiet.
    if (invoked && (e as { code?: number })?.code !== -32801) plugin.reportError(tr("codeActions.fixes_unavailable"), e);
    return [];
  }
}

/** `alone`: the action is only this command (no edit), so skipping it must be said. */
async function execute(client: LSPClient, c: LspCommand, alone: boolean) {
  // Commands the server does not announce are the client's (« rust-analyzer.* »): none are implemented.
  const commands = (client.serverCapabilities?.executeCommandProvider as { commands?: string[] } | undefined)?.commands;
  if (commands?.includes(c.command)) await client.request("workspace/executeCommand", { command: c.command, arguments: c.arguments });
  else if (alone) throw new Error(tr("codeActions.unsupported_command", { command: c.command }));
}

/** An edit is applied by the core, a command by the server (which may send `workspace/applyEdit`). */
async function run(view: EditorView, action: Action) {
  const plugin = LSPPlugin.get(view);
  if (!plugin) return;
  const { client } = plugin;
  try {
    if (isCommand(action)) return await execute(client, action, true);
    let a = action;
    const resolvable = (client.serverCapabilities?.codeActionProvider as { resolveProvider?: boolean } | undefined)?.resolveProvider;
    if (!a.edit && !a.command && resolvable) a = await client.request<CodeAction, CodeAction>("codeAction/resolve", a);
    if (a.edit) await applyEdit(view, a.edit);
    if (a.command) await execute(client, a.command, !a.edit);
  } catch (e) {
    plugin.reportError(tr("codeActions.fix_not_applied"), e);
  }
}

/** A server title with its backquoted identifiers in mono (« Import `std::path::PathBuf` »). */
function Title({ text }: { text: string }) {
  return <span className="cm-lsp-action-title">{text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part))}</span>;
}

/** One « Copier » button per diagnostic: the list is rebuilt on each ↑/↓, the button (and its check mark) stays. */
const copyButtons = new WeakMap<Diagnostic, HTMLElement>();

/** The error card's « Copier » button, also on the diagnostics of the corrections list. */
function CopyButton({ d }: { d: Diagnostic }) {
  const o = originOf(d);
  if (!o) return null;
  let button = copyButtons.get(d);
  if (!button) copyButtons.set(d, (button = copyButton({ path: o.path, diagnostic: o.diagnostic }, o.root, o.fail)));
  const b = button;
  return <span ref={(el) => { if (el && b.parentNode !== el) el.replaceChildren(b); }} />;
}

/** The corrections, then the quick actions under « Actions »; `selected` counts through both. */
function ActionList({ actions, commands = [], selected, apply, runCommand }: {
  actions: Action[]; commands?: QuickCommand[]; selected: number; apply: (a: Action) => void; runCommand?: (c: QuickCommand) => void;
}) {
  // The keys of the first correction (as the hover card applies it): Alt+Entrée unless the user changed them.
  const b = bindingOf("quickFix");
  const keys = b ? comboKeys(b, isMac).map((k) => (k === tr("keys.enter") ? "↵" : k)) : [];
  return (
    <div className="cm-lsp-actions" role="listbox" aria-label={tr("codeActions.fixes_and_actions")}>
      {!actions.length && !commands.length && <div className="cm-lsp-action">{tr("codeActions.no_action_available")}</div>}
      {actions.map((a, i) => (
        // mousedown: the editor keeps the focus (and the hover tooltip stays until applied).
        <div key={i} role="option" aria-selected={i === selected} className="cm-lsp-action" onMouseDown={(e) => { e.preventDefault(); apply(a); }}>
          {i === 0 ? <Lightbulb size={14} strokeWidth={1.75} className="cm-lsp-action-bulb" /> : <span className="cm-lsp-action-bulb" />}
          <Title text={a.title} />
          {i === 0 && keys[0] && <span className="cm-lsp-action-keys">{keys.map((k, j) => <Kbd key={j} keys={[k]} />)}</span>}
        </div>
      ))}
      {commands.length > 0 && <div className="cm-lsp-actions-group" role="presentation">Actions</div>}
      {commands.map((c, i) => (
        <div key={c.id} role="option" aria-selected={actions.length + i === selected} className="cm-lsp-action" onMouseDown={(e) => { e.preventDefault(); runCommand?.(c); }}>
          <span className="cm-lsp-action-bulb" />
          <span className="cm-lsp-action-title">{c.title}</span>
        </div>
      ))}
    </div>
  );
}

/** React inside a CodeMirror tooltip: rendered at once, so the tooltip is measured with its content. */
function reactTooltip(className: string, content: React.ReactNode): ReturnType<Tooltip["create"]> {
  const dom = document.createElement("div");
  dom.className = className;
  const root = createRoot(dom);
  flushSync(() => root.render(content));
  return { dom, destroy: () => queueMicrotask(() => root.unmount()) };
}

// The list opened by Alt+Enter, the menu or the gutter's light bulb, at the selection. `commands`: the quick actions
// of `ctx` (where it was opened).
interface Popup { pos: number; actions: Action[]; commands: QuickCommand[]; ctx: Ctx | null; diagnostics: Diagnostic[]; selected: number }
const setPopup = StateEffect.define<Popup | null>();

const popupField = StateField.define<Popup | null>({
  create: () => null,
  update: (value, tr) => {
    for (const e of tr.effects) if (e.is(setPopup)) return e.value;
    return tr.docChanged || tr.selection ? null : value;
  },
  provide: (f) => showTooltip.from(f, (p): Tooltip | null => p && {
    pos: p.pos,
    create: (view) => reactTooltip("cm-tooltip-lint cm-lsp-actions-popup", (
      <>
        {p.diagnostics.length > 0 && (
          <ul>
            {p.diagnostics.map((d, i) => (
              <li key={i} className={`cm-diagnostic cm-diagnostic-${d.severity}`}>
                <span className="cm-diagnosticText"><Title text={d.message} /><CopyButton d={d} /></span>
                {d.source && <div className="cm-diagnosticSource">{d.source}</div>}
              </li>
            ))}
          </ul>
        )}
        <ActionList actions={p.actions} commands={p.commands} selected={p.selected} apply={(a) => apply(view, a)} runCommand={(c) => runCommand(view, p, c)} />
      </>
    )),
  }),
});

function apply(view: EditorView, action: Action) {
  view.dispatch({ effects: setPopup.of(null) });
  void run(view, action);
}

function runCommand(view: EditorView, p: Popup, c: QuickCommand) {
  view.dispatch({ effects: setPopup.of(null) });
  if (p.ctx) void c.run(p.ctx);
}

const popupOf = (view: EditorView) => view.state.field(popupField, false) ?? null;

const move = (by: number): Command => (view) => {
  const p = popupOf(view);
  const count = (p?.actions.length ?? 0) + (p?.commands.length ?? 0);
  if (!p || !count) return false;
  view.dispatch({ effects: setPopup.of({ ...p, selected: (p.selected + by + count) % count }) });
  return true;
};

const applySelected: Command = (view) => {
  const p = popupOf(view);
  if (!p) return false;
  const command = p.commands[p.selected - p.actions.length];
  if (p.actions[p.selected]) apply(view, p.actions[p.selected]);
  else if (command) runCommand(view, p, command);
  else view.dispatch({ effects: setPopup.of(null) });
  return true;
};

const closePopup: Command = (view) => {
  if (!popupOf(view)) return false;
  view.dispatch({ effects: setPopup.of(null) });
  return true;
};

/** The corrections of the hover card open in each editor (its first one shows `Alt ↵`). */
const hoverActions = new WeakMap<EditorView, Action[]>();

/** How an editor describes where its cursor is to the quick actions (file, project, Git block…). */
const quickCtx = Facet.define<(view: EditorView) => Ctx, ((view: EditorView) => Ctx) | null>({ combine: (v) => v[0] ?? null });

/** Alt+Enter: applies the first correction of the open hover card (as the card shows), or the highlighted
 * one of the list, or opens the list for the selection: the server's corrections (if the file has one), then the
 * quick actions. */
export const quickFix: Command = (view) => {
  if (popupOf(view)) return applySelected(view);
  const shown = hoverActions.get(view);
  if (shown?.length) {
    view.dispatch({ effects: closeHoverTooltips });
    apply(view, shown[0]);
    return true;
  }
  const ctx = view.state.facet(quickCtx)?.(view) ?? null;
  const commands = ctx ? contextCommands(ctx) : [];
  const { from, to } = view.state.selection.main;
  // The list replaces a hover card showing the same diagnostic.
  const open = (actions: Action[], found: Found[]) =>
    view.dispatch({ effects: [setPopup.of({ pos: from, actions, commands, ctx, diagnostics: found.map((f) => f.diagnostic), selected: 0 }), closeHoverTooltips] });
  if (!LSPPlugin.get(view)) {
    open([], []);
    return true;
  }
  const found = diagnosticsIn(view.state, from, to);
  const doc = view.state.doc;
  void fetchActions(view, from, to, found.map((f) => f.lsp), true).then((actions) => {
    if (view.state.doc !== doc) return; // typed meanwhile: these actions describe another text
    open(actions, found);
  });
  return true;
};

/** Alt+Entrée and its list, in every editor (with or without a language server); `ctxOf`: where the cursor is. */
export function quickActions(ctxOf: (view: EditorView) => Ctx): Extension {
  return [
    quickCtx.of(ctxOf),
    popupField,
    Prec.highest(keymap.of([
      { key: "ArrowDown", run: move(1) },
      { key: "ArrowUp", run: move(-1) },
      { key: "Enter", run: applySelected },
      { key: "Escape", run: closePopup },
    ])),
    EditorView.domEventHandlers({ blur: (_, view) => { closePopup(view); } }),
    editorShortcuts({ quickFix }),
  ];
}

class BulbMarker extends GutterMarker {
  elementClass = "cm-lsp-bulb";
  toDOM(view: EditorView) {
    const el = document.createElement("span");
    // Read when pointed at: the keys in use, even changed since the marker was drawn.
    const title = () => { el.title = tr("codeActions.show_fixes", { value: shortcutLabel("quickFix", isMac) }); };
    title();
    el.addEventListener("mouseenter", title);
    // The list, even with a hover card open (whose first fix Alt+Entrée would apply); closed if already open, never
    // applying its highlighted fix.
    el.addEventListener("mousedown", (e) => { e.preventDefault(); hoverActions.delete(view); if (!closePopup(view)) quickFix(view); });
    return el;
  }
}
const bulb = new BulbMarker();

/** Corrections in the diagnostic's hover card and in the Alt+Enter list (`quickActions`), and a light bulb in the
 * gutter on the cursor's line when it has a diagnostic. */
export function codeActions(servers: string[]): Extension {
  return [
    channelServers.of(servers),
    // The bulb's column takes the line numbers' right padding: the code stays where it is without a server.
    Prec.highest(EditorView.theme({ ".cm-lineNumbers .cm-gutterElement": { paddingRight: "0" } })),
    gutter({
      class: "cm-lsp-bulb-gutter",
      lineMarker: (view, line) => {
        const head = view.state.selection.main.head;
        return head >= line.from && head <= line.to && diagnosticsIn(view.state, line.from, line.to).length ? bulb : null;
      },
      lineMarkerChange: (u) => u.selectionSet || u.docChanged || u.transactions.some((t) => t.effects.length > 0),
      // Same width with or without the bulb: the code never moves.
      initialSpacer: () => bulb,
    }),
    // After the diagnostic's own section (the lint hover is added later, at the default precedence).
    Prec.lowest(hoverTooltip(async (view, pos) => {
      const found = diagnosticsIn(view.state, pos, pos);
      if (!found.length) return null;
      const from = Math.min(...found.map((f) => f.from));
      const to = Math.max(...found.map((f) => f.to));
      const actions = await fetchActions(view, from, to, found.map((f) => f.lsp), false);
      // « Demander à l'agent de corriger » on the card (the error card of the mockup), for the diagnostics under the pointer.
      const base = view.state.facet(quickCtx)?.(view) ?? null;
      const ctx = base && { ...base, diagnostics: found.map((f) => f.lsp) };
      const commands = ctx ? contextCommands(ctx).filter((c) => c.id === "agents.fixHere") : [];
      if (!actions.length && !commands.length) return null;
      return {
        pos: from, end: to,
        create: (v) => {
          const t = reactTooltip("cm-lsp-actions-hover", <ActionList actions={actions} commands={commands} selected={actions.length ? 0 : -1} apply={(a) => apply(v, a)} runCommand={(c) => { if (ctx) void c.run(ctx); }} />);
          hoverActions.set(v, actions);
          return { ...t, destroy: () => { if (hoverActions.get(v) === actions) hoverActions.delete(v); t.destroy?.(); } };
        },
      };
    })),
  ];
}
