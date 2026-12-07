import { invoke } from "@tauri-apps/api/core";

/** Writes an error of the interface to the IDE's log (the core keeps 20 a minute at most). */
export function reportError(error: unknown) {
  const e = error instanceof Error ? error : null;
  void invoke("log_frontend", { message: String(e?.message ?? error), stack: e?.stack ?? null }).catch(() => {});
}

export function installErrorReporting() {
  window.addEventListener("error", (e) => reportError(e.error ?? e.message));
  window.addEventListener("unhandledrejection", (e) => reportError(e.reason));
}
