import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button, InlineBanner, ShortcutRecorder, TextField, useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { useFail } from "../lib/clipboard";
import { BINDINGS, isMac, sameKeys, type Binding, type Scope, type ShortcutId } from "../workbench/keymap";
import { formatCombo, parseCombo, recordCombo } from "../workbench/keybindings";
import { saveKeybindings, useKeybindings, useShortcutLabel } from "../workbench/shortcuts";
import { Ban, RotateCcw } from "lucide-react";
import { tr } from "../lib/i18n.ts";

const SCOPES: [Scope, string][] = [["window", tr("keybindingsPanel.window")], ["editor", tr("keybindingsPanel.editor_and_fields")], ["terminal", "Terminal"]];

/** « Réglages › Raccourcis » (conception phase 3 §5): every shortcut by where it acts, a recorder per row, the
 * conflicts in red with the other command's name, « Rétablir » per row and for all. Written to `keybindings.json`
 * (« Ouvrir keybindings.json »: the file itself, reloaded when saved). */
export function KeybindingsPanel() {
  // An invalid file is never written over (its entries would be lost): edits wait until it is fixed.
  const { user, conflicts, error, unreadable } = useKeybindings();
  const label = useShortcutLabel();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [query, setQuery] = useState("");
  const [refused, setRefused] = useState<{ id: ShortcutId; message: string } | null>(null);
  // The key pressed in a recorder: its character and physical key (the recorder itself only gives the latter).
  const pressed = useRef<KeyboardEvent | null>(null);

  const overridden = (id: ShortcutId) => id in user;
  const write = (id: ShortcutId, combo: string | null) => {
    const { [id]: _, ...rest } = user;
    setRefused(null);
    void saveKeybindings(combo === null ? rest : { ...rest, [id]: combo }).catch(fail);
  };
  const record = (b: Binding) => {
    const e = pressed.current;
    if (!e) return;
    const c = parseCombo(recordCombo(e, isMac), isMac);
    if (typeof c === "string") return setRefused({ id: b.id, message: c });
    // Its own default keys: no entry left in the file.
    write(b.id, sameKeys(c, b, isMac) ? null : formatCombo(c, isMac));
  };
  const resetAll = async () => {
    const ok = await dialogs.confirm({ title: tr("keybindingsPanel.reset_all_shortcuts"), body: tr("keybindingsPanel.the_default_combinations_replace_all"), confirmLabel: tr("keybindingsPanel.reset_all") });
    if (ok === true) { setRefused(null); void saveKeybindings({}).catch(fail); }
  };

  const q = query.trim().toLowerCase();
  const shown = BINDINGS.filter((b) => !q || b.label.toLowerCase().includes(q) || label(b.id).toLowerCase().includes(q));
  return (
    <div className="flex flex-col">
      {error && (
        <InlineBanner
          variant="warning"
          className="mb-4"
          message={<span className="whitespace-pre-wrap">{unreadable ? tr("keybindingsPanel.fix_the_file_open_keybindings", { error }) : error}</span>}
        />
      )}
      <div className="flex flex-wrap items-center gap-2 pb-2">
        <div className="min-w-48 flex-1">
          <TextField aria-label={tr("keybindingsPanel.search_a_shortcut")} placeholder={tr("keybindingsPanel.search_a_command_or_keys")} className="w-full" value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        <Button size="sm" variant="ghost" disabled={unreadable || !Object.keys(user).length} onClick={() => void resetAll()}>{tr("keybindingsPanel.reset_all")}</Button>
        <Button size="sm" variant="secondary" onClick={() => void invoke("open_keybindings").catch(fail)}>{tr("keybindingsPanel.open_keybindings_json")}</Button>
      </div>
      {SCOPES.map(([scope, title]) => {
        const rows = shown.filter((b) => (b.scope ?? "window") === scope);
        if (!rows.length) return null;
        return (
          <section key={scope} aria-label={title}>
            <h2 className="pb-1 pt-4 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{title}</h2>
            <div className="divide-y divide-border">
              {rows.map((b) => {
                const others = conflicts.filter((c) => c.id === b.id).map((c) => c.with);
                const keys = label(b.id);
                return (
                  <div
                    key={b.id}
                    className="flex items-center gap-3 py-2"
                    onContextMenu={(e) => menu.open(e, [
                      { type: "item", icon: RotateCcw, key: "reset", label: tr("keybindingsPanel.reset"), disabled: unreadable || !overridden(b.id), onSelect: () => write(b.id, null) },
                      { type: "item", icon: Ban, key: "off", label: tr("keybindingsPanel.disable"), disabled: unreadable || !keys, onSelect: () => write(b.id, "") },
                    ])}
                  >
                    <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                      <span className="text-[13px]">{b.label}</span>
                      {others.length > 0 && <span className="text-xs text-danger">{tr("keybindingsPanel.conflicts_with")}{" "}{others.map((o) => `${tr("quote.open")}${o}${tr("quote.close")}`).join(", ")}</span>}
                      {refused?.id === b.id && <span className="text-xs text-danger">{refused.message}</span>}
                    </div>
                    {overridden(b.id) && !unreadable && <Button size="sm" variant="ghost" onClick={() => write(b.id, null)}>{tr("keybindingsPanel.reset")}</Button>}
                    <span
                      data-keys-recorder=""
                      onKeyDownCapture={(e) => {
                        pressed.current = e.nativeEvent;
                        // An F-key alone (the recorder wants a modifier): recorded here, and the recorder stops.
                        if (/^F\d{1,2}$/.test(e.key) && !e.ctrlKey && !e.altKey && !e.metaKey) {
                          e.preventDefault();
                          e.stopPropagation();
                          record(b);
                          (e.target as HTMLElement).blur();
                        }
                      }}
                    >
                      <ShortcutRecorder disabled={unreadable} className="min-w-28 normal-case tracking-normal" value={keys || tr("keybindingsPanel.disabled")} recordingLabel={tr("keybindingsPanel.press_the_keys")} onChange={() => record(b)} />
                    </span>
                  </div>
                );
              })}
            </div>
          </section>
        );
      })}
      {menu.element}
    </div>
  );
}
