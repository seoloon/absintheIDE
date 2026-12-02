import type { ITheme } from "@xterm/xterm";

/** xterm needs concrete colours: read the cscl-ui variables currently in effect. */
export function xtermTheme(): ITheme {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string) => css.getPropertyValue(name).trim();
  return {
    background: v("--color-surface"), foreground: v("--color-text"), cursor: v("--color-accent"),
    selectionBackground: v("--color-accent-muted"),
    red: v("--color-swatch-red"), green: v("--color-swatch-emerald"), yellow: v("--color-swatch-amber"),
    blue: v("--color-swatch-blue"), magenta: v("--color-swatch-purple"), cyan: v("--color-swatch-cyan"),
  };
}
