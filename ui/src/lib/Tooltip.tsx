import { cloneElement, useEffect, useId, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from "react";
import { createPortal } from "react-dom";

// shortcut: local copy of cscl-ui v2.1.0 Tooltip plus a "right" side, flip and clamp to the viewport, and no
// native tooltip on the trigger (cscl-ui IconButton sets `title` from its aria-label, which showed twice).
// Upgrade when cscl-ui Tooltip handles collisions (follow-up PR in cscl-ui), then import it again.

const GAP = 6;
const MARGIN = 4;

export interface TooltipProps {
  label: ReactNode;
  shortcut?: ReactNode;
  side?: "top" | "bottom" | "right";
  delay?: number;
  /** One focusable element: the trigger. */
  children: ReactElement<Record<string, unknown>>;
}

export function Tooltip({ label, shortcut, side = "top", delay = 300, children }: TooltipProps) {
  const id = useId();
  const [rect, setRect] = useState<DOMRect | null>(null);
  const [pending, setPending] = useState<HTMLElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const tip = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!pending) return;
    const timer = window.setTimeout(() => setRect(pending.getBoundingClientRect()), delay);
    return () => window.clearTimeout(timer);
  }, [pending, delay]);

  // Measured before paint: placed on its side, flipped when there is no room, then kept inside the window.
  useLayoutEffect(() => {
    if (!rect || !tip.current) return setPos(null);
    const { width: w, height: h } = tip.current.getBoundingClientRect();
    const [vw, vh] = [window.innerWidth, window.innerHeight];
    let left: number;
    let top: number;
    if (side === "right") {
      left = rect.right + GAP + w > vw - MARGIN ? rect.left - GAP - w : rect.right + GAP;
      top = rect.top + rect.height / 2 - h / 2;
    } else {
      left = rect.left + rect.width / 2 - w / 2;
      const above = rect.top - GAP - h;
      const below = rect.bottom + GAP;
      top = side === "top" ? (above < MARGIN ? below : above) : below + h > vh - MARGIN ? above : below;
    }
    const clamp = (v: number, max: number) => Math.min(Math.max(v, MARGIN), Math.max(MARGIN, max));
    setPos({ left: clamp(left, vw - w - MARGIN), top: clamp(top, vh - h - MARGIN) });
  }, [rect, side]);

  const show = (target: HTMLElement) => (delay <= 0 ? setRect(target.getBoundingClientRect()) : setPending(target));
  const hide = () => {
    setPending(null);
    setRect(null);
  };
  const props = children.props as { onKeyDown?: (e: React.KeyboardEvent) => void };
  const trigger = cloneElement(children, {
    title: "",
    "aria-describedby": rect ? id : undefined,
    onMouseEnter: (e: React.MouseEvent<HTMLElement>) => show(e.currentTarget),
    onMouseLeave: hide,
    onFocus: (e: React.FocusEvent<HTMLElement>) => show(e.currentTarget),
    onBlur: hide,
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key === "Escape") hide();
      props.onKeyDown?.(e);
    },
  });
  return (
    <>
      {trigger}
      {rect &&
        createPortal(
          <div
            ref={tip}
            id={id}
            role="tooltip"
            className="pointer-events-none fixed z-50 whitespace-nowrap rounded-md border border-border bg-surface-raised px-2 py-1 text-xs text-text shadow-float"
            style={{ left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? "visible" : "hidden" }}
          >
            {label}
            {shortcut && <span className="ml-2 text-text-muted">{shortcut}</span>}
          </div>,
          document.body,
        )}
    </>
  );
}
