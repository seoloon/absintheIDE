import type { IDockviewPanelProps } from "dockview-react";
import { SettingsForm } from "./SettingsForm";

/** « Réglages » as a dock panel (movable, detachable like any panel). */
export function SettingsPanel(_: IDockviewPanelProps) {
  return (
    <div className="h-full overflow-auto bg-surface">
      <div className="mx-auto max-w-2xl px-8 py-6">
        <h1 className="pb-5 text-lg font-semibold">Réglages</h1>
        <SettingsForm />
      </div>
    </div>
  );
}
