import type { DropTarget } from "./types";

/** The bottom panel's tabs (jet-01): terminals, « Problèmes », « Cargo », « Sortie », then « Console de débogage ». */
export const BOTTOM = ["terminal", "problems", "cargo", "output", "debugConsole"];
/** The side panels, shown one at a time by the activity bar. */
export const SIDE = ["files", "git", "search", "dependencies", "dbExplorer", "routes", "debug"];
/** The editors' right column (jet-01): « Historique » (Git.png), « Agents » (Main.png), each alone in its group. */
export const RIGHT = ["history", "docker", "agentConversation", "agentSessions", "agentSettings"];

/** How a dock group looks, from its panels' kinds. `side`: jet-01's side column (side panels only, switched by the
 * activity bar) or a right-column panel alone (`historyOnly`: « Historique », « Agents »): no tab strip (the panel's own heading is its drag handle,
 * `PanelHeading`), and it keeps its width when the window resizes. `bottom`: keeps its height. Anything mixed is an
 * editor group: tabs. */
export function groupLook(kinds: (string | undefined)[]): { side: boolean; bottom: boolean; historyOnly: boolean } {
  const all = (types: string[]) => kinds.length > 0 && kinds.every((k) => types.includes(k ?? ""));
  const historyOnly = RIGHT.some((t) => all([t]));
  return { side: all(SIDE) || historyOnly, bottom: all(BOTTOM), historyOnly };
}

export interface Rect { x: number; y: number; w: number; h: number }
type Place = DropTarget;

/** Sashes leave a few pixels between neighbouring groups. */
const near = (a: number, b: number) => Math.abs(a - b) <= 8;
const overlap = (a0: number, a1: number, b0: number, b1: number) => Math.min(a1, b1) - Math.max(a0, b0);

/** Where a side panel sits, to bring it back there once the activity bar has closed it: its group when it shares it;
 * alone, the window edge its full-length column is on, else the side of the neighbour it shares the longest edge with. */
export function placeOf(group: { id: string; rect: Rect; panels: number }, dock: Rect, others: { id: string; rect: Rect }[]): Place | undefined {
  if (group.panels > 1) return { groupId: group.id, position: "center" };
  const r = group.rect;
  const [left, right, top, bottom] = [near(r.x, dock.x), near(r.x + r.w, dock.x + dock.w), near(r.y, dock.y), near(r.y + r.h, dock.y + dock.h)];
  if (top && bottom && left !== right) return { groupId: null, position: left ? "left" : "right" };
  if (left && right && top !== bottom) return { groupId: null, position: top ? "top" : "bottom" };
  let best: { len: number; place: Place } | undefined;
  for (const { id, rect: q } of others) {
    const vertical = overlap(r.y, r.y + r.h, q.y, q.y + q.h);
    const horizontal = overlap(r.x, r.x + r.w, q.x, q.x + q.w);
    const sides: [boolean, number, Place["position"]][] = [
      [near(q.x + q.w, r.x), vertical, "right"], // this group is right of `q`
      [near(r.x + r.w, q.x), vertical, "left"],
      [near(q.y + q.h, r.y), horizontal, "bottom"],
      [near(r.y + r.h, q.y), horizontal, "top"],
    ];
    for (const [touches, len, position] of sides) if (touches && len > 0 && (!best || len > best.len)) best = { len, place: { groupId: id, position } };
  }
  return best?.place;
}

/** Where the activity bar reopens a panel of kind `kind`: where it was (`last`, from `placeOf`) while that group still
 * exists; else a side panel goes to the side-only column (never into the editors' group because another side panel
 * was dropped there), else to the window's left. `null`: the panel's own default place. */
export function reopenAt(kind: string, last: Place | undefined, groups: { id: string; kinds: (string | undefined)[] }[]): Place | null {
  if (last && (last.groupId === null || groups.some((g) => g.id === last.groupId))) return last;
  if (!SIDE.includes(kind)) return null;
  const column = groups.find((g) => {
    const look = groupLook(g.kinds);
    return look.side && !look.historyOnly;
  });
  return column ? { groupId: column.id, position: "center" } : { groupId: null, position: "left" };
}
