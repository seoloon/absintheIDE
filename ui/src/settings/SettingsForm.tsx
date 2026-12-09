import { useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { Button, Switch, TextField, useDialogs } from "@coresys/cscl-ui";
import { invoke } from "@tauri-apps/api/core";
import { core } from "../lib/core";
import { LANGUAGES, tr, language } from "../lib/i18n.ts";
import { useGit } from "../git/gitStore";
import { Segmented } from "../lib/Segmented";
import { ImportExport } from "./ImportExport";
import { DiagnosticsDialog } from "./DiagnosticsDialog";
import { useShortcutLabel } from "../workbench/shortcuts";
import { FORMAT_LANGUAGES, settings, subscribeSettings, updateSettings, type Settings, type Theme, UI_SCALES } from "../lib/settings";

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    // Narrow (the home window, a small panel): the control drops under its label instead of squeezing it.
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2 py-3">
      <div className="flex min-w-[min(220px,100%)] flex-1 flex-col gap-0.5">
        <span className="text-[13px]">{label}</span>
        {hint && <span className="text-xs text-text-muted">{hint}</span>}
      </div>
      <div className="max-w-full [&>*]:max-w-full">{children}</div>
    </div>
  );
}

/** Settings: appearance, editor, formatting, Git, terminal (the shortcuts have their own tab). Changes apply at once to every window. */
export function SettingsForm() {
  const [diagnostics, setDiagnostics] = useState(false);
  const s = useSyncExternalStore(subscribeSettings, settings);
  const shortcut = useShortcutLabel();
  return (
    <div className="flex flex-col">
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("settingsForm.appearance")}</h2>
      <div className="divide-y divide-border">
        <Row label="Langue / Language">
          <Segmented<string>
            ariaLabel="Langue / Language"
            value={s.language}
            onChange={(language) => void updateSettings({ language })}
            options={[{ value: "system", label: tr("settingsForm.system") }, ...LANGUAGES.map((l) => ({ value: l.id, label: l.label }))]}
          />
        </Row>
        <Row label={tr("settingsForm.theme")} hint={tr("settingsForm.system_follows_the_computer_s")}>
          <Segmented<Theme>
            ariaLabel={tr("settingsForm.theme")}
            value={s.theme}
            onChange={(theme) => void updateSettings({ theme })}
            options={[{ value: "dark", label: tr("settingsForm.dark") }, { value: "light", label: tr("settingsForm.light") }, { value: "system", label: tr("settingsForm.system") }]}
          />
        </Row>
        <Row label={tr("settingsForm.interface_size")} hint={tr("settingsForm.enlarges_or_shrinks_the_whole")}>
          <Segmented<string>
            ariaLabel={tr("settingsForm.interface_size")}
            value={String(UI_SCALES.reduce((a, b) => (Math.abs(b - s.uiScale) < Math.abs(a - s.uiScale) ? b : a)))}
            onChange={(v) => void updateSettings({ uiScale: Number(v) })}
            options={UI_SCALES.map((v) => ({ value: String(v), label: `×${v.toLocaleString(language)}` }))}
          />
        </Row>
      </div>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("settingsForm.editor")}</h2>
      <div className="divide-y divide-border">
        <ImportExport Row={Row} />
        <Row label={tr("settingsForm.log")} hint={tr("settingsForm.files_kept_on_this_machine")}>
          <Segmented<Settings["logLevel"]>
            ariaLabel={tr("settingsForm.log_level")}
            value={s.logLevel}
            onChange={(logLevel) => void updateSettings({ logLevel })}
            options={[{ value: "error", label: tr("settingsForm.errors") }, { value: "warn", label: tr("settingsForm.warnings") }, { value: "info", label: "Infos" }, { value: "debug", label: tr("settingsForm.debug") }]}
          />
          <Button size="sm" variant="secondary" onClick={() => void invoke("logs_open_folder")}>{tr("settingsForm.open_folder")}</Button>
          <Button size="sm" variant="secondary" onClick={() => setDiagnostics(true)}>{tr("settingsForm.diagnostic_bundle")}</Button>
          {diagnostics && <DiagnosticsDialog onClose={() => setDiagnostics(false)} />}
        </Row>
        <Row label={tr("settingsForm.inlay_hints")} hint={tr("settingsForm.types_and_parameter_names_shown")}>
          <Switch label={tr("settingsForm.inlay_hints")} checked={s.inlayHints} onChange={(inlayHints) => void updateSettings({ inlayHints })} />
        </Row>
        <Row label={tr("settingsForm.check_with_clippy")} hint={tr("settingsForm.rust_analyzer_checks_rust_code")}>

          <Switch label={tr("settingsForm.check_with_clippy")} checked={s.clippyCheck} onChange={(clippyCheck) => void updateSettings({ clippyCheck })} />
        </Row>
      </div>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("settingsForm.format_on_save")}</h2>
      <div className="divide-y divide-border">
        {FORMAT_LANGUAGES.map((l) => {
          const on = s.formatOnSave.includes(l.id);
          // Prettier only formats the web languages (`absinthe_lsp::prettier`); « Formater » itself is Maj+Alt+F.
          const hint = ["typescript", "css", "html", "json"].includes(l.id)
            ? tr("settingsForm.the_project_s_prettier_if", { value: shortcut("format") })
            : tr("settingsForm.the_language_server_like", { value: shortcut("format") });
          return (
            <Row key={l.id} label={l.label} hint={hint}>
              <Switch
                label={tr("settingsForm.format_on_save_2", { label: l.label })}
                checked={on}
                onChange={(v) => void updateSettings({ formatOnSave: v ? [...s.formatOnSave, l.id] : s.formatOnSave.filter((x) => x !== l.id) })}
              />
            </Row>
          );
        })}
      </div>
      <GitSettings />
      <TerminalSettings />
      <LegacyData />
    </div>
  );
}

