import { useState } from "react";
import { Server } from "lucide-react";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { SshHostsDialog } from "./SshHostsDialog";
import { sshAlias, useSshHosts } from "./sshStore";

/** The status bar's host: shown only for a project that lives on an SSH host. Click: the hosts. */
export function SshStatusItem() {
  const { windowLabel, workspace } = useWorkbench();
  const root = workspace.root;
  const hosts = useSshHosts(windowLabel);
  const [open, setOpen] = useState(false);
  const alias = root ? sshAlias(root) ?? (root.replace(/\\/g, "/").match(/^\/@ssh\/([^/]+)/)?.[1] ?? null) : null;
  if (!alias) return null;
  const h = hosts.find((x) => x.alias === alias);
  const state = h?.state ?? "offline";
  const text = state === "connected" ? alias : state === "reconnecting" ? `${alias} · reconnexion…` : `${alias} · hors ligne`;
  const colour = state === "connected" ? "text-accent" : state === "reconnecting" ? "text-warning" : "text-danger";
  return (
    <>
      <Tooltip label={h?.message ?? "Hôte SSH du projet : gérer les connexions"}>
        <button type="button" onClick={() => setOpen(true)} className={`flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] hover:bg-surface-hover ${colour}`}><Server size={13} strokeWidth={1.75} />{text}</button>
      </Tooltip>
      {open && <SshHostsDialog windowLabel={windowLabel} onClose={() => setOpen(false)} />}
    </>
  );
}
