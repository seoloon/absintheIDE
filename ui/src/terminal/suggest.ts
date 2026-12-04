/** The terminal's suggestions, the parts that decide what is typed and when a key is taken (conception phase 3 §7). */

export type ShellState = "unknown" | "prompt" | "input" | "running";

/** What to write to the shell to replace `typed` (the word before the cursor, as typed) with `insert`: the rest of the
 * word when it extends it, else one DEL (the Backspace key's byte) per character typed, then the word. */
export function acceptText(typed: string, insert: string): string {
  if (insert.startsWith(typed)) return insert.slice(typed.length);
  return "\x7f".repeat([...typed].length) + insert;
}

/** Whether the shell waits for input, as the view must believe it: the core's state (its integration's marks), except
 * that a line run with Enter counts as running until the shell's next prompt — a prompt that marks itself may never
 * say that a command started (`C`), and the keys of that command must never be taken. */
export class InputGate {
  private core: ShellState = "unknown";
  private ran = false;
  get input(): boolean { return this.core === "input" && !this.ran; }
  onCore(state: ShellState): void {
    if (state === "prompt") this.ran = false;
    this.core = state;
  }
  /** Enter was sent to the shell. */
  onEnter(): void {
    if (this.core === "input") this.ran = true;
  }
}

/** What `key` does to the open menu; `null`: it goes to the shell (always, the menu closed). */
export function menuAction(key: string, open: boolean): "up" | "down" | "accept" | "close" | null {
  if (!open) return null;
  switch (key) {
    case "ArrowUp": return "up";
    case "ArrowDown": return "down";
    case "Tab": case "Enter": return "accept";
    case "Escape": return "close";
    default: return null;
  }
}

/** The menu opens by itself once a space or a `-` is typed (one key, not a paste). */
export const opensMenu = (data: string): boolean => data === " " || data === "-";

/** The suggestions that extend `text` (the word typed, unquoted), whatever the case and the quotes: those a menu
 * opened by typing shows (a fuzzy match there would let Enter replace what was typed by something else). */
export const extending = <T extends { label: string; insert: string }>(items: T[], text: string): T[] => {
  const bare = (s: string) => s.replace(/['"]/g, "").toLowerCase();
  const w = bare(text);
  return items.filter((s) => bare(s.insert).startsWith(w) || bare(s.label).startsWith(w));
};
