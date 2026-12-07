// The UI's side of `locales/*.json` (the core's is `crates/i18n`). A new language: its file, and a line in `CATALOGS`
// and `LANGUAGES`. A language change reloads the windows, so `tr` may be called anywhere, module constants included.
import en from "../../../locales/en.json" with { type: "json" };
import fr from "../../../locales/fr.json" with { type: "json" };

export type Key = keyof typeof fr;
// `satisfies`: a message missing from a language does not compile.
const CATALOGS = { fr, en } satisfies Record<string, Record<Key, string>>;
export type Language = keyof typeof CATALOGS;
/** Each in its own words. */
export const LANGUAGES: { id: Language; label: string }[] = [{ id: "en", label: "English" }, { id: "fr", label: "Français" }];

const inApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** The `language` setting: a language's id, anything else follows the system (English when it has no catalog). */
function resolve(setting: string): Language {
  const system = navigator.language.split("-")[0];
  return setting in CATALOGS ? (setting as Language) : system in CATALOGS ? (system as Language) : "en";
}

// Kept from the last run: the settings arrive after the modules are read. French outside the app (the tests).
export const language: Language = inApp ? resolve(window.localStorage.getItem("language") ?? "system") : ((globalThis as { process?: { env: Record<string, Language | undefined> } }).process?.env.ABSINTHE_LANG ?? "fr");
if (inApp) document.documentElement.lang = language;

/** The settings say `setting`: the window is loaded again if it shows another language. */
export function followLanguage(setting: string) {
  if (!inApp) return;
  window.localStorage.setItem("language", setting);
  if (resolve(setting) !== language) window.location.reload();
}

export function tr(key: Key, args?: Record<string, unknown>): string {
  const message: string = CATALOGS[language][key] ?? key;
  return args ? message.replace(/\{(\w+)\}/g, (hole, name) => (name in args ? String(args[name]) : hole)) : message;
}

const rules = new Intl.PluralRules(language);
/** `<key>_one` or `<key>_other` after `count`, which both may show as `{count}`. */
export function trn(key: string, count: number, args?: Record<string, unknown>): string {
  return tr(`${key}_${rules.select(count) === "one" ? "one" : "other"}` as Key, { count, ...args });
}
