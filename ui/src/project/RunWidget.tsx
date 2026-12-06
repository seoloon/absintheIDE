import type { ReactNode } from "react";
import { useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type TaskCommand } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { joinPath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { chooseConfig } from "../debug/session";
import { chooseRun, projectView, restricted, RESTRICTED, taskOf } from "./projectStore";
import type { RunChoice, RunItem } from "./runConfigs";
import { Folder, Hammer } from "lucide-react";

// The task half of the title bar's run island (jet-01: « tauri dev ▾ », ▶, insect, ■), folded into `DebugToolbar`:
// one selector for detected scripts, `.absinthe/run.toml` and `.absinthe/launch.toml`, one ▶ and one ■ for both.

const pre = "selectable max-h-60 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";

/** What a task runs, as shown before it runs (▶'s tooltip, the confirmation of a `run.toml` configuration). */
export function commandLines(c: { command: string; cwd: string; env?: Record<string, string> }): string {
  return [
    `commande  ${c.command}`,
    `dossier   ${c.cwd || "(racine du projet)"}`,
    ...Object.entries(c.env ?? {}).map(([k, v]) => `env       ${k}=${v}`),
  ].join("\n");
}

/** Starting, stopping and editing tasks, for the island, its keys and its menu. */
export function useRunActions() {
  const { windowLabel, workspace, dock, openFile } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();

  /** Shows the terminal of a task (its tab), if this window has it. */
  const showTerminal = (term: number) => {
    const panel = dock?.panels.find((p) => {
      const kind = (p.params as { info?: { kind: { type: string; termId?: number } } } | undefined)?.info?.kind;
      return kind?.type === "terminal" && kind.termId === term;
    });
    panel?.api.setActive();
    return Boolean(panel);
  };

  /** Runs task `id` in a new terminal. Already running: asks to restart it. A configuration of `.absinthe/run.toml`
   * that this project's user has not allowed yet (a cloned repository's, or changed since) first shows what it runs. */
  const run = async (item: RunItem) => {
    // Restricted mode: the reason, not a run (the core refuses it too).
    if (restricted()) return void fail(RESTRICTED);
    if (taskOf(item.id)?.running) {
      const ok = await dialogs.confirm({ title: `« ${item.display} » est déjà en cours`, body: "L’arrêter et la relancer ?", confirmLabel: "Relancer", destructive: false });
      if (ok !== true) return;
    }
    let r = await core.taskRun(windowLabel, item.id);
    if (r.kind === "approve") {
      if (!(await approve(r.command))) return;
      await core.taskApprove(windowLabel, r.hash);
      r = await core.taskRun(windowLabel, item.id);
      if (r.kind !== "started") {
        // The file changed between the question and the answer: what was allowed is not what it runs now.
        await dialogs.confirm({ title: `« ${item.display} » a changé`, body: "La configuration a été modifiée pendant la confirmation : relancez-la pour voir ce qu’elle exécute maintenant.", confirmLabel: "Fermer", destructive: false });
        return;
      }
    }
    const id = r.panel.id;
    requestAnimationFrame(() => dock?.getPanel(id)?.api.setActive());
  };

  const approve = async (c: TaskCommand) =>
    (await dialogs.confirm({
      title: `Autoriser « ${c.name} » à s’exécuter ?`,
      body: (
        <div className="flex flex-col gap-2">
          <span>Cette configuration de .absinthe/run.toml lance, dans un terminal :</span>
          <pre className={pre}>{commandLines(c)}</pre>
          <span className="text-text-muted">Elle sera redemandée si elle change.</span>
        </div>
      ),
      confirmLabel: "Autoriser et exécuter",
      destructive: false,
    })) === true;

  const stop = (id: string) => void core.taskStop(windowLabel, id).catch(fail);

  /** « Enregistrer comme configuration… »: a detected script kept in `.absinthe/run.toml` under a name. */
  const saveAs = async (item: RunItem) => {
    const name = await dialogs.prompt({
      title: "Enregistrer comme configuration",
      body: (
        <div className="flex flex-col gap-2">
          <span>Ajoutée à .absinthe/run.toml :</span>
          <pre className={pre}>{commandLines(item)}</pre>
        </div>
      ),
      label: "Nom",
      initialValue: item.display,
      confirmLabel: "Enregistrer",
    });
    if (!name) return;
    await core.runConfigSave(windowLabel, { name, command: item.command, cwd: item.cwd || null });
    chooseRun({ kind: "task", id: `run:${name}` });
  };

  /** Opens `.absinthe/<file>` in an editor, created empty if needed. */
  const editFile = async (file: "run.toml" | "launch.toml") => {
    const dir = joinPath(workspace.root, ".absinthe");
    const path = joinPath(dir, file);
    await core.createDir(workspace.id, dir).catch(() => {});
    await core.createFile(workspace.id, path).catch(() => {});
    openFile(path);
  };

  return {
    run: (item: RunItem) => void run(item).catch(fail),
    stop,
    saveAs: (item: RunItem) => void saveAs(item).catch(fail),
    editFile: (file: "run.toml" | "launch.toml") => void editFile(file).catch(fail),
    showTerminal,
  };
}

/** Selects `choice`; a `launch.toml` configuration (or the one a task links to) is also the debugger's. */
export function select(choice: RunChoice, items: RunItem[]) {
  chooseRun(choice);
  const debug = choice.kind === "launch" ? choice.name : items.find((i) => i.id === choice.id)?.debug;
  if (debug) chooseConfig(debug);
}

/** The selector's entries: `run.toml` configurations, the detected scripts (other folders and Cargo in submenus),
 * then `launch.toml` configurations. */
export function choiceEntries(items: RunItem[], launches: string[], chosen: RunChoice | null): MenuEntry[] {
  const isChosen = (c: RunChoice) => JSON.stringify(c) === JSON.stringify(chosen);
  const entry = (i: RunItem, label = i.display): MenuEntry => {
    const c: RunChoice = { kind: "task", id: i.id };
    const running = taskOf(i.id, projectView())?.running ? " ●" : "";
    return { type: "checkbox-item", key: `t:${i.id}`, label: `${label}${running}`, checked: isChosen(c), onSelect: () => select(c, items) };
  };
  const out: MenuEntry[] = [];
  const section = (key: string, label: string, entries: MenuEntry[]) => {
    if (!entries.length) return;
    if (out.length) out.push({ type: "separator", key: `s:${key}` });
    out.push({ type: "label", key: `l:${key}`, label }, ...entries);
  };
  section("run", "Configurations (.absinthe/run.toml)", items.filter((i) => i.source === "run").map((i) => entry(i)));
  const scripts = items.filter((i) => i.source !== "run" && i.source !== "cargo");
  const folders = [...new Set(scripts.map((i) => i.cwd).filter(Boolean))];
  const cargo = items.filter((i) => i.source === "cargo");
  section("scripts", "Scripts détectés", [
    ...scripts.filter((i) => !i.cwd).map((i) => entry(i)),
    ...folders.map((f): MenuEntry => ({ type: "submenu", icon: Folder, key: `f:${f}`, label: f, items: scripts.filter((i) => i.cwd === f).map((i) => entry(i, i.label)) })),
    ...(cargo.length ? [{ type: "submenu", icon: Hammer, key: "cargo", label: "Cargo", items: cargo.map((i) => entry(i)) } as MenuEntry] : []),
  ]);
  section("launch", "Débogage (.absinthe/launch.toml)", launches.map((name): MenuEntry => {
    const c: RunChoice = { kind: "launch", name };
    return { type: "checkbox-item", key: `d:${name}`, label: name, checked: isChosen(c), onSelect: () => select(c, items) };
  }));
  return out;
}

/** ▶'s tooltip for a task: its name and exactly what it runs. */
export function runTooltip(item: RunItem): ReactNode {
  return (
    <span className="flex flex-col gap-0.5">
      <span>Exécuter « {item.display} »</span>
      <span className="font-mono text-[11px] text-text-muted">{item.command}{item.cwd ? ` (${item.cwd})` : ""}</span>
    </span>
  );
}
