/** Longest interval between two animation frames since the last reset: a UI freeze shows up as a long gap.
 * Used instead of PerformanceObserver("longtask"), which WebKit (macOS) does not support (ADR 0006). */
let gap = 0;
let last = performance.now();
let running = false;

function loop(now: number) {
  gap = Math.max(gap, now - last);
  last = now;
  requestAnimationFrame(loop);
}

export function maxFrameGap(): number {
  if (!running) {
    running = true;
    last = performance.now();
    requestAnimationFrame(loop);
  }
  return gap;
}

export function resetFrameGap() {
  gap = 0;
  last = performance.now();
}
