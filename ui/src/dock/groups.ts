/** The bottom panel's tabs (jet-01): terminals, « Problèmes », « Cargo », « Sortie », then « Console de débogage ». */
export const BOTTOM = ["terminal", "problems", "cargo", "output", "debugConsole"];
/** The side panels, shown one at a time by the activity bar. */
export const SIDE = ["files", "git", "search", "routes", "debug"];

/** How a dock group looks, from its panels' kinds. `side`: jet-01's side column (side panels only, switched by the
 * activity bar) or « Historique » alone: no tab strip (the panel's own heading is its drag handle, `PanelHeading`), and
 * it keeps its width when the window resizes. `bottom`: keeps its height. Anything mixed is an editor group: tabs. */
export function groupLook(kinds: (string | undefined)[]): { side: boolean; bottom: boolean } {
  const all = (types: string[]) => kinds.length > 0 && kinds.every((k) => types.includes(k ?? ""));
  return { side: all(SIDE) || all(["history"]), bottom: all(BOTTOM) };
}
