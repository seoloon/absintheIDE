import type { ITheme } from "@xterm/xterm";

/** xterm needs concrete colours: read the cscl-ui / --absinthe-* variables currently in effect (design jet-01). */
export function xtermTheme(): ITheme {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string) => css.getPropertyValue(name).trim();
  return {
    background: v("--color-surface"), foreground: v("--color-text"), cursor: v("--color-accent"), cursorAccent: v("--color-surface"),
    selectionBackground: v("--color-accent-muted"),
    black: v("--color-surface-raised"), brightBlack: v("--absinthe-syntax-comment"),
    red: v("--color-danger"), brightRed: v("--color-danger"),
    green: v("--absinthe-syntax-string"), brightGreen: v("--color-accent"),
    yellow: v("--absinthe-syntax-function"), brightYellow: v("--absinthe-syntax-function"),
    blue: v("--absinthe-syntax-type"), brightBlue: v("--absinthe-syntax-type"),
    magenta: v("--absinthe-syntax-keyword"), brightMagenta: v("--absinthe-syntax-macro"),
    cyan: v("--absinthe-syntax-type"), brightCyan: v("--absinthe-syntax-type"),
    white: v("--color-text-muted"), brightWhite: v("--color-text"),
  };
}