const SOURCE = { user: tr("settingsForm.set_path"), system: "PATH", module: tr("settingsForm.ide_s_mingit") };

/** « Git »: which git runs (conception §2.1), periodic fetch, « Toujours --force-with-lease ». */
function GitSettings() {
  const s = useSyncExternalStore(subscribeSettings, settings);
  const [path, setPath] = useState(s.gitPath ?? "");
  const [minutes, setMinutes] = useState(String(s.gitFetchMinutes));
  const [found, setFound] = useState("…");
  // MinGit installed or removed, or the path changed: the projects found git again.
  const git = useGit().info;
  const located = `${git?.missing?.kind}:${git?.root}`;
  useEffect(() => setPath(s.gitPath ?? ""), [s.gitPath]);
  useEffect(() => {
    void core.gitLocate().then(
      (g) => setFound(`git ${g.version.join(".")} (${SOURCE[g.source]}) : ${g.program}`),
      (e: { kind?: string; version?: number[] }) => setFound(e.kind === "tooOld" ? tr("settingsForm.git_too_old", { version: e.version?.join(".") ?? "" }) : tr("settingsForm.no_git_found")),
    );
  }, [s.gitPath, located]);
  const savePath = () => { const p = path.trim() || null; if (p !== s.gitPath) void updateSettings({ gitPath: p }); };
  const saveMinutes = () => {
    const n = Math.max(0, Math.min(1440, Math.round(Number(minutes) || 0)));
    setMinutes(String(n));
    if (n !== s.gitFetchMinutes) void updateSettings({ gitFetchMinutes: n });
  };
  return (
    <>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Git</h2>
      <div className="divide-y divide-border">
        <Row label={tr("settingsForm.git_path")} hint={tr("settingsForm.empty_the_git_on_the", { found })}>
          <TextField aria-label={tr("settingsForm.git_path")} mono className="w-72" placeholder={tr("settingsForm.git_from_the_path")} value={path} onChange={(e) => setPath(e.target.value)} onBlur={savePath} onKeyDown={(e) => e.key === "Enter" && savePath()} />
        </Row>
        <Row label={tr("settingsForm.fetch_automatically")} hint={tr("settingsForm.git_fetch_every_n_minutes")}>
          <TextField aria-label={tr("settingsForm.minutes_between_two_fetches")} type="number" min={0} className="w-24" value={minutes} onChange={(e) => setMinutes(e.target.value)} onBlur={saveMinutes} onKeyDown={(e) => e.key === "Enter" && saveMinutes()} trailing="min" />
        </Row>
        <Row label="Toujours --force-with-lease" hint={tr("settingsForm.push_replaces_remote_commits_if")}>
          <Switch label="Toujours --force-with-lease" checked={s.gitForceWithLease} onChange={(gitForceWithLease) => void updateSettings({ gitForceWithLease })} />
        </Row>
      </div>
    </>
  );
}

