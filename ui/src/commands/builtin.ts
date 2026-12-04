import { useEffect } from "react";
import { useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import {
  AppWindow, ArrowDownToDot, ArrowRightLeft, ArrowUpFromDot, Bug, CircleAlert, Copy, Eye, FileSearch, FolderOpen, FolderX, GitBranch,
  Hammer, History, House, LayoutDashboard, ListTree, Pause, Pencil, Play, Redo2, Save, ScrollText, Search, Settings2, Square,
  SquareTerminal, Wand, Wrench, X,
} from "lucide-react";
import { core } from "../lib/core";
import { copyText, useFail, type Fail } from "../lib/clipboard";
import { editorCommands } from "../editor/commands";
import { buildWithCargo } from "../lsp/CargoPanel";
import { resetLayout } from "../dock/sync";
import { isSlint } from "../editor/languages";
import { isMarkdown } from "../markdown/openPreview";
import { useDebugActions } from "../debug/DebugToolbar";
import { current, debugView } from "../debug/session";
import { projectView } from "../project/projectStore";
import { resolveChoice, runItems } from "../project/runConfigs";
import { useRunActions } from "../project/RunWidget";
import { useWorkbench, type WorkbenchValue } from "../workbench/context";
import { closeProjectAsking } from "../workbench/openProject";
import { BINDINGS, type ShortcutId } from "../workbench/keymap";
import { getCommand, registerCommand, type Command, type Ctx } from "./registry";

// The actions the IDE already had (fichiers, fenêtres, terminal, réglages, langage, Cargo, débogage, Git, recherche,
// tâches), declared once in the registry: the palette lists them, menus read their title and keys from it. Declared
// when this module loads; they run once `BuiltinCommands` (inside the workbench) gave them the window's actions.

interface Deps {
  wb: WorkbenchValue;
  debug: ReturnType<typeof useDebugActions>;
  tasks: ReturnType<typeof useRunActions>;
  dialogs: DialogsValue;
  fail: Fail;
}
let deps: Deps | null = null;

const labelOf = (id: ShortcutId) => BINDINGS.find((b) => b.id === id)!.label;
const activeEditor = (d: Deps) => editorCommands(d.wb.dock?.activePanel?.id);
const hasServers = (d: Deps) => Boolean(activeEditor(d)?.servers.length);

type Def = Omit<Command, "when" | "run" | "title"> & { title?: string; when?: (ctx: Ctx, d: Deps) => boolean; run: (d: Deps, ctx: Ctx) => unknown };

function define(c: Def) {
  const title = c.title ?? labelOf(c.shortcut!);
  registerCommand({
    ...c,
    title,
    when: (ctx) => deps !== null && (c.when?.(ctx, deps) ?? true),
    run: (ctx) => void (deps && c.run(deps, ctx)),
  });
}

/** A window shortcut's action as a command: its title and keys are the binding's. */
const shortcut = (id: ShortcutId, category: string, icon: Command["icon"], when?: Def["when"]) =>
  define({ id: `shortcut.${id}`, category, shortcut: id, icon, when, run: (d) => d.wb.runShortcut(id) });

const inFile = (ctx: Ctx) => Boolean(ctx.file);
const cargoProject = (ctx: Ctx) => Boolean(ctx.profile?.packageManagers.some((m) => m.kind === "cargo"));

// Fichiers
shortcut("save", "Fichier", Save, inFile);
shortcut("find", "Fichier", Search, inFile);
define({ id: "file.goToLine", category: "Fichier", shortcut: "goToLine", icon: ArrowRightLeft, when: inFile, run: (d) => d.wb.openPalette("all", ":") });
define({ id: "file.quickOpen", category: "Fichier", shortcut: "quickOpen", icon: FileSearch, run: (d) => d.wb.openPalette("files") });
shortcut("closeTab", "Fichier", X);
shortcut("preview", "Fichier", Eye, (ctx) => Boolean(ctx.file && (isMarkdown(ctx.file) || isSlint(ctx.file))));
define({ id: "file.reveal", title: "Afficher dans l’explorateur de l’IDE", category: "Fichier", icon: ListTree, when: inFile, run: (d, ctx) => d.wb.revealFile(ctx.file!) });
define({ id: "file.copyPath", title: "Copier le chemin du fichier", category: "Fichier", icon: Copy, when: inFile, run: (d, ctx) => copyText(ctx.file!, d.fail) });
// Projet et fenêtres
shortcut("openProject", "Projet", FolderOpen);
define({ id: "project.close", title: "Fermer le projet", category: "Projet", icon: FolderX, run: (d) => closeProjectAsking(d.wb.windowLabel, d.dialogs) });
define({ id: "project.resetLayout", title: "Réinitialiser la disposition", category: "Projet", icon: LayoutDashboard, run: (d) => d.wb.dock && resetLayout(d.wb.dock, d.wb.windowLabel) });
define({ id: "project.home", title: "Ouvrir l’accueil", category: "Fenêtre", icon: House, run: () => core.openHomeWindow() });
shortcut("newWindow", "Fenêtre", AppWindow);
shortcut("nextTab", "Fenêtre", ArrowRightLeft);
shortcut("prevTab", "Fenêtre", ArrowRightLeft);
// Terminal, réglages, panneaux
shortcut("newTerminal", "Terminal", SquareTerminal);
shortcut("settings", "Réglages", Settings2);
shortcut("problems", "Affichage", CircleAlert);
define({ id: "view.output", title: "Sortie des serveurs de langage", category: "Affichage", icon: ScrollText, run: (d) => d.wb.showPanel("output") });
shortcut("searchPanel", "Recherche", Search);
// Langage (the active editor's servers)
for (const [id, icon] of [["quickFix", Wand], ["rename", Pencil], ["definition", ArrowRightLeft], ["references", Search], ["format", Wand]] as const) {
  define({ id: `lsp.${id}`, category: "Langage", shortcut: id, icon, when: (_, d) => hasServers(d), run: (d) => activeEditor(d)?.lsp(id) });
}
// Cargo
shortcut("cargoBuild", "Cargo", Hammer, cargoProject);
define({
  id: "cargo.check", title: "Vérifier (cargo check)", category: "Cargo", icon: Wrench, when: cargoProject,
  run: (d) => { d.wb.showPanel("cargo"); buildWithCargo(d.wb.windowLabel, d.fail, "check"); },
});
// Débogage
const session = () => Boolean(current(debugView()));
const stopped = () => debugView().active != null;
define({ id: "debug.start", category: "Débogage", shortcut: "debugStart", icon: Bug, run: (d) => d.debug.debugOrContinue() });
define({ id: "debug.run", category: "Débogage", shortcut: "debugRun", icon: Play, when: () => !session(), run: (d) => d.debug.debugOrContinue(true) });
define({ id: "debug.stop", category: "Débogage", shortcut: "debugStop", icon: Square, when: session, run: (d) => d.debug.stop() });
define({ id: "debug.pause", category: "Débogage", shortcut: "debugPause", icon: Pause, when: () => session() && !stopped(), run: (d) => d.debug.pause() });
define({ id: "debug.stepOver", category: "Débogage", shortcut: "stepOver", icon: Redo2, when: stopped, run: (d) => d.debug.step("next") });
define({ id: "debug.stepInto", category: "Débogage", shortcut: "stepInto", icon: ArrowDownToDot, when: stopped, run: (d) => d.debug.step("stepIn") });
define({ id: "debug.stepOut", category: "Débogage", shortcut: "stepOut", icon: ArrowUpFromDot, when: stopped, run: (d) => d.debug.step("stepOut") });
// Git
shortcut("gitPanel", "Git", GitBranch);
shortcut("gitHistory", "Git", History);
// Tâches: the run island's chosen one (its ▶), the last one started (its ■).
const chosenTask = () => {
  const v = projectView();
  const items = runItems(v.profile, v.runs);
  const choice = resolveChoice(v.chosen, items, debugView().configs.map((c) => c.name));
  return choice?.kind === "task" ? items.find((i) => i.id === choice.id) : undefined;
};
const runningTask = () => [...projectView().tasks].reverse().find((t) => t.running);
define({ id: "task.run", category: "Tâches", shortcut: "runTask", icon: Play, when: () => Boolean(chosenTask()), run: (d) => d.tasks.run(chosenTask()!) });
define({ id: "task.stop", category: "Tâches", shortcut: "stopTask", icon: Square, when: () => Boolean(runningTask()), run: (d) => d.tasks.stop(runningTask()!.task) });

/** Gives the commands this window's actions (rendered once, inside the workbench). */
export function BuiltinCommands(): null {
  // Read when a command runs: the latest render's (as the workbench's own refs).
  deps = { wb: useWorkbench(), debug: useDebugActions(), tasks: useRunActions(), dialogs: useDialogs(), fail: useFail() };
  useEffect(() => () => { deps = null; }, []);
  return null;
}

/** A menu entry for command `id`: the registry's title and keys (`label`: `useShortcutLabel()`); `onSelect` by default
 * runs the command in `ctx`. */
export function commandEntry(id: string, label: (s: ShortcutId) => string, opts: { ctx?: Ctx; onSelect?: () => void; disabled?: boolean } = {}): MenuEntry {
  const c = getCommand(id)!;
  return {
    type: "item", key: id, label: c.title, icon: c.icon, shortcut: c.shortcut && label(c.shortcut), disabled: opts.disabled,
    onSelect: opts.onSelect ?? (() => void c.run(opts.ctx ?? { windowLabel: deps?.wb.windowLabel ?? "" })),
  };
}
