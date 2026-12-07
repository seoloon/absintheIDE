import { useMemo, useState } from "react";
import { ArrowDownToLine, CircleX, Copy, FileText, Info, Search, Sparkles, TriangleAlert, Wand } from "lucide-react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { fixWithAgent } from "../agents/fixActions";
import { core } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { baseName, parentPath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { languageId, pluginMenu } from "../plugins/run";
import { diagnosticsStore, useDiagnosticsVersion } from "./clients";
import { offsetOf } from "./diagnostics";
import { diagnosticText, type LocatedDiagnostic } from "./diagnosticText";
import { lspCommands } from "./extensions";
import { useShortcutLabel } from "../workbench/shortcuts";
import { countProblems, groupProblems, type Problem, type ProblemFile, type ProblemFilter, type Severity } from "./problems";
import { viewFor } from "./workspace";
import { tr } from "../lib/i18n.ts";

const ICONS: Record<Severity, { Icon: typeof CircleX; color: string; label: string }> = {
  error: { Icon: CircleX, color: "text-danger", label: tr("problemsPanel.errors") },
  warning: { Icon: TriangleAlert, color: "text-accent-2", label: tr("problemsPanel.warnings") },
  info: { Icon: Info, color: "text-text-muted", label: "Infos" },
};

/** Server texts quote identifiers in backticks: shown as code, as in the editor's error card. */
const withCode = (text: string) => text.split("`").map((part, i) => (i % 2 ? <code key={i} className="font-mono text-[11.5px]">{part}</code> : part));

/** « Problèmes » (bottom panel, jet-01): every diagnostic of the project's files — open or not — by file,
 * filtered by severity and text; a click opens the file at the problem. */
export function ProblemsPanel() {
  const { windowLabel, workspace, openFile, showPanel } = useWorkbench();
  const dialogs = useDialogs();
  const version = useDiagnosticsVersion(windowLabel);
  const [filter, setFilter] = useState<ProblemFilter>({ error: true, warning: true, info: true, text: "" });
  const root = workspace.root;
  const counts = useMemo(() => countProblems(diagnosticsStore, root), [version, root]);
  const files = useMemo(() => groupProblems(diagnosticsStore, root, filter), [version, root, filter]);
  const menu = useContextMenu();
  const fail = useFail();
  const shortcut = useShortcutLabel();

  const go = async (uri: string, path: string, p: Problem) => {
    openFile(path);
    const view = await viewFor(uri, 10_000);
    if (!view) return null;
    view.focus();
    view.dispatch({ selection: { anchor: offsetOf(view.state.doc, p.diagnostic.range.start) }, scrollIntoView: true });
    return view;
  };

  // Copies use the one format of `diagnosticText`, on what the panel shows (filters applied).
  const copy = (text: string) => void copyText(text, fail);
  const ask = (d: LocatedDiagnostic[]) => fixWithAgent(dialogs, windowLabel, workspace, d, () => showPanel("agentConversation")).catch(fail);
  const located = (f: ProblemFile): LocatedDiagnostic[] => f.problems.map((p) => ({ path: f.path, diagnostic: p.diagnostic }));
  const fileItems = (f: ProblemFile): MenuEntry[] => [
    { type: "item", icon: Copy, key: "file", label: tr("problemsPanel.copy_the_file_s_problems"), onSelect: () => copy(diagnosticText(located(f), root)) },
    { type: "item", icon: Sparkles, key: "agent", label: tr("problemsPanel.fix_the_file_s_problems"), onSelect: () => void ask(located(f)) },
    { type: "item", icon: Copy, key: "all", label: tr("problemsPanel.copy_all_shown_problems"), onSelect: () => copy(diagnosticText(files.flatMap(located), root)) },
  ];
  const onFileMenu = (e: React.MouseEvent, f: ProblemFile) => menu.open(e, [
    { type: "item", icon: FileText, key: "open", label: tr("problemsPanel.open"), onSelect: () => openFile(f.path) },
    { type: "separator", key: "s" },
    ...fileItems(f),
  ]);
  const onProblemMenu = (e: React.MouseEvent, f: ProblemFile, p: Problem) => {
    const item = { path: f.path, diagnostic: p.diagnostic };
    menu.open(e, [
      { type: "item", icon: ArrowDownToLine, key: "go", label: tr("problemsPanel.go_to"), onSelect: () => void go(f.uri, f.path, p) },
      { type: "item", icon: Wand, key: "fix", label: tr("problemsPanel.show_fixes"), shortcut: shortcut("quickFix"), onSelect: () => void go(f.uri, f.path, p).then((v) => v && lspCommands.quickFix(v)) },
      { type: "item", icon: Sparkles, key: "agent1", label: tr("problemsPanel.fix_with_the_agent"), onSelect: () => void ask([item]) },
      { type: "separator", key: "s1" },
      { type: "item", icon: Copy, key: "msg", label: tr("problemsPanel.copy_message"), onSelect: () => copy(p.diagnostic.message) },
      { type: "item", icon: Copy, key: "loc", label: tr("problemsPanel.copy_with_location"), onSelect: () => copy(diagnosticText(item, root)) },
      {
        type: "item", icon: Copy, key: "code", label: tr("problemsPanel.copy_with_the_code_line"),
        onSelect: () => void core.lspLines(windowLabel, f.path, [p.diagnostic.range.start.line]).then(([line]) => copy(diagnosticText({ ...item, line }, root)), fail),
      },
      { type: "separator", key: "s2" },
      ...fileItems(f),
      ...pluginMenu("problems", languageId(f.path), { window: windowLabel, file: f.path }),
    ]);
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <div className="flex h-9 shrink-0 items-center gap-1 pl-2 pr-2.5">
        {(["error", "warning", "info"] as const).map((s) => {
          const { Icon, color, label } = ICONS[s];
          const on = filter[s];
          return (
            <button
              key={s}
              type="button"
              aria-pressed={on}
              onClick={() => setFilter((f) => ({ ...f, [s]: !f[s] }))}
              className={`flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] ${on ? "bg-surface-hover text-text" : "text-text-muted hover:bg-surface-hover hover:text-text"}`}
            >
              <Icon size={14} strokeWidth={1.75} className={color} />{label} {counts[s]}
            </button>
          );
        })}
        <span className="flex-1" />
        <label className="flex h-7 w-56 min-w-0 items-center gap-1.5 rounded-md border border-border bg-surface-raised px-2 text-text-muted focus-within:border-accent">
          <Search size={14} strokeWidth={1.75} className="shrink-0" />
          <input
            value={filter.text}
            onChange={(e) => setFilter((f) => ({ ...f, text: e.target.value }))}
            placeholder={tr("problemsPanel.filter")}
            aria-label={tr("problemsPanel.filter_problems")}
            className="min-w-0 flex-1 bg-transparent text-[12px] text-text outline-none placeholder:text-text-muted"
          />
        </label>
      </div>
      <div role="list" aria-label={tr("problemsPanel.problems")} className="min-h-0 flex-1 overflow-auto px-2 pb-2">
        {!files.length && (
          <p className="px-2 py-1 text-[12.5px] text-text-muted">
            {counts.error + counts.warning + counts.info ? tr("problemsPanel.no_problem_matches_the_filter") : tr("problemsPanel.no_problem_in_the_project")}
          </p>
        )}
        {files.map((f) => {
          const name = baseName(f.path);
          const type = fileType(name);
          const dir = parentPath(f.path).slice(root.length).replace(/^[\\/]/, "");
          return (
            <div key={f.uri} role="listitem">
              <div className="flex h-[var(--absinthe-row)] items-center gap-1.5 whitespace-nowrap px-2 text-[12.5px]" onContextMenu={(e) => onFileMenu(e, f)}>
                <span className="w-3.5 shrink-0 text-center font-mono text-[10px] font-semibold" style={{ color: type?.color }}>{type?.label}</span>
                <span>{name}</span>
                <span className="min-w-0 truncate text-[11.5px] text-text-muted">{dir}</span>
                <span className="font-mono text-[11px] text-text-muted">{f.problems.length}</span>
              </div>
              {f.problems.map((p, i) => {
                const { Icon, color } = ICONS[p.severity];
                const d = p.diagnostic;
                const origin = [d.source, d.code].filter((x) => x != null && x !== "").join(" ");
                return (
                  <button
                    key={i}
                    type="button"
                    title={d.message}
                    onClick={() => void go(f.uri, f.path, p)}
                    onContextMenu={(e) => onProblemMenu(e, f, p)}
                    className="flex h-[var(--absinthe-row)] w-full items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-7 pr-2 text-left text-[12.5px] hover:bg-surface-hover"
                  >
                    <Icon size={14} strokeWidth={1.75} className={`shrink-0 ${color}`} />
                    <span className="min-w-0 truncate">{withCode(d.message.split("\n")[0])}</span>
                    {origin && <span className="shrink-0 font-mono text-[11px] text-text-muted">{origin}</span>}
                    <span className="shrink-0 font-mono text-[11px] text-text-muted">[{d.range.start.line + 1}:{d.range.start.character + 1}]</span>
                  </button>
                );
              })}
            </div>
          );
        })}
      </div>
      {menu.element}
    </div>
  );
}