interface Legacy { path: string; bytes: number; failed: [string, string][] }

/** « Anciennes données »: the folder of the previous identifier (`dev.coresys.absinthe`), kept after its copy. Shown only
 * while it exists; deleting it is the user's choice, after a confirmation. What could not be copied is listed. */
function LegacyData() {
  const dialogs = useDialogs();
  const [legacy, setLegacy] = useState<Legacy | null>(null);
  useEffect(() => void invoke<Legacy | null>("legacy_data").then(setLegacy, () => setLegacy(null)), []);
  if (!legacy) return null;
  const mb = tr("settingsForm.mb", { value: new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(legacy.bytes / 1e6) });
  const remove = async () => {
    const ok = await dialogs.confirm({ title: tr("settingsForm.delete_the_old_data_folder"), body: tr("settingsForm.will_be_permanently_deleted_your", { path: legacy.path, mb }), confirmLabel: tr("settingsForm.delete") });
    if (ok !== true) return;
    try {
      await invoke("legacy_data_delete");
      setLegacy(null);
    } catch (e) {
      void dialogs.confirm({ title: tr("settingsForm.cannot_delete"), body: String(e), confirmLabel: tr("settingsForm.close"), destructive: false });
    }
  };
  return (
    <>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("settingsForm.old_data")}</h2>
      <div className="divide-y divide-border">
        <Row label={tr("settingsForm.old_data_folder")} hint={tr("settingsForm.copied_to_the_current_folder", { path: legacy.path, mb })}>
          <Button size="sm" variant="secondary" onClick={() => void remove()}>{tr("settingsForm.delete")}</Button>
        </Row>
        {legacy.failed.length > 0 && (
          <Row label={tr("settingsForm.file_s_not_copied", { length: legacy.failed.length })} hint={legacy.failed.slice(0, 5).map(([p, why]) => `${p} : ${why}`).join(" · ")}>
            <span />
          </Row>
        )}
      </div>
    </>
  );
}

/** « Terminal »: the shell of new terminals and its integration (conception phase 3 §7). */
function TerminalSettings() {
  const s = useSyncExternalStore(subscribeSettings, settings);
  const shortcut = useShortcutLabel();
  const [shells, setShells] = useState<{ label: string; path: string }[]>([]);
  useEffect(() => void core.terminalShells().then(setShells, () => setShells([])), []);
  const fallback = shells[0]?.path ?? "";
  return (
    <>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Terminal</h2>
      <div className="divide-y divide-border">
        <Row label="Shell" hint={tr("settingsForm.the_one_of_new_terminals")}>
          <Segmented<string>
            ariaLabel="Shell"
            value={s.terminalShell ?? fallback}
            onChange={(p) => void updateSettings({ terminalShell: p === fallback ? null : p })}
            options={shells.map((x) => ({ value: x.path, label: x.label }))}
          />
        </Row>
        <Row label={tr("settingsForm.shell_integration")} hint={tr("settingsForm.marks_the_prompt_the_input")}>
          <Switch label={tr("settingsForm.shell_integration")} checked={s.shellIntegration} onChange={(shellIntegration) => void updateSettings({ shellIntegration })} />
        </Row>
        <Row label="Suggestions" hint={tr("settingsForm.suggests_subcommands_options_project_scripts", { value: shortcut("terminalSuggest") })}>
          <Switch label="Suggestions" checked={s.terminalSuggestions} onChange={(terminalSuggestions) => void updateSettings({ terminalSuggestions })} />
        </Row>
      </div>
    </>
  );
}
