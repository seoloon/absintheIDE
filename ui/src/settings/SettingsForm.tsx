import { useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { Button, Switch, TextField, useDialogs } from "@coresys/cscl-ui";
import { invoke } from "@tauri-apps/api/core";
import { core } from "../lib/core";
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
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Apparence</h2>
      <div className="divide-y divide-border">
        <Row label="Thème" hint="« Système » suit le réglage clair ou sombre de l’ordinateur.">
          <Segmented<Theme>
            ariaLabel="Thème"
            value={s.theme}
            onChange={(theme) => void updateSettings({ theme })}
            options={[{ value: "dark", label: "Sombre" }, { value: "light", label: "Clair" }, { value: "system", label: "Système" }]}
          />
        </Row>
        <Row label="Taille de l’interface" hint="Agrandit ou réduit tout l’IDE, de ×0,5 à ×2.">
          <Segmented<string>
            ariaLabel="Taille de l’interface"
            value={String(UI_SCALES.reduce((a, b) => (Math.abs(b - s.uiScale) < Math.abs(a - s.uiScale) ? b : a)))}
            onChange={(v) => void updateSettings({ uiScale: Number(v) })}
            options={UI_SCALES.map((v) => ({ value: String(v), label: `×${String(v).replace(".", ",")}` }))}
          />
        </Row>
      </div>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Éditeur</h2>
      <div className="divide-y divide-border">
        <ImportExport Row={Row} />
        <Row label="Journal" hint="Fichiers gardés sur cette machine, secrets masqués, jamais envoyés.">
          <Segmented<Settings["logLevel"]>
            ariaLabel="Niveau du journal"
            value={s.logLevel}
            onChange={(logLevel) => void updateSettings({ logLevel })}
            options={[{ value: "error", label: "Erreurs" }, { value: "warn", label: "Alertes" }, { value: "info", label: "Infos" }, { value: "debug", label: "Débogage" }]}
          />
          <Button size="sm" variant="secondary" onClick={() => void invoke("logs_open_folder")}>Ouvrir le dossier</Button>
          <Button size="sm" variant="secondary" onClick={() => setDiagnostics(true)}>Paquet de diagnostic…</Button>
          {diagnostics && <DiagnosticsDialog onClose={() => setDiagnostics(false)} />}
        </Row>
        <Row label="Indices en ligne" hint="Types et noms de paramètres affichés dans le code par le serveur de langage.">
          <Switch label="Indices en ligne" checked={s.inlayHints} onChange={(inlayHints) => void updateSettings({ inlayHints })} />
        </Row>
        <Row label="Vérifier avec Clippy" hint="rust-analyzer vérifie le code Rust avec cargo clippy au lieu de cargo check.">

          <Switch label="Vérifier avec Clippy" checked={s.clippyCheck} onChange={(clippyCheck) => void updateSettings({ clippyCheck })} />
        </Row>
      </div>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Formater à l’enregistrement</h2>
      <div className="divide-y divide-border">
        {FORMAT_LANGUAGES.map((l) => {
          const on = s.formatOnSave.includes(l.id);
          // Prettier only formats the web languages (`absinthe_lsp::prettier`); « Formater » itself is Maj+Alt+F.
          const hint = ["typescript", "css", "html", "json"].includes(l.id)
            ? `Prettier du projet s’il est configuré, sinon le serveur de langage (comme ${shortcut("format")}).`
            : `Le serveur de langage (comme ${shortcut("format")}).`;
          return (
            <Row key={l.id} label={l.label} hint={hint}>
              <Switch
                label={`Formater ${l.label} à l’enregistrement`}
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

const SOURCE = { user: "chemin réglé", system: "PATH", module: "MinGit de l’IDE" };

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
      (e: { kind?: string; version?: number[] }) => setFound(e.kind === "tooOld" ? `git ${e.version?.join(".")} : trop ancien (2.40 minimum)` : "Aucun git trouvé"),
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
        <Row label="Chemin de git" hint={`Vide : le git du PATH, puis celui installé par l’IDE. Utilisé : ${found}`}>
          <TextField aria-label="Chemin de git" mono className="w-72" placeholder="git du PATH" value={path} onChange={(e) => setPath(e.target.value)} onBlur={savePath} onKeyDown={(e) => e.key === "Enter" && savePath()} />
        </Row>
        <Row label="Récupérer automatiquement" hint="git fetch toutes les n minutes ; 0 : jamais.">
          <TextField aria-label="Minutes entre deux récupérations" type="number" min={0} className="w-24" value={minutes} onChange={(e) => setMinutes(e.target.value)} onBlur={saveMinutes} onKeyDown={(e) => e.key === "Enter" && saveMinutes()} trailing="min" />
        </Row>
        <Row label="Toujours --force-with-lease" hint="Push remplace les commits distants s’il le faut (jamais --force nu), après une confirmation qui les compte.">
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
  const mb = `${new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 }).format(legacy.bytes / 1e6)} Mo`;
  const remove = async () => {
    const ok = await dialogs.confirm({ title: "Supprimer l’ancien dossier de données ?", body: `${legacy.path} (${mb}) sera supprimé définitivement. Vos réglages et projets récents actuels sont ailleurs et ne sont pas touchés.`, confirmLabel: "Supprimer" });
    if (ok !== true) return;
    try {
      await invoke("legacy_data_delete");
      setLegacy(null);
    } catch (e) {
      void dialogs.confirm({ title: "Suppression impossible", body: String(e), confirmLabel: "Fermer", destructive: false });
    }
  };
  return (
    <>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Anciennes données</h2>
      <div className="divide-y divide-border">
        <Row label="Ancien dossier de données" hint={`${legacy.path} · ${mb}. Copié vers le dossier actuel au premier lancement, jamais modifié depuis.`}>
          <Button size="sm" variant="secondary" onClick={() => void remove()}>Supprimer</Button>
        </Row>
        {legacy.failed.length > 0 && (
          <Row label={`${legacy.failed.length} fichier(s) non copié(s)`} hint={legacy.failed.slice(0, 5).map(([p, why]) => `${p} : ${why}`).join(" · ")}>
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
        <Row label="Shell" hint="Celui des nouveaux terminaux. Les commandes lancées par l’IDE (tâches, Cargo, Git) gardent le shell par défaut.">
          <Segmented<string>
            ariaLabel="Shell"
            value={s.terminalShell ?? fallback}
            onChange={(p) => void updateSettings({ terminalShell: p === fallback ? null : p })}
            options={shells.map((x) => ({ value: x.path, label: x.label }))}
          />
        </Row>
        <Row label="Intégration du shell" hint="Repère l’invite, la saisie et la commande en cours (suggestions du terminal), sans modifier vos fichiers de configuration. Désactivée : le shell démarre comme avant. Pour les nouveaux terminaux.">
          <Switch label="Intégration du shell" checked={s.shellIntegration} onChange={(shellIntegration) => void updateSettings({ shellIntegration })} />
        </Row>
        <Row label="Suggestions" hint={`Propose sous-commandes, options, scripts du projet, branches et chemins pendant la saisie (après une espace ou un tiret, ou ${shortcut("terminalSuggest")}). Rien n’est exécuté pour les trouver. Demande l’intégration du shell.`}>
          <Switch label="Suggestions" checked={s.terminalSuggestions} onChange={(terminalSuggestions) => void updateSettings({ terminalSuggestions })} />
        </Row>
      </div>
    </>
  );
}
