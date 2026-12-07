import { useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CircleArrowUp, CircleX, CloudDownload, Copy, ExternalLink, FileCode, FileLock, LoaderCircle, Plus, RefreshCw, Trash2, X } from "lucide-react";
import { IconButton, useContextMenu, useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import type { DockviewApi } from "dockview-react";
import { core } from "../lib/core";
import { copyText, useFail, type Fail } from "../lib/clipboard";
import { joinPath, pathToUri, withRootSeparator } from "../lib/paths";
import { Segmented } from "../lib/Segmented";
import { Tooltip } from "../lib/Tooltip";
import { blockedLabel, RESTRICTED, useRestricted } from "../project/projectStore";
import { viewFor } from "../lsp/workspace";
import { PanelHeading } from "../dock/PanelHeading";
import { useWorkbench } from "../workbench/context";
import {
  dependencyKeyAt, deps, level, loadDeps, updatesOf, useDeps, visibleSections,
  type DepAction, type DepSection, type Dependency, type DepsFilter, type Issue, type Manager,
} from "./depsStore";
import { tr } from "../lib/i18n.ts";

const pre = "selectable whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";
const KIND: Record<Dependency["kind"], string> = { normal: "", dev: "dev", build: "build", optional: "opt.", peer: "peer" };
const PAGE: Record<Manager, ((n: string) => string) | null> = {
  cargo: (n) => `https://crates.io/crates/${encodeURIComponent(n)}`,
  npm: (n) => `https://www.npmjs.com/package/${n.split("/").map(encodeURIComponent).join("/")}`,
  pnpm: (n) => `https://www.npmjs.com/package/${n.split("/").map(encodeURIComponent).join("/")}`,
  yarn: (n) => `https://www.npmjs.com/package/${n.split("/").map(encodeURIComponent).join("/")}`,
  bun: (n) => `https://www.npmjs.com/package/${n.split("/").map(encodeURIComponent).join("/")}`,
  uv: (n) => `https://pypi.org/project/${encodeURIComponent(n)}/`,
  pip: null,
};
const PAGE_NAME: Record<Manager, string> = { cargo: "crates.io", npm: "npmjs", pnpm: "npmjs", yarn: "npmjs", bun: "npmjs", uv: "PyPI", pip: "PyPI" };
const DOT = { major: "bg-danger", minor: "bg-accent-2", patch: "bg-accent" };
const grid = "grid grid-cols-[minmax(0,1fr)_32px_56px_52px_60px_14px] items-center gap-x-1";

/** What the window needs to run a manager's command. */
export interface DepsRunner { windowLabel: string; dialogs: DialogsValue; dock: DockviewApi | null; fail: Fail }

/** Shows the exact command of `action` (computed by the core) and the files it changes, then, once confirmed, types it
 * in a new terminal of the section's folder (focused). The IDE writes nothing itself. */
export async function runDepAction(r: DepsRunner, manager: Manager, dir: string, action: DepAction): Promise<void> {
  let cmd;
  try {
    cmd = await deps.command(r.windowLabel, manager, dir, action);
  } catch (e) {
    r.fail(e);
    return;
  }
  const title = action.kind === "add" ? tr("dependenciesPanel.add", { name: action.name }) : action.kind === "update" ? tr("dependenciesPanel.update_to", { name: action.name, to: action.to }) : tr("dependenciesPanel.remove", { name: action.name });
  const ok = await r.dialogs.confirm({
    title,
    body: (
      <div className="flex flex-col gap-2">
        <span>{tr("dependenciesPanel.typed_in_folder", { folder: cmd.cwd || tr("dependenciesPanel.project_root") })}</span>
        <pre className={pre}>{cmd.line}</pre>
        <span className="text-text-muted">{tr("dependenciesPanel.files_changed_by")}{" "}{manager} : {cmd.touches.join(", ")}.</span>
        {cmd.note && <span className="text-accent-2">{cmd.note}</span>}
      </div>
    ),
    confirmLabel: action.kind === "remove" ? tr("dependenciesPanel.remove_2") : tr("dependenciesPanel.run"),
    destructive: action.kind === "remove",
  });
  if (ok !== true) return;
  try {
    const panel = await deps.run(r.windowLabel, manager, dir, action);
    r.dock?.getPanel(panel.id)?.api.setActive();
  } catch (e) {
    r.fail(e);
  }
}

/** `name` or `name@version` (`@scope/name@1.2`) as typed in « Ajouter… ». */
function parseSpec(text: string): { name: string; version: string | null } {
  const t = text.trim();
  const at = t.lastIndexOf("@");
  return at > 0 ? { name: t.slice(0, at), version: t.slice(at + 1) || null } : { name: t, version: null };
}

function severityClass(issues: Issue[]): string {
  const s = issues.map((i) => i.severity.toLowerCase());
  if (s.some((x) => ["critical", "high", "vulnerability"].includes(x))) return "text-danger";
  if (s.some((x) => ["moderate", "medium"].includes(x))) return "text-accent-2";
  return "text-text-muted";
}

/** « Dépendances » (side panel): one section per package manager and folder (name, type, requested, installed,
 * latest with a badge coloured by how far it is, problems from the audits); filters and search. Listed when it opens
 * (no network); « Vérifier les mises à jour » asks the registries. Every change is the manager's own command, shown with
 * the files it touches and confirmed, then run in a visible terminal. */
export function DependenciesPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace, dock, openFile } = useWorkbench();
  const { view, failure } = useDeps();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [filter, setFilter] = useState<DepsFilter>("all");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const root = workspace.root;
  const abs = (rel: string) => (rel ? joinPath(root, withRootSeparator(rel, root)) : root);
  const runner: DepsRunner = { windowLabel, dialogs, dock, fail };

  // Restricted mode: listing, checking and changing run the package managers (the project's configuration, its
  // install scripts): the core refuses them, the buttons say why. Trusted, the list loads.
  const blocked = useRestricted();
  const load = () => { setLoading(true); void loadDeps(windowLabel).finally(() => setLoading(false)); };
  useEffect(load, [windowLabel, blocked]); // eslint-disable-line react-hooks/exhaustive-deps
  /** A header button: inert in restricted mode, its tooltip then the reason. */
  const tool = (label: string, aria: string, icon: React.ReactNode, onClick: (e: React.MouseEvent) => void) => (
    <Tooltip label={blocked ? RESTRICTED : label} side="bottom">
      <IconButton aria-label={aria} aria-disabled={blocked || undefined} size="sm" variant="ghost" onClick={blocked ? undefined : onClick} className={blocked ? "cursor-default opacity-40" : undefined}>{icon}</IconButton>
    </Tooltip>
  );
  const check = () => void deps.check(windowLabel).catch(fail);
  const cancel = () => void deps.cancel(windowLabel).catch(fail);
  const copy = (text: string) => void copyText(text, fail);
  const where = (s: { manager: Manager; dir: string }) => `${s.manager} · ${s.dir || tr("dependencies.root")}`;

  const add = async (s: DepSection, dev: boolean) => {
    const text = await dialogs.prompt({ title: `${dev ? tr("dependenciesPanel.add_a_development_dependency") : tr("dependenciesPanel.add_a_dependency")} (${where(s)})`, label: tr("dependenciesPanel.package_name_or_name_version"), confirmLabel: tr("dependenciesPanel.continue") });
    if (!text?.trim()) return;
    const { name, version } = parseSpec(text);
    await runDepAction(runner, s.manager, s.dir, { kind: "add", name, version, dev });
  };
  const addEntries = (sections: DepSection[]): MenuEntry[] =>
    sections.filter((s) => s.manager !== "pip" && !s.missing).flatMap((s, i) => [
      ...(i ? [{ type: "separator", key: `s${i}` } as MenuEntry] : []),
      { type: "item", icon: Plus, key: `a${i}`, label: tr("dependenciesPanel.add_to", { value: where(s) }), onSelect: () => void add(s, false) },
      { type: "item", icon: Plus, key: `d${i}`, label: tr("dependenciesPanel.add_to_development", { value: where(s) }), onSelect: () => void add(s, true) },
    ]);
  const openAdd = (e: React.MouseEvent) => menu.open(e, addEntries(view.sections));

  const showInManifest = async (d: Dependency, s: DepSection) => {
    const path = abs(s.manifest);
    openFile(path);
    const v = await viewFor(pathToUri(path), 10_000);
    if (!v) return;
    const text = v.state.doc.toString();
    const file = s.manifest.endsWith("Cargo.toml") ? "Cargo.toml" : "package.json";
    const key = d.rename ?? d.name;
    let at = -1;
    if (s.manager === "uv") at = text.search(new RegExp(`["']${d.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`, "i")) + 1;
    else for (let p = 0; p < text.length && at < 0; p = text.indexOf("\n", p) + 1 || text.length) if (dependencyKeyAt(file, text, p) === key) at = p;
    v.focus();
    if (at >= 0) v.dispatch({ selection: { anchor: at }, scrollIntoView: true });
  };

  const panelItems = (): MenuEntry[] => [
    view.checking
      ? { type: "item", icon: CircleX, key: "cancel", label: tr("dependenciesPanel.cancel_check"), onSelect: cancel }
      : { type: "item", icon: CloudDownload, key: "check", label: blockedLabel(tr("dependenciesPanel.check_for_updates"), blocked), disabled: blocked, onSelect: check },
    { type: "item", icon: RefreshCw, key: "refresh", label: blockedLabel(tr("dependenciesPanel.refresh"), blocked), disabled: blocked, onSelect: load },
    { type: "separator", key: "s" },
    ...addEntries(view.sections),
  ];
  const rowMenu = (e: React.MouseEvent, d: Dependency, s: DepSection) => {
    const { compatible, latest } = updatesOf(d);
    const update = (to: string) => void runDepAction(runner, s.manager, s.dir, { kind: "update", name: d.name, to, table: d.kind });
    const page = d.registry ? PAGE[d.manager] : null;
    menu.open(e, [
      { type: "item", icon: CircleArrowUp, key: "compat", label: compatible ? tr("dependenciesPanel.update_to_compatible", { compatible }) : tr("dependenciesPanel.update_compatible"), disabled: !compatible, onSelect: () => compatible && update(compatible) },
      { type: "item", icon: CircleArrowUp, key: "latest", label: latest ? tr("dependenciesPanel.update_to_latest", { latest }) : tr("dependenciesPanel.update_latest"), disabled: !latest, onSelect: () => latest && update(latest) },
      { type: "item", icon: Trash2, key: "remove", label: tr("dependenciesPanel.remove_3"), onSelect: () => void runDepAction(runner, s.manager, s.dir, { kind: "remove", name: d.name, table: d.kind }) },
      { type: "separator", key: "s1" },
      { type: "item", icon: ExternalLink, key: "page", label: tr("dependenciesPanel.open_page", { value: PAGE_NAME[d.manager] }), disabled: !page, onSelect: () => page && void openUrl(page(d.name)).catch(fail) },
      ...d.issues.filter((i) => i.url).slice(0, 5).map((i): MenuEntry => ({ type: "item", icon: ExternalLink, key: `i:${i.id}`, label: tr("dependenciesPanel.open_advisory", { id: i.id }), onSelect: () => void openUrl(i.url!).catch(fail) })),
      { type: "item", icon: Copy, key: "name", label: tr("dependenciesPanel.copy_name"), onSelect: () => copy(d.name) },
      { type: "item", icon: FileCode, key: "manifest", label: tr("dependenciesPanel.show_in_manifest"), onSelect: () => void showInManifest(d, s) },
      { type: "separator", key: "s2" },
      ...panelItems().slice(0, 2),
    ]);
  };

  const install = async (s: DepSection) => {
    const t = s.missing!;
    const ok = await dialogs.confirm({
      title: tr("dependenciesPanel.install", { label: t.label }),
      body: (
        <div className="flex flex-col gap-2">
          <span>{tr("dependenciesPanel.this_command_will_be_typed_2")}</span>
          <pre className={pre}>{t.install}</pre>
          <span className="text-text-muted">{tr("dependenciesPanel.it_installs_the_tool_on")}</span>
        </div>
      ),
      confirmLabel: tr("dependenciesPanel.install_2"),
      destructive: false,
    });
    if (ok !== true) return;
    const panel = await core.toolInstall(windowLabel, t.id).catch((e) => { fail(e); return null; });
    if (panel) dock?.getPanel(panel.id)?.api.setActive();
  };

  const sections = visibleSections(view.sections, filter, query);
  const updates = view.sections.flatMap((s) => s.deps).filter((d) => updatesOf(d).compatible || updatesOf(d).latest).length;
  const problems = view.sections.flatMap((s) => s.deps).filter((d) => d.issues.length).length;

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">{tr("dependenciesPanel.dependencies")}</span>
        {view.checking ? (
          <Tooltip label={tr("dependenciesPanel.cancel_check")} side="bottom">
            <IconButton aria-label={tr("dependenciesPanel.cancel_check")} size="sm" variant="ghost" onClick={cancel} className="group">
              <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin group-hover:hidden" />
              <X size={14} strokeWidth={1.75} className="hidden group-hover:block" />
            </IconButton>
          </Tooltip>
        ) : (
          tool(tr("dependenciesPanel.check_for_updates_network"), tr("dependenciesPanel.check_for_updates"), <CloudDownload size={14} strokeWidth={1.75} />, check)
        )}
        {tool(tr("dependenciesPanel.add_2"), tr("dependenciesPanel.add_a_dependency"), <Plus size={14} strokeWidth={1.75} />, openAdd)}
        {tool(tr("dependenciesPanel.refresh"), tr("dependenciesPanel.refresh"), <RefreshCw size={14} strokeWidth={1.75} />, load)}
      </PanelHeading>
      <div className="flex flex-col gap-1.5 px-3 pb-2">
        <Segmented<DepsFilter>
          ariaLabel={tr("dependenciesPanel.filter_dependencies")}
          value={filter}
          onChange={setFilter}
          options={[{ value: "all", label: tr("dependenciesPanel.all") }, { value: "updates", label: tr("dependenciesPanel.to_update", { value: updates ? ` (${updates})` : "" }) }, { value: "issues", label: tr("dependenciesPanel.problems", { value: problems ? ` (${problems})` : "" }) }]}
        />
        <div className="flex h-[30px] items-center rounded-md border border-border bg-surface-raised px-2.5 focus-within:border-accent">
          <input aria-label={tr("dependenciesPanel.search_a_dependency")} placeholder={tr("dependenciesPanel.search_a_dependency")} spellCheck={false} value={query} onChange={(e) => setQuery(e.target.value)} className="min-w-0 flex-1 bg-transparent text-[12.5px] text-text outline-none placeholder:text-text-muted" />
        </div>
        {!view.checked && !view.checking && view.sections.length > 0 && (
          <p className="text-[11.5px] text-text-muted">{tr("dependenciesPanel.latest_versions_and_problems_check")}</p>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-2 pb-2" onContextMenu={(e) => { if (e.target === e.currentTarget) menu.open(e, panelItems()); }}>
        {failure && <p role="alert" className="px-2 py-1 text-xs text-danger">{failure}</p>}
        {loading && !view.sections.length && <p className="px-2 py-1 text-[12.5px] text-text-muted">{tr("dependenciesPanel.reading_dependencies")}</p>}
        {!loading && !failure && !view.sections.length && <p className="px-2 py-1 text-[12.5px] text-text-muted">{tr("dependenciesPanel.no_package_manager_detected_cargo")}</p>}
        {sections.map((s) => (
          <div key={`${s.manager}:${s.dir}`} role="group" aria-label={where(s)} className="mb-2">
            <div className="flex h-[var(--absinthe-row)] items-center gap-2 px-2 text-[12.5px] font-semibold" onContextMenu={(e) => menu.open(e, [
              { type: "item", icon: FileCode, key: "manifest", label: tr("dependenciesPanel.open", { manifest: s.manifest }), onSelect: () => openFile(abs(s.manifest)) },
              ...(s.lockfile ? [{ type: "item", icon: FileLock, key: "lock", label: tr("dependenciesPanel.open_2", { lockfile: s.lockfile }), onSelect: () => openFile(abs(s.lockfile!)) } as MenuEntry] : []),
              { type: "separator", key: "s" },
              ...addEntries([s]),
              { type: "separator", key: "s2" },
              ...panelItems().slice(0, 2),
            ])}>
              <span className="truncate">{where(s)}</span>
              <span className="text-[11px] font-normal text-text-muted">{s.deps.length}</span>
            </div>
            {s.missing && (
              <div role="status" className="mx-1 mb-1 flex flex-col gap-1.5 rounded-lg border border-accent-2/45 bg-accent-2-muted px-2.5 py-2 text-[12px]">
                <span className="text-accent-2">{s.missing.label}{" "}{tr("dependenciesPanel.is_not_on_the_path")}</span>
                {s.missing.install && (
                  <button type="button" onClick={() => void install(s)} className="self-start rounded-md border border-border bg-surface px-2 py-0.5 text-[12px] hover:bg-surface-hover">{tr("dependenciesPanel.install_3")}</button>
                )}
              </div>
            )}
            {s.error && <p role="alert" className="mx-1 mb-1 rounded-lg border border-danger/45 bg-danger-muted px-2.5 py-2 text-[12px] text-danger selectable">{s.error}</p>}
            {s.note && <p role="status" className="mx-1 mb-1 px-1.5 text-[11.5px] text-text-muted">{s.note}</p>}
            {s.deps.length > 0 && (
              <div className={`${grid} px-2 text-[11px] text-text-muted [&>span]:truncate`} aria-hidden>
                <span>{tr("dependenciesPanel.name")}</span><span>Type</span><span>{tr("dependenciesPanel.requested")}</span><span>{tr("dependenciesPanel.installed")}</span><span>{tr("dependenciesPanel.latest")}</span><span title={tr("dependenciesPanel.problems_2")}>!</span>
              </div>
            )}
            <div role="list">
              {s.deps.map((d) => {
                const { compatible, latest } = updatesOf(d);
                const next = latest ?? compatible;
                const lvl = next && d.resolved ? level(d.resolved, next) : null;
                return (
                  <button
                    key={`${d.kind}:${d.target ?? ""}:${d.name}`}
                    type="button"
                    role="listitem"
                    onClick={() => void showInManifest(d, s)}
                    onContextMenu={(e) => rowMenu(e, d, s)}
                    title={`${d.rename ? `${d.rename} → ` : ""}${d.name}${d.inherited ? tr("dependenciesPanel.inherited_from_the_workspace") : ""}${d.target ? ` · ${d.target}` : ""}`}
                    className={`${grid} h-[var(--absinthe-row)] w-full rounded-[6px] px-2 text-left text-[12.5px] [contain-intrinsic-size:auto_24px] [content-visibility:auto] hover:bg-surface-hover`}
                  >
                    <span className="truncate">{d.rename ?? d.name}</span>
                    <span className="truncate text-[11px] text-text-muted">{KIND[d.kind]}</span>
                    <span className="truncate font-mono text-[11.5px] text-text-muted">{d.requirement || "—"}</span>
                    <span className="truncate font-mono text-[11.5px]">{d.resolved ?? "—"}</span>
                    <span className="flex min-w-0 items-center gap-1 font-mono text-[11.5px]" title={compatible && latest ? tr("dependenciesPanel.compatible_latest", { compatible, latest }) : undefined}>
                      {lvl && <span aria-label={tr(lvl === "major" ? "dependencies.update_major" : lvl === "minor" ? "dependencies.update_minor" : "dependencies.update_patch")} className={`size-1.5 shrink-0 rounded-full ${DOT[lvl]}`} />}
                      <span className="truncate">{d.latest ?? (view.checked ? "—" : "")}</span>
                    </span>
                    <span className={`text-center text-[11px] font-semibold ${severityClass(d.issues)}`} title={d.issues.map((i) => `${i.severity} · ${i.id} : ${i.title}`).join("\n") || undefined}>
                      {d.issues.length || ""}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>
      {menu.element}
    </div>
  );
}
