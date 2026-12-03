import { useSyncExternalStore, type ReactNode } from "react";
import { Kbd, Switch } from "@coresys/cscl-ui";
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
