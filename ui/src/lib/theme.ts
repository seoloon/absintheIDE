/** Theme preference shared by every window (localStorage + storage events): dark, light or system. */
export type ThemePref = "dark" | "light" | "system";
const KEY = "absinthe.theme";
const media = window.matchMedia("(prefers-color-scheme: light)");

export const themePref = (): ThemePref => (localStorage.getItem(KEY) as ThemePref | null) ?? "dark";

function apply() {
  const pref = themePref();
  const light = pref === "light" || (pref === "system" && media.matches);
  if (light) document.documentElement.dataset.theme = "light";
  else delete document.documentElement.dataset.theme;
}

export function setThemePref(p: ThemePref) {
  localStorage.setItem(KEY, p);
  apply();
  window.dispatchEvent(new Event("absinthe-theme"));
}

export function subscribeTheme(l: () => void): () => void {
  window.addEventListener("absinthe-theme", l);
  window.addEventListener("storage", l);
  return () => { window.removeEventListener("absinthe-theme", l); window.removeEventListener("storage", l); };
}

/** Call once at startup: applies the preference and follows changes from other windows and the OS. */
export function installTheme() {
  apply();
  window.addEventListener("storage", (e) => e.key === KEY && apply());
  media.addEventListener("change", apply);
}
