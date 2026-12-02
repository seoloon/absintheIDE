import { invoke } from "@tauri-apps/api/core";

/** Longest interval between two animation frames since the last report: a UI freeze shows up as a long gap.
 * Used instead of PerformanceObserver("longtask"), which WebKit (macOS) does not support. */
let maxGap = 0;
let last = performance.now();
function loop(now: number) {
  maxGap = Math.max(maxGap, now - last);
  last = now;
  requestAnimationFrame(loop);
}
requestAnimationFrame(loop);

export async function reportFrameGap(): Promise<number> {
  const value = maxGap;
  maxGap = 0;
  await invoke("report_metric", { name: "max_frame_gap_ms", value });
  return value;
}
