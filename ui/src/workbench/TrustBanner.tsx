import { ShieldAlert } from "lucide-react";
import { Button } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { dismissTrust, restricted, useProject } from "../project/projectStore";
import { useWorkbench } from "./context";

/** « Faire confiance », « Faire confiance au dossier parent » (the project, or its parent folder): the servers start
 * again in their full mode, no reload. */
export function useTrustActions() {
  const { workspace } = useWorkbench();
  const { trust } = useProject();
  const fail = useFail();
  return {
    trust: () => void core.projectTrustGrant(workspace.root).catch(fail),
    trustParent: trust?.parent ? () => void core.projectTrustGrant(trust.parent!).catch(fail) : null,
    parent: trust?.parent ?? null,
    revoke: () => void core.projectTrustRevoke(workspace.root).catch(fail),
  };
}

/** Restricted mode (conception phase 3 §12): what it cuts, and the choice. A strip above the panels, not a dialog:
 * nothing waits for it; « Rester en mode restreint » closes it, the status bar's badge stays. */
export function TrustBanner() {
  const v = useProject();
  const a = useTrustActions();
  if (!restricted(v) || v.trustDismissed) return null;
  const rust = v.profile?.packageManagers.some((m) => m.kind === "cargo");
  return (
    <div role="status" className="mx-3 mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-accent-2/45 bg-accent-2-muted px-2.5 py-2 text-[12px]">
      <ShieldAlert size={16} strokeWidth={1.75} className="shrink-0 text-accent-2" />
      <span className="min-w-0 flex-1 text-accent-2">
        Ce projet peut exécuter du code dès son ouverture (serveurs de langage, scripts de build, tâches). Il est ouvert en mode restreint.
        {rust && <span className="text-text-muted"> Sans scripts de build ni macros procédurales, rust-analyzer peut signaler de fausses erreurs.</span>}
      </span>
      <div className="flex shrink-0 flex-wrap gap-1.5">
        <Button size="sm" variant="primary" onClick={a.trust}>Faire confiance</Button>
        {a.trustParent && (
          <Tooltip label={`Tous les projets de ${a.parent}`}>
            <Button size="sm" variant="secondary" onClick={a.trustParent}>Faire confiance au dossier parent</Button>
          </Tooltip>
        )}
        <Button size="sm" variant="secondary" onClick={dismissTrust}>Rester en mode restreint</Button>
      </div>
    </div>
  );
}
