import { useCallback, useEffect, useState } from "react";
import { ExternalLink, GitBranch, GitPullRequestCreate, RefreshCw } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type PrInfo } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { CreatePrDialog } from "./CreatePrDialog";
import { useGit } from "./gitStore";
import { checksText, prBadge, repoLabel } from "./history";

const action = "rounded-md px-1.5 py-0.5 text-[12px] font-medium text-text hover:bg-surface-hover";
const badge = "inline-flex h-[18px] shrink-0 items-center rounded-full border border-[color-mix(in_srgb,var(--color-accent)_45%,transparent)] bg-accent-muted px-1.5 text-[10px] font-semibold uppercase tracking-[0.04em] text-accent";

/** « Pull request » (bottom of « Historique », jet-01 Git): the current branch's pull request read by the user's `gh`
 * (when the panel shows, after a push), its state and checks; « Créer une pull request »; without gh « Ouvrir dans le
 * navigateur » and « Installer GitHub CLI »; gh not logged in: « Se connecter ». */
export function PullRequestCard({ headSubject }: { headSubject: string }) {
  const { windowLabel, dock } = useWorkbench();
  const { info, pushed } = useGit();
  const branch = info?.status?.branch ?? null;
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [pr, setPr] = useState<PrInfo | null>(null);
  const [loading, setLoading] = useState(false);
  const [creating, setCreating] = useState(false);

  const load = useCallback(() => {
    if (!branch) return;
    setLoading(true);
    core.gitPr(windowLabel).then((p) => { setPr(p); setLoading(false); }, (e) => { setPr(null); setLoading(false); void fail(e); });
  }, [branch, fail, windowLabel]);
  // When the panel shows, on another branch, after a push.
  useEffect(load, [branch, pushed, windowLabel]);

  // Typed in a visible terminal, after the user read it.
  const inTerminal = async (title: string, command: string) => {
    const ok = await dialogs.confirm({
      title,
      body: (
        <div className="flex flex-col gap-2">
          <p>Cette commande est tapée dans un nouveau terminal, où vous la suivez :</p>
          <code className="selectable rounded-md bg-surface-raised px-2 py-1 font-mono text-[12px]">{command}</code>
        </div>
      ),
      confirmLabel: "Ouvrir le terminal",
      destructive: false,
    });
    if (ok === true) void core.gitGhTerminal(windowLabel, command).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
  };
  const web = pr?.web ?? null;
  // GitHub's page for the branch (`git push` prints it): compare and create, or « View pull request ».
  const browse = () => web && void openUrl(/^https:\/\/github\.com\//.test(web) && branch ? `${web}/pull/new/${branch.split("/").map(encodeURIComponent).join("/")}` : web).catch(fail);
  const found = pr?.lookup?.kind === "found" ? pr.lookup.pr : null;
  // gh's answer: only a web page is opened.
  const open = () => found && /^https:\/\//.test(found.url) && void openUrl(found.url).catch(fail);
  const repo = web ? repoLabel(web) : null;

  let line: React.ReactNode;
  let actions: { key: string; label: string; run: () => void }[] = [];
  const create = { key: "create", label: "Créer une pull request", run: () => setCreating(true) };
  const openBrowser = { key: "browse", label: "Ouvrir dans le navigateur", run: browse };
  if (!branch) line = "HEAD détaché : pas de pull request.";
  else if (!pr) line = loading ? "Recherche de la pull request…" : "";
  else if (!pr.lookup) {
    line = `${repo ? `${repo} · ` : ""}GitHub CLI (gh) n’est pas installé`;
    actions = [...(web ? [openBrowser] : []), { key: "install", label: "Installer GitHub CLI", run: () => void inTerminal("Installer GitHub CLI ?", pr.install) }];
  } else if (pr.lookup.kind === "loggedOut") {
    line = `${repo ? `${repo} · ` : ""}gh n’est pas connecté à GitHub`;
    actions = [{ key: "login", label: "Se connecter", run: () => void inTerminal("Se connecter à GitHub avec gh ?", pr.login) }, ...(web ? [openBrowser] : [])];
  } else if (pr.lookup.kind === "noPullRequest") {
    line = `${repo ? `${repo} · ` : ""}aucune pull request pour ${branch}`;
    actions = [create];
  } else if (pr.lookup.kind === "failed") {
    line = <span className="text-danger" title={pr.lookup.message}>{pr.lookup.message.split("\n")[0]}</span>;
    actions = [{ key: "retry", label: "Réessayer", run: load }, ...(web ? [openBrowser] : [])];
  } else if (found) line = `${repo ?? found.url.replace(/^https?:\/\//, "").replace(/\/pull\/\d+$/, "")} · ${checksText(found.checks)}`;

  const contextMenu = (e: React.MouseEvent) => {
    const items: MenuEntry[] = [
      { type: "item", icon: ExternalLink, key: "open", label: found ? `Ouvrir #${found.number}` : "Ouvrir dans le navigateur", disabled: !found && !web, onSelect: found ? open : browse },
      { type: "item", icon: GitPullRequestCreate, key: "create", label: "Créer une pull request…", disabled: !branch || !!found || !pr?.lookup, onSelect: () => setCreating(true) },
      { type: "separator", key: "s" },
      { type: "item", icon: RefreshCw, key: "refresh", label: "Actualiser", disabled: !branch, onSelect: load },
    ];
    menu.open(e, items);
  };

  return (
    <div onContextMenu={contextMenu} className="flex shrink-0 flex-col gap-2 border-t border-border px-3.5 py-3 text-[12px]">
      <div className="flex items-center gap-2">
        <GitBranch size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
        <span className="flex-1">Pull request</span>
        {found && (
          <Tooltip label={`Ouvrir #${found.number} dans le navigateur`}>
            <button type="button" onClick={open} className={badge}>{prBadge(found)}</button>
          </Tooltip>
        )}
      </div>
      {line && <div className="text-text-muted">{line}</div>}
      {actions.length > 0 && (
        <div className="-mx-1.5 flex flex-wrap gap-1">
          {actions.map((a) => <button key={a.key} type="button" onClick={a.run} className={action}>{a.label}</button>)}
        </div>
      )}
      {creating && branch && (
        <CreatePrDialog
          branch={branch}
          defaultTitle={headSubject}
          defaultBase={pr?.base ?? "main"}
          onClose={() => setCreating(false)}
          onCreated={() => { setCreating(false); load(); }}
        />
      )}
      {menu.element}
    </div>
  );
}
