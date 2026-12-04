import { Kbd } from "@coresys/cscl-ui";
import { isMac } from "../workbench/keymap";

/** A shortcut's label (`useShortcutLabel()`) as keycaps without « + » between them (jet-01: title bar, palette). */
export function Keys({ label }: { label: string }) {
  const keys = isMac ? Array.from(label) : label.split("+");
  return <span className="flex shrink-0 gap-[3px]">{keys.map((k, i) => <Kbd key={i} keys={[k]} />)}</span>;
}
