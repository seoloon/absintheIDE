import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { IDockviewHeaderActionsProps } from "dockview-react";
import { ChevronDown, ChevronUp, Columns2, Ellipsis, Eye, Plus, SquareArrowOutUpRight } from "lucide-react";
import { DropdownMenu, IconButton, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { core } from "../lib/core";
import { closePanelSafely } from "./closePanel";
import { editorCommands, useEditorCommands } from "../editor/commands";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMarkdown, openPreview } from "../markdown/openPreview";
import type { PanelInfo } from "./types";
import { BOTTOM } from "./sync";
import { useWorkbench } from "../workbench/context";
import { buildWithCargo } from "../lsp/CargoPanel";
import { isSlint } from "../editor/languages";
import { useFail } from "../lib/clipboard";

const infoOf = (p: { params?: unknown }) => (p.params as { info?: PanelInfo } | undefined)?.info;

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
  // Split: the same document in a second editor beside it (both stay in sync), or the tab itself.
  const split = async (direction: "right" | "below") => {
    const group = props.containerApi.addGroup({ referenceGroup: props.group.id, direction });
    if (info?.kind.type === "editor") {
      const p = await core.addPanel(self, info.kind);
      props.containerApi.getPanel(p.id)?.api.moveTo({ group });
    } else {
      active.api.moveTo({ group });
    }
  };
  const detach = async () => {
    const w = await core.newWindow(self, false);
    await core.movePanel(active.id, self, w, null);
  };
  const close = (ids: string[]) => {
    for (const id of ids) {
      const p = props.containerApi.getPanel(id);
      if (p) void closePanelSafely(self, { id, title: infoOf(p)?.title, close: () => p.api.close() }, dialogs);
    }
  };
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
          { type: "item", key: "save", label: "Enregistrer", onSelect: () => editorCommands(active.id)?.save() } as MenuEntry,
          { type: "item", key: "find", label: "Rechercher / remplacer", onSelect: () => editorCommands(active.id)?.find() } as MenuEntry,
          { type: "separator", key: "s0" } as MenuEntry,
          ...([["quickFix", "Afficher les corrections"], ["rename", "Renommer…"], ["definition", "Aller à la définition"], ["references", "Rechercher les références"], ["format", "Formater le document"]] as const).map(
            ([id, text]): MenuEntry => ({ type: "item", key: id, label: text, shortcut: label(id), onSelect: () => editorCommands(active.id)?.lsp(id) }),
          ),
          { type: "separator", key: "s1" } as MenuEntry,
          // The project's Cargo build (its panel shows the output); also on « Cargo »'s own bar.
          ...(rust ? [
            { type: "item", key: "cargo", label: "Compiler avec Cargo", shortcut: label("cargoBuild"), onSelect: () => { showPanel("cargo"); buildWithCargo(self, fail); } } as MenuEntry,
            { type: "separator", key: "s-cargo" } as MenuEntry,
          ] : []),
          // slint-lsp's preview window, and « Valider » = the project's `cargo check` (« Cargo » panel).
          ...(slint ? [
            { type: "item", key: "slint", label: "Aperçu Slint", shortcut: label("preview"), disabled: !slintReady, onSelect: slintPreview } as MenuEntry,
            { type: "item", key: "check", label: "Valider (cargo check)", onSelect: () => { showPanel("cargo"); buildWithCargo(self, fail, "check"); } } as MenuEntry,
            { type: "separator", key: "s-slint" } as MenuEntry,
          ] : []),
        ]
      : []),
    { type: "item", key: "below", label: "Diviser vers le bas", disabled: !canSplit, onSelect: () => void split("below") },
    { type: "separator", key: "s2" },
    { type: "item", key: "others", label: "Fermer les autres onglets", disabled: props.group.panels.length < 2, onSelect: () => close(props.group.panels.filter((p) => p.id !== active.id).map((p) => p.id)) },
    { type: "item", key: "all", label: "Fermer tous les onglets", onSelect: () => close(props.group.panels.map((p) => p.id)) },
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
