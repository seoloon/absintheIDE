import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { DockviewApi, IDockviewHeaderActionsProps, IDockviewPanel } from "dockview-react";
import { ChevronDown, ChevronUp, Columns2, CopyX, Ellipsis, Eye, Plus, Rows2, SquareArrowOutUpRight, Wrench, XSquare } from "lucide-react";
import { DropdownMenu, IconButton, useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { core } from "../lib/core";
import { closePanelSafely } from "./closePanel";
import { editorCommands, useEditorCommands } from "../editor/commands";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMarkdown, openPreview } from "../markdown/openPreview";
import type { PanelInfo } from "./types";
import { BOTTOM } from "./groups";
import { useWorkbench } from "../workbench/context";
import { buildWithCargo } from "../lsp/CargoPanel";
import { blockedLabel, restricted } from "../project/projectStore";
import { isSlint } from "../editor/languages";
import { useFail } from "../lib/clipboard";
import { commandEntry } from "../commands/builtin";

const infoOf = (p: { params?: unknown }) => (p.params as { info?: PanelInfo } | undefined)?.info;

/** « Diviser »: the same document in a second editor beside `panel` (both stay in sync), or the tab itself. */
export async function splitPanel(api: DockviewApi, window: string, panel: IDockviewPanel, direction: "right" | "below") {
  const group = api.addGroup({ referenceGroup: panel.group.id, direction });
  const info = infoOf(panel);
  if (info?.kind.type === "editor") {
    const p = await core.addPanel(window, info.kind);
    api.getPanel(p.id)?.api.moveTo({ group });
  } else {
    panel.api.moveTo({ group });
  }
}

/** « Détacher dans une nouvelle fenêtre ». */
export async function detachPanel(window: string, id: string) {
  const w = await core.newWindow(window, false);
  await core.movePanel(id, window, w, null);
}

/** Closes these tabs, each asking first when it would lose work. */
export function closePanels(api: DockviewApi, window: string, ids: string[], dialogs: DialogsValue) {
  for (const id of ids) {
    const p = api.getPanel(id);
    if (p) void closePanelSafely(window, { id, title: infoOf(p)?.title, close: () => p.api.close() }, dialogs);
  }
}

