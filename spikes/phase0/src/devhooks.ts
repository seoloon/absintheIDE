// Dev-only helpers for the CDP test driver (never in release builds).
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

export function installDevHooks() {
  if (!import.meta.env.DEV) return;
  const tabs = () => [...document.querySelectorAll(".dv-tab")].map((e) => e.textContent ?? "");
  const tabCenter = (text: string) => {
    const el = [...document.querySelectorAll(".dv-tab")].find((e) => e.textContent?.includes(text));
    const r = el?.getBoundingClientRect();
    return r ? [r.x + r.width / 2, r.y + r.height / 2] : null;
  };
  Object.assign(window, { __spike: { invoke, tabs, tabCenter, close: () => getCurrentWindow().close() } });
}
