import { ViewPlugin } from "@codemirror/view";
import { percentile } from "../lib/stats";

/** Keystroke → painted latency: keydown timestamp until the frame after the one that applied the change
 * (double requestAnimationFrame: the first callback runs before paint). */
export function latencyProbe(samples: number[]) {
  return ViewPlugin.define((view) => {
    let pending: number | null = null;
    const onKey = (e: KeyboardEvent) => { pending = e.timeStamp; };
    view.dom.addEventListener("keydown", onKey, true);
    return {
      update(u) {
        if (!u.docChanged || pending === null) return;
        const t0 = pending;
        pending = null;
        requestAnimationFrame(() => requestAnimationFrame(() => samples.push(performance.now() - t0)));
      },
      destroy() { view.dom.removeEventListener("keydown", onKey, true); },
    };
  });
}

export const summarize = (xs: number[]) => ({ n: xs.length, p50: percentile(xs, 0.5), p95: percentile(xs, 0.95) });
