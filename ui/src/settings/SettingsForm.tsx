import { useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { Kbd, Switch, TextField } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useGit } from "../git/gitStore";
import { Segmented } from "../lib/Segmented";
import { BINDINGS } from "../workbench/keymap";
import { useShortcutLabel } from "../workbench/shortcuts";
import { FORMAT_LANGUAGES, settings, subscribeSettings, updateSettings, type Density, type Theme } from "../lib/settings";

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-6 py-3">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[13px]">{label}</span>
        {hint && <span className="text-xs text-text-muted">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

/** Settings (Phase 1: appearance, and the list of keyboard shortcuts). Changes apply at once to every window. */
export function SettingsForm() {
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
        <Row label="Densité" hint="Hauteur des lignes de liste et de code.">
          <Segmented<Density>
            ariaLabel="Densité"
            value={s.density}
            onChange={(density) => void updateSettings({ density })}
            options={[{ value: "comfortable", label: "Confortable" }, { value: "compact", label: "Compacte" }]}
          />
        </Row>
      </div>
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Éditeur</h2>
      <div className="divide-y divide-border">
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
      {/* Read-only in Phase 1 (customization: Phase 3); generated from the bindings the app actually uses. */}
      <h2 className="pb-1 pt-6 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Raccourcis clavier</h2>
      <dl aria-label="Raccourcis clavier" className="divide-y divide-border">
        {BINDINGS.map((b) => (
          <div key={b.id} className="flex items-center gap-6 py-2">
            <dt className="min-w-0 flex-1 text-[13px]">{b.label}</dt>
            <dd><Kbd keys={[shortcut(b.id)]} /></dd>
          </div>
        ))}
      </dl>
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