/** Right side of each tab bar (design jet-01). Editors: split, detach, more. Bottom panel: new terminal, detach, maximize. */
export function GroupActions(props: IDockviewHeaderActionsProps) {
  const dialogs = useDialogs();
  const label = useShortcutLabel();
  const { showPanel } = useWorkbench();
  const fail = useFail();
  const commands = useEditorCommands(props.activePanel?.id);
  const active = props.activePanel;
  if (!active) return null;
  const self = getCurrentWebviewWindow().label;
  const terminals = props.group.panels.some((p) => BOTTOM.includes(infoOf(p)?.kind.type ?? ""));
  const info = infoOf(active);

  const newTerminal = async () => {
    const p = await core.openTerminal(self);
    const panel = props.containerApi.getPanel(p.id);
    if (panel && panel.group.id !== props.group.id) panel.api.moveTo({ group: props.group });
    panel?.api.setActive();
  };
  const split = (direction: "right" | "below") => splitPanel(props.containerApi, self, active, direction);
  const detach = () => detachPanel(self, active.id);
  const close = (ids: string[]) => closePanels(props.containerApi, self, ids, dialogs);
  const maximized = props.api.isMaximized();
  const canSplit = info?.kind.type === "editor" || props.group.panels.length > 1;
  const editor = info?.kind.type === "editor";
  const rust = info?.kind.type === "editor" && /(\.rs|Cargo\.toml)$/.test(info.kind.path);
  const slint = info?.kind.type === "editor" && isSlint(info.kind.path);
  const slintPreview = () => editorCommands(active.id)?.slintPreview();
  const slintReady = !!commands?.servers.length; // like the editor's own menu
  // shortcut: cscl-ui MenuEntry has no shortcut field yet; the shortcuts show in tooltips and « Réglages ».
  const more: MenuEntry[] = [
    ...(editor
      ? [
          // Looked up on selection: the editor registers once its document is loaded.
          // Titles and keys from the command registry; they act on this group's editor.
          commandEntry("shortcut.save", label, { onSelect: () => editorCommands(active.id)?.save() }),
          commandEntry("shortcut.find", label, { onSelect: () => editorCommands(active.id)?.find() }),
          { type: "separator", key: "s0" } as MenuEntry,
          ...(["quickFix", "rename", "definition", "references", "format"] as const).map((id) => commandEntry(`lsp.${id}`, label, { onSelect: () => editorCommands(active.id)?.lsp(id) })),
          { type: "separator", key: "s1" } as MenuEntry,
          // The project's Cargo build (its panel shows the output); also on « Cargo »'s own bar.
          ...(rust ? [
            commandEntry("shortcut.cargoBuild", label, { blocked: restricted(), onSelect: () => { showPanel("cargo"); buildWithCargo(self, fail); } }),
            { type: "separator", key: "s-cargo" } as MenuEntry,
          ] : []),
          // slint-lsp's preview window, and « Valider » = the project's `cargo check` (« Cargo » panel).
          ...(slint ? [
            { type: "item", icon: Eye, key: "slint", label: "Aperçu Slint", shortcut: label("preview"), disabled: !slintReady, onSelect: slintPreview } as MenuEntry,
            { type: "item", icon: Wrench, key: "check", label: blockedLabel("Valider (cargo check)", restricted()), disabled: restricted(), onSelect: () => { showPanel("cargo"); buildWithCargo(self, fail, "check"); } } as MenuEntry,
            { type: "separator", key: "s-slint" } as MenuEntry,
          ] : []),
        ]
      : []),
    { type: "item", icon: Rows2, key: "below", label: "Diviser vers le bas", disabled: !canSplit, onSelect: () => void split("below") },
    { type: "separator", key: "s2" },
    { type: "item", icon: CopyX, key: "others", label: "Fermer les autres onglets", disabled: props.group.panels.length < 2, onSelect: () => close(props.group.panels.filter((p) => p.id !== active.id).map((p) => p.id)) },
    { type: "item", icon: XSquare, key: "all", label: "Fermer tous les onglets", onSelect: () => close(props.group.panels.map((p) => p.id)) },
  ];
  const tip = (label: string, button: React.ReactElement<Record<string, unknown>>, shortcut?: string) => (
    <Tooltip label={label} shortcut={shortcut} side="bottom">{button}</Tooltip>
  );

  return (
    <div className="flex h-full items-center gap-0.5 pr-1.5">
      {terminals ? (
        <>
          {tip("Nouveau terminal", <IconButton aria-label="Nouveau terminal" size="sm" variant="ghost" onClick={() => void newTerminal()}><Plus size={16} strokeWidth={1.75} /></IconButton>, label("newTerminal"))}
          {tip("Détacher dans une nouvelle fenêtre", <IconButton aria-label="Détacher dans une nouvelle fenêtre" size="sm" variant="ghost" onClick={() => void detach()}><SquareArrowOutUpRight size={16} strokeWidth={1.75} /></IconButton>)}
          {tip(maximized ? "Réduire le panneau" : "Agrandir le panneau", (
            <IconButton aria-label={maximized ? "Réduire le panneau" : "Agrandir le panneau"} size="sm" variant="ghost" onClick={() => (maximized ? props.api.exitMaximized() : props.api.maximize())}>
              {maximized ? <ChevronDown size={16} strokeWidth={1.75} /> : <ChevronUp size={16} strokeWidth={1.75} />}
            </IconButton>
          ))}
        </>
      ) : (
        <>
          {info?.kind.type === "editor" && isMarkdown(info.kind.path) && (
            tip("Ouvrir l’aperçu", <IconButton aria-label="Ouvrir l’aperçu" size="sm" variant="ghost" onClick={() => void openPreview(props.containerApi, self, active)}><Eye size={16} strokeWidth={1.75} /></IconButton>, label("preview"))
          )}
          {slint && tip("Aperçu Slint", <IconButton aria-label="Aperçu Slint" size="sm" variant="ghost" disabled={!slintReady} onClick={slintPreview}><Eye size={16} strokeWidth={1.75} /></IconButton>, label("preview"))}
          {tip("Diviser à droite", <IconButton aria-label="Diviser à droite" size="sm" variant="ghost" disabled={!canSplit} onClick={() => void split("right")}><Columns2 size={16} strokeWidth={1.75} /></IconButton>)}
          {tip("Détacher dans une nouvelle fenêtre", <IconButton aria-label="Détacher dans une nouvelle fenêtre" size="sm" variant="ghost" onClick={() => void detach()}><SquareArrowOutUpRight size={16} strokeWidth={1.75} /></IconButton>)}
          <DropdownMenu
            items={more}
            align="end"
            trigger={(open) => (
              tip("Plus d’actions", <IconButton aria-label="Plus d’actions" size="sm" variant="ghost" onClick={open}><Ellipsis size={16} strokeWidth={1.75} /></IconButton>)
            )}
          />
        </>
      )}
    </div>
  );
}
