import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TriangleAlert } from "lucide-react";
import { Button, useDialogs } from "@coresys/cscl-ui";
import { DiagnosticsDialog } from "../settings/DiagnosticsDialog";
import { tr } from "../lib/i18n.ts";

/** After a crash: said once, with its report. A strip like the trust banner, nothing waits for it. */
export function CrashBanner() {
  const [crash, setCrash] = useState<{ file: string; text: string } | null>(null);
  const dialogs = useDialogs();
  useEffect(() => void invoke<{ file: string; text: string } | null>("last_crash").then(setCrash, () => {}), []);
  const [diagnostics, setDiagnostics] = useState(false);
  useEffect(() => {
    // The palette's « Créer un paquet de diagnostic ».
    const open = () => setDiagnostics(true);
    window.addEventListener("absinthe:diagnostics", open);
    return () => window.removeEventListener("absinthe:diagnostics", open);
  }, []);
  const dialog = diagnostics ? <DiagnosticsDialog onClose={() => setDiagnostics(false)} /> : null;
  if (!crash) return dialog;
  const close = () => { setCrash(null); void invoke("dismiss_crash"); };
  return (
    <>
    {dialog}
    <div role="status" className="mx-3 mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-accent-2/45 bg-accent-2-muted px-2.5 py-2 text-[12px]">
      <TriangleAlert size={16} strokeWidth={1.75} className="shrink-0 text-accent-2" />
      <span className="min-w-0 flex-1 text-accent-2">{tr("crashBanner.absinthe_closed_unexpectedly")}</span>
      <div className="flex shrink-0 gap-1.5">
        <Button size="sm" variant="secondary" onClick={() => void dialogs.confirm({ title: crash.file, body: <pre className="selectable max-h-96 overflow-auto whitespace-pre-wrap text-xs">{crash.text}</pre>, confirmLabel: tr("crashBanner.close"), destructive: false })}>{tr("crashBanner.view_report")}</Button>
        <Button size="sm" variant="secondary" onClick={() => setDiagnostics(true)}>{tr("crashBanner.create_a_diagnostic_bundle")}</Button>
        <Button size="sm" variant="secondary" onClick={close}>{tr("crashBanner.dismiss")}</Button>
      </div>
    </div>
    </>
  );
}
