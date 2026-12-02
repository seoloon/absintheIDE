import { useSyncExternalStore, type ReactNode } from "react";
import { Segmented } from "../lib/Segmented";
import { settings, subscribeSettings, updateSettings, type Density, type Theme } from "../lib/settings";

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

/** Settings (Phase 1: appearance). Changes apply at once to every window. */
export function SettingsForm() {
  const s = useSyncExternalStore(subscribeSettings, settings);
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
    </div>
  );
}
