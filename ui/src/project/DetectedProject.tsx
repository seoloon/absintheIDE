import { useRef, useState } from "react";
import { Check, Copy, Download, FileCode, FileLock, Info, PackagePlus, PenLine, Pin, Play, Save, TriangleAlert } from "lucide-react";
import { Popover, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type ProjectProfile, type Script, type ToolHint } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { joinPath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { useDebug } from "../debug/session";
import { blockedLabel, chooseRun, restricted, RESTRICTED, useProject } from "./projectStore";
import { chips, resolveChoice, runItems, type RunItem } from "./runConfigs";
import { useRunActions } from "./RunWidget";
import { tr } from "../lib/i18n.ts";

const heading = "text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted";
const pre = "selectable whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";
const row = "-mx-1 flex gap-2 rounded-md px-1 hover:bg-surface-hover";

/** The manifest a package manager or a script comes from, relative to the root. */
const MANIFEST: Record<string, string> = {
  cargo: "Cargo.toml", npm: "package.json", pnpm: "package.json", yarn: "package.json", bun: "package.json", uv: "pyproject.toml", pip: "pyproject.toml",
};
const manifestOf = (s: Script) => (s.source === "cargo" ? "Cargo.toml" : s.source === "uv" ? "pyproject.toml" : "package.json");

/** « Projet détecté » at the foot of the explorer (jet-01 Palette: `Rust 1.91` `Tauri 2` `React · Vite` `pnpm`). A
 * click shows the detail: technologies, package managers, services, scripts, warnings, and the recommended tools that
 * are missing, each with its install command (confirmed, then typed in a visible terminal). Every part has its cscl
 * context menu. */
export function DetectedProject() {
  const project = useProject();
  const { profile } = project;
  const debug = useDebug();
  const { windowLabel, workspace, dock, openFile } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const label = useShortcutLabel();
  const actions = useRunActions();
  const blocked = restricted(project);
  const menu = useContextMenu();
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const list = chips(profile);
  if (!profile || (!list.length && !profile.warnings.length)) return null;
  const missing = profile.recommendedTools.filter((t) => !t.present);
  const issues = missing.length + profile.warnings.length;
  const items = runItems(profile, project.runs);
  const choice = resolveChoice(project.chosen, items, debug.configs.map((c) => c.name));
  const chosen = choice?.kind === "task" ? items.find((i) => i.id === choice.id) : undefined;
  const at = (dir: string, file: string) => joinPath(dir ? joinPath(workspace.root, dir) : workspace.root, file);
  const copy = (text: string) => void copyText(text, fail);

  const install = async (t: ToolHint) => {
    setOpen(false);
    // Typed in the project folder (`cargo install` follows its configuration): refused in restricted mode.
    if (blocked) return void fail(RESTRICTED);
    const ok = await dialogs.confirm({
      title: tr("detectedProject.install", { label: t.label }),
      body: (
        <div className="flex flex-col gap-2">
          <span>{tr("detectedProject.this_command_will_be_typed")}</span>
          <pre className={pre}>{t.install}</pre>
          <span className="text-text-muted">{tr("detectedProject.it_installs_the_tool_on")}</span>
        </div>
      ),
      confirmLabel: tr("detectedProject.install_2"),
      destructive: false,
    });
    if (ok !== true) return;
    const panel = await core.toolInstall(windowLabel, t.id);
    dock?.getPanel(panel.id)?.api.setActive();
  };

  const summary = (p: ProjectProfile) => p.technologies.map((t) => (t.version ? `${t.label} ${t.version}` : t.label)).join(" · ");
  const blockMenu = (e: React.MouseEvent, extra: MenuEntry[] = []) => menu.open(e, [
    { type: "item", icon: Info, key: "details", label: tr("detectedProject.details"), onSelect: () => setOpen(true) },
    ...(chosen ? [{ type: "item", icon: Play, key: "run", label: blockedLabel(tr("detectedProject.run", { display: chosen.display }), blocked), shortcut: label("runTask"), disabled: blocked, onSelect: () => actions.run(chosen) } as MenuEntry] : []),
    { type: "item", icon: PenLine, key: "edit", label: tr("detectedProject.edit_configurations"), onSelect: () => actions.editFile("run.toml") },
    { type: "separator", key: "s" },
    ...extra,
    { type: "item", icon: Copy, key: "copy", label: tr("detectedProject.copy_summary"), onSelect: () => copy(summary(profile)) },
  ]);
  const scriptItem = (s: Script): RunItem | undefined => items.find((i) => i.id === s.id);
  const scriptMenu = (e: React.MouseEvent, s: Script) => {
    const item = scriptItem(s);
    menu.open(e, [
      ...(item ? [
        { type: "item", icon: Play, key: "run", label: blockedLabel(tr("detectedProject.run_2"), blocked), disabled: blocked, onSelect: () => { setOpen(false); actions.run(item); } } as MenuEntry,
        { type: "item", icon: Pin, key: "choose", label: tr("detectedProject.choose_in_the_title_bar"), onSelect: () => chooseRun({ kind: "task", id: s.id }) } as MenuEntry,
        { type: "item", icon: Save, key: "save", label: tr("detectedProject.save_as_configuration"), onSelect: () => { setOpen(false); actions.saveAs(item); } } as MenuEntry,
      ] : []),
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "copy", label: tr("detectedProject.copy_command"), onSelect: () => copy(s.command) },
      { type: "item", icon: FileCode, key: "manifest", label: tr("detectedProject.open_manifest"), onSelect: () => { setOpen(false); openFile(at(s.cwd, manifestOf(s))); } },
    ]);
  };
  const managerMenu = (e: React.MouseEvent, m: ProjectProfile["packageManagers"][number]) => menu.open(e, [
    { type: "item", icon: FileCode, key: "manifest", label: tr("detectedProject.open_manifest"), onSelect: () => { setOpen(false); openFile(at(m.dir, MANIFEST[m.kind])); } },
    ...(m.lockfile ? [{ type: "item", icon: FileLock, key: "lock", label: tr("detectedProject.open", { lockfile: m.lockfile }), onSelect: () => { setOpen(false); openFile(at(m.dir, m.lockfile!)); } } as MenuEntry] : []),
    { type: "item", icon: Copy, key: "copy", label: tr("detectedProject.copy_folder"), onSelect: () => copy(m.dir ? joinPath(workspace.root, m.dir) : workspace.root) },
  ]);
  const toolMenu = (e: React.MouseEvent, t: ToolHint) => menu.open(e, [
    { type: "item", icon: PackagePlus, key: "install", label: tr("detectedProject.install_the_tool"), disabled: t.present || !t.install, onSelect: () => void install(t).catch(fail) },
    { type: "item", icon: Copy, key: "copy", label: tr("detectedProject.copy_install_command"), disabled: !t.install, onSelect: () => t.install && copy(t.install) },
  ]);
  const textMenu = (e: React.MouseEvent, text: string, what: string) => menu.open(e, [{ type: "item", icon: Copy, key: "copy", label: tr("detectedProject.copy", { what }), onSelect: () => copy(text) }]);

  // The popover sits under the menus (cscl Menu is z-50): its rows' context menus show above it.
  return (
    <div className="flex shrink-0 flex-col gap-2 border-t border-border px-3 pb-3 pt-2.5" onContextMenu={(e) => blockMenu(e)}>
      <div className={`flex items-center ${heading}`}>
        <span className="flex-1">{tr("detectedProject.detected_project")}</span>
        {issues > 0 && (
          <span className="flex items-center gap-1 normal-case tracking-normal text-accent-2" aria-label={tr("detectedProject.item_s_to_check", { issues })}>
            <TriangleAlert size={12} strokeWidth={1.75} />{issues}
          </span>
        )}
      </div>
      <button
        ref={anchor}
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-label={tr("detectedProject.detected_project_details")}
        aria-expanded={open}
        className="-m-1 flex flex-wrap gap-1.5 rounded-md p-1 text-left hover:bg-surface-hover"
      >
        {list.map((c) => (
          <span
            key={c.id}
            onContextMenu={(e) => { e.stopPropagation(); blockMenu(e, [{ type: "item", icon: Copy, key: "chip", label: tr("detectedProject.copy_2", { label: c.label }), onSelect: () => copy(c.label) }]); }}
            className="inline-flex h-[22px] items-center gap-[5px] whitespace-nowrap rounded-[6px] border border-border bg-surface-raised px-2 text-[11px] text-text-muted"
          >
            <span className="size-1.5 shrink-0 rounded-full" style={{ background: c.color }} />
            {c.label}
          </span>
        ))}
      </button>
      <Popover open={open} onClose={() => setOpen(false)} anchorRef={anchor} align="start" ariaLabel={tr("detectedProject.detected_project")} className="z-40 w-[340px]">
        <div className="flex max-h-[60vh] flex-col gap-3 overflow-auto p-3 text-[12.5px] text-text" onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
          <section className="flex flex-col gap-1">
            <span className={heading}>Technologies</span>
            <span className={row} onContextMenu={(e) => textMenu(e, summary(profile), tr("detectedProject.the_summary"))}>{summary(profile) || "—"}</span>
          </section>
          {profile.packageManagers.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>{tr("detectedProject.managers")}</span>
              {profile.packageManagers.map((m) => (
                <span key={`${m.kind}:${m.dir}:${m.lockfile}`} className={row} onContextMenu={(e) => managerMenu(e, m)}>
                  <span>{m.kind}</span>
                  <span className="truncate font-mono text-[11.5px] text-text-muted">{m.dir || "racine"}{m.lockfile ? ` · ${m.lockfile}` : ""}</span>
                </span>
              ))}
            </section>
          )}
          {profile.services.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>Services (Docker Compose)</span>
              {profile.services.map((s) => (
                <span key={s.name} className={row} onContextMenu={(e) => textMenu(e, s.image ?? s.name, s.image ? tr("detectedProject.the_image") : tr("detectedProject.the_name"))}>
                  <span>{s.name}</span><span className="font-mono text-[11.5px] text-text-muted">{s.image ?? tr("detectedProject.built_locally")}</span>
                </span>
              ))}
            </section>
          )}
          {profile.scripts.length > 0 && (
            <section className="flex flex-col gap-0.5">
              <span className={heading}>Scripts</span>
              {profile.scripts.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => { const item = scriptItem(s); if (item && !blocked) { setOpen(false); actions.run(item); } }}
                  onContextMenu={(e) => scriptMenu(e, s)}
                  aria-disabled={blocked || undefined}
                  className={`${row} items-center py-0.5 text-left ${blocked ? "cursor-default opacity-40" : ""}`}
                  title={blocked ? RESTRICTED : s.command}
                >
                  <Play size={12} strokeWidth={1.75} className="shrink-0 text-accent" />
                  <span className="min-w-0 flex-1 truncate">{s.label}</span>
                  {s.cwd && <span className="shrink-0 font-mono text-[11.5px] text-text-muted">{s.cwd}</span>}
                </button>
              ))}
            </section>
          )}
          {profile.recommendedTools.length > 0 && (
            <section className="flex flex-col gap-1.5">
              <span className={heading}>{tr("detectedProject.recommended_tools")}</span>
              {profile.recommendedTools.map((t) => (
                <div key={t.id} className="-mx-1 flex flex-col gap-1 rounded-md px-1 hover:bg-surface-hover" onContextMenu={(e) => toolMenu(e, t)}>
                  <span className="flex items-center gap-2">
                    {t.present ? <Check size={14} strokeWidth={1.75} className="text-accent" /> : <TriangleAlert size={14} strokeWidth={1.75} className="text-accent-2" />}
                    <span className="flex-1">{t.label}</span>
                    <span className="text-[11.5px] text-text-muted">{t.present ? tr("detectedProject.present") : tr("detectedProject.missing")}</span>
                  </span>
                  {!t.present && t.install && (
                    <span className="flex items-center gap-2 pl-6">
                      <code className="selectable min-w-0 flex-1 truncate font-mono text-[11.5px] text-text-muted" title={t.install}>{t.install}</code>
                      <button type="button" onClick={() => void install(t).catch(fail)} className="flex h-6 shrink-0 items-center gap-1 rounded-md border border-border px-2 text-[11.5px] hover:bg-surface-hover">
                        <Download size={12} strokeWidth={1.75} />{tr("detectedProject.install_3")}
                      </button>
                    </span>
                  )}
                </div>
              ))}
            </section>
          )}
          {profile.warnings.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>{tr("detectedProject.warnings")}</span>
              {profile.warnings.map((w, i) => (
                <span key={i} className={`${row} text-accent-2`} onContextMenu={(e) => textMenu(e, w, tr("detectedProject.the_warning"))}>
                  <TriangleAlert size={14} strokeWidth={1.75} className="mt-0.5 shrink-0" /><span>{w}</span>
                </span>
              ))}
            </section>
          )}
        </div>
      </Popover>
      {menu.element}
    </div>
  );
}
