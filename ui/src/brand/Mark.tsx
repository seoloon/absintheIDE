import { useId } from "react";

/** The Absinthe sign (absinthe spoon seen from above), from docs/design/jet-01/assets/logo/mark-currentcolor.svg.
 * Strokes use `currentColor`, the drop uses the accent. */
export function Mark({ size = 24, className }: { size?: number; className?: string }) {
  const mask = useId();
  return (
    <svg viewBox="0 0 64 64" width={size} height={size} className={className} role="img" aria-label="Absinthe">
      <defs>
        <mask id={mask} maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
          <rect width="64" height="64" fill="#fff" />
          <path d="M44.6 7h3.6l-2.6 10.6H42Z" fill="#000" />
        </mask>
      </defs>
      <rect x="6" y="11" width="52" height="28" rx="14" fill="none" stroke="currentColor" strokeWidth="4" mask={`url(#${mask})`} />
      <path d="M21.5 31.5 24.5 18.5M30.5 31.5 33.5 18.5M39.5 31.5 42.5 18.5" fill="none" stroke="currentColor" strokeWidth="4" strokeLinecap="round" />
      <path d="M32 42.5c-3.4 4.4-6.2 7.6-6.2 10.6a6.2 6.2 0 0 0 12.4 0c0-3-2.8-6.2-6.2-10.6Z" fill="var(--color-accent)" />
    </svg>
  );
}
