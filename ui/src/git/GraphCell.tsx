import { memo } from "react";
import type { GraphRow } from "../lib/core";
import { edgePath, laneColor, laneX, LANE, ROW } from "./history";

/** One row of the history graph (jet-01 Git): the lines reaching this row from the one above (`row.edges`), the lines
 * leaving it toward the next (`next.edges`), and the commit's dot, filled for HEAD. One SVG per row. */
export const GraphCell = memo(function GraphCell({ row, next, lanes, head }: { row: GraphRow; next: GraphRow | undefined; lanes: number; head: boolean }) {
  const width = Math.max(32, lanes * LANE + 4);
  const [x, color] = [laneX(row.lane), laneColor(row.color)];
  return (
    <svg width={width} height={ROW} viewBox={`0 0 ${width} ${ROW}`} aria-hidden="true" className="-my-1.5 shrink-0 overflow-hidden">
      {row.edges.map((e, i) => <path key={`a${i}`} d={edgePath(e.fromLane, e.toLane, e.kind, -ROW / 2)} stroke={laneColor(e.color)} strokeWidth={2} fill="none" />)}
      {next?.edges.map((e, i) => <path key={`b${i}`} d={edgePath(e.fromLane, e.toLane, e.kind, ROW / 2)} stroke={laneColor(e.color)} strokeWidth={2} fill="none" />)}
      {head
        ? <circle cx={x} cy={ROW / 2} r={5} fill={color} />
        : <circle cx={x} cy={ROW / 2} r={4.5} fill="var(--color-surface)" stroke={color} strokeWidth={2} />}
    </svg>
  );
});
