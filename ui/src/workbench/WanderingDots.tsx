import { useEffect, useRef } from "react";
import { Backdrop } from "@coresys/cscl-ui";

/** The home's dotted background, its light spot travelling to a random place every few seconds (the library's own
 * `wander` loops through three fixed points). Still under `prefers-reduced-motion`. */
export function WanderingDots() {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const spot = root.current?.querySelector<HTMLElement>(".ambient-spotlight");
    if (!spot || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let from = "15% 25%";
    let timer = 0;
    let anim: Animation | undefined;
    const go = () => {
      const to = `${Math.round(Math.random() * 100)}% ${Math.round(Math.random() * 100)}%`;
      const ms = 3500 + Math.random() * 4000;
      anim?.commitStyles();
      anim?.cancel();
      anim = spot.animate({ maskPosition: [from, to], webkitMaskPosition: [from, to] } as unknown as Keyframe[], { duration: ms, easing: "cubic-bezier(0.65, 0, 0.35, 1)", fill: "forwards" });
      from = to;
      timer = window.setTimeout(go, ms + Math.random() * 1500);
    };
    go();
    return () => { window.clearTimeout(timer); anim?.cancel(); };
  }, []);
  return <div ref={root} aria-hidden className="pointer-events-none absolute inset-0 -z-10"><Backdrop variant="dots" tone="neutral" fade="none" animated={false} /></div>;
}
