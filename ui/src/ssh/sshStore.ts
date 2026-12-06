// The SSH hosts connected now and how their links are doing: read once, then kept by the core's `sshStatus` events.
import { useEffect, useState } from "react";
import { core, onCore, type SshHost } from "../lib/core";

export function useSshHosts(windowLabel: string): SshHost[] {
  const [hosts, setHosts] = useState<SshHost[]>([]);
  useEffect(() => {
    const load = () => void core.sshStatus().then(setHosts, () => {});
    load();
    const off = onCore(windowLabel, (e) => { if (e.type === "sshStatus") load(); });
    return () => void off.then((f) => f());
  }, [windowLabel]);
  return hosts;
}

/** `ssh://alias/path` → `alias`; `null` for a local path. */
export const sshAlias = (path: string): string | null => /^ssh:\/\/([^/]+)/.exec(path)?.[1] ?? null;
