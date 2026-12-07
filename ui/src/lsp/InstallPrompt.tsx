import { Button, InlineBanner, useDialogs } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { failure, serverId, serverRoot, useServers } from "./ServerStatus";
import { tr } from "../lib/i18n.ts";

/** Banner of an editor whose language server, or what it needs (the Rust toolchain, `rust-src`), is missing: why,
 * the exact command, « Installer… » (asks first, then types it in a new terminal in the server's folder) and
 * « Réessayer » once it is installed. Nothing runs by itself. */
export function InstallPrompt({ server }: { server: string }) {
  const { windowLabel, dock } = useWorkbench();
  const dialogs = useDialogs();
  const state = useServers(windowLabel).states.get(server);
  if (state?.kind !== "failed" || !state.install) return null;
  const id = serverId(server);
  const shown = state.install;
  const command = <code className="break-all font-mono text-[12px] text-text">{state.install}</code>;

  const install = async () => {
    const ok = await dialogs.confirm({
      title: tr("installPrompt.install_what_is_missing", { id }),
      body: <span className="flex flex-col gap-2">{command}<span>{tr("installPrompt.the_command_will_be_run")}{" "}{serverRoot(server)}.</span></span>,
      confirmLabel: tr("installPrompt.install"),
      destructive: false,
    });
    if (ok !== true) return;
    core.lspInstall(windowLabel, server, shown).then(
      (p) => dock?.getPanel(p.id)?.api.setActive(),
      (e) => void dialogs.confirm({ title: tr("installPrompt.installation_failed"), body: String(e), confirmLabel: tr("installPrompt.close"), destructive: false }),
    );
  };

  return (
    <InlineBanner
      variant="warning"
      className="m-2"
      message={<span className="flex min-w-0 flex-col gap-1"><span>{failure(state)}</span>{command}</span>}
      action={
        <span className="flex gap-2">
          <Button size="sm" variant="secondary" onClick={() => void install()}>{tr("installPrompt.install_2")}</Button>
          <Button size="sm" variant="secondary" onClick={() => void core.lspRestart(server)}>{tr("installPrompt.retry")}</Button>
        </span>
      }
    />
  );
}
