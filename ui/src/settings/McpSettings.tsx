import { createElement, useCallback, useEffect, useState } from "react";
import { AppModal } from "../lib/AppModal";
import { invoke } from "@tauri-apps/api/core";
import { Download, KeyRound, Pencil, Plus, Trash2 } from "lucide-react";
import { Button, DropdownMenu, InlineBanner, TextField, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Segmented } from "../lib/Segmented";
import { useFail } from "../lib/clipboard";

interface Server {
  name: string;
  command?: string;
  args?: string[];
  env?: Record<string, Value>;
  url?: string;
  headers?: Record<string, Value>;
}
interface List { servers: Server[]; unconfirmed: boolean }

import { fromLines, toLines, type Value } from "./mcpLines";
import { tr, trn } from "../lib/i18n.ts";

const field = "w-full rounded-md border border-border bg-surface px-2 py-1.5 font-mono text-[12px] text-text";

function ServerForm({ initial, scope, onSave, onClose }: { initial: Server | null; scope: string; onSave: (s: Server, secrets: Record<string, string>) => void; onClose: () => void }) {
  const [http, setHttp] = useState(initial?.url !== undefined);
  const [name, setName] = useState(initial?.name ?? "");
  const [command, setCommand] = useState(initial?.command ?? "");
  const [args, setArgs] = useState((initial?.args ?? []).join(" "));
  const [url, setUrl] = useState(initial?.url ?? "");
  const [vars, setVars] = useState(toLines(http ? initial?.headers : initial?.env));
  const valid = name.trim() !== "" && (http ? url.trim() !== "" : command.trim() !== "");
  const save = () => {
    const { map, secrets } = fromLines(vars, scope, name.trim(), http ? initial?.headers : initial?.env);
    // shortcut: arguments split on spaces (no quoting), enough for `npx -y package`; a path with a space goes in `command`.
    onSave(http ? { name: name.trim(), url: url.trim(), headers: map } : { name: name.trim(), command: command.trim(), args: args.split(" ").filter(Boolean), env: map }, secrets);
  };
  return (
    <AppModal onClose={onClose} labelledBy="mcp-form-title">
      <form className="flex w-[480px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (valid) save(); }}>
        <h1 id="mcp-form-title" className="text-base font-semibold">{initial ? tr("mcpSettings.edit_server") : tr("mcpSettings.new_mcp_server")}</h1>
        <Segmented ariaLabel="Type" value={http ? "http" : "stdio"} onChange={(v) => setHttp(v === "http")} options={[{ value: "stdio", label: tr("mcpSettings.command") }, { value: "http", label: "HTTP" }]} />
        <TextField aria-label={tr("mcpSettings.name")} placeholder={tr("mcpSettings.name")} value={name} onChange={(e) => setName(e.target.value)} disabled={!!initial} />
        {http
          ? <TextField aria-label={tr("mcpSettings.address")} placeholder="https://…" value={url} onChange={(e) => setUrl(e.target.value)} />
          : <>
              <TextField aria-label={tr("mcpSettings.command")} placeholder={tr("mcpSettings.command_npx_uvx")} value={command} onChange={(e) => setCommand(e.target.value)} />
              <TextField aria-label="Arguments" placeholder={tr("mcpSettings.arguments_separated_by_spaces")} value={args} onChange={(e) => setArgs(e.target.value)} />
            </>}
        <label className="flex flex-col gap-1 text-[12px] text-text-muted">
          {http ? tr("mcpSettings.headers") : tr("mcpSettings.environment_variables")}{tr("mcpSettings.one_per_line_name_value")}
          <textarea aria-label={http ? tr("mcpSettings.headers") : tr("mcpSettings.environment_variables")} className={field} rows={4} value={vars} onChange={(e) => setVars(e.target.value)} />
        </label>
        <div className="flex justify-end gap-2">
          <Button type="button" variant="secondary" onClick={onClose}>{tr("mcpSettings.cancel")}</Button>
          <Button type="submit" disabled={!valid}>{tr("mcpSettings.save")}</Button>
        </div>
      </form>
    </AppModal>
  );
}

/** « Réglages › MCP »: the servers every session gets (the user's), and the project's (a repository file, used once
 * confirmed with the project's other agent files). */
/** `workspaceId` null (the home): the user's list only. */
export function McpSettings({ workspaceId }: { workspaceId: number | null }) {
  const dialogs = useDialogs();
  const fail = useFail();
  const [scope, setScope] = useState<"user" | "project">("user");
  const [list, setList] = useState<List | null>(null);
  const [editing, setEditing] = useState<{ server: Server | null } | null>(null);
  const ws = scope === "project" ? workspaceId : null;
  const read = useCallback(() => invoke<List>("mcp_list", { workspace: ws }).then(setList, (e) => void fail(String((e as { message?: string })?.message ?? e))), [ws, fail]);
  useEffect(() => void read(), [read]);

  const write = async (servers: Server[], secrets: Record<string, string> = {}) => {
    await invoke("mcp_set", { workspace: ws, servers, secrets }).catch((e) => void fail(String((e as { message?: string })?.message ?? e)));
    await read();
  };
  const remove = async (s: Server) => {
    const ok = await dialogs.confirm({ title: tr("mcpSettings.remove_server", { name: s.name }), body: tr("mcpSettings.sessions_started_afterwards_will_no"), confirmLabel: tr("mcpSettings.remove"), destructive: true });
    if (ok === true) await write((list?.servers ?? []).filter((x) => x.name !== s.name));
  };
  const importFrom = async (from: "claude" | "codex") => {
    const found = await invoke<Server[]>("mcp_import", { workspace: workspaceId, from }).catch((e) => { void fail(String((e as { message?: string })?.message ?? e)); return [] as Server[]; });
    const fresh = found.filter((s) => !(list?.servers ?? []).some((x) => x.name === s.name));
    if (!fresh.length) return void (found.length && dialogs.confirm({ title: tr("mcpSettings.nothing_to_import"), body: tr("mcpSettings.these_servers_are_already_in"), confirmLabel: tr("mcpSettings.close"), destructive: false }));
    // An imported server is a program the agents will start: its exact command is read first.
    const ok = await dialogs.confirm({
      title: trn("mcpSettings.import_servers", fresh.length),
      body: createElement("div", { className: "flex flex-col gap-1.5 text-[12.5px]" },
        createElement("p", null, tr("mcpSettings.agents_will_run_these_commands")),
        ...fresh.map((s) => createElement("pre", { key: s.name, className: "overflow-x-auto rounded-md border border-border bg-surface-raised px-2 py-1.5 font-mono text-[11.5px]" },
          `${s.name} : ${s.url ?? `${s.command} ${(s.args ?? []).join(" ")}`}`,
          ...(Object.keys({ ...s.env, ...s.headers }).length ? [tr("mcpSettings.variables", { names: Object.keys({ ...s.env, ...s.headers }).join(", ") })] : [])))),
      confirmLabel: tr("mcpSettings.import"),
      destructive: false,
    });
    if (ok !== true) return;
    await write([...(list?.servers ?? []), ...fresh]);
  };
  const importItems: MenuEntry[] = [
    ...(workspaceId !== null ? [{ type: "item" as const, key: "claude", label: tr("mcpSettings.claude_code_project_mcp_json"), onSelect: () => void importFrom("claude") }] : []),
    { type: "item", key: "codex", label: "Codex (~/.codex/config.toml)", onSelect: () => void importFrom("codex") },
  ];
  const button = "inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-md border border-border bg-surface-raised px-2.5 text-[12px] font-medium text-text hover:bg-surface-hover";
  const secrets = (s: Server) => Object.values({ ...s.env, ...s.headers }).filter((v) => typeof v !== "string").length;

  return (
    <div className="flex flex-col gap-3">
      <p className="text-[12.5px] text-text-muted">{tr("mcpSettings.the_mcp_servers_given_to")}</p>
      <div className="flex items-center gap-2">
        {workspaceId !== null && <Segmented ariaLabel={tr("mcpSettings.list")} value={scope} onChange={setScope} options={[{ value: "user", label: tr("mcpSettings.mine") }, { value: "project", label: tr("mcpSettings.this_project") }]} />}
        <span className="flex-1" />
        <DropdownMenu items={importItems} trigger={(open) => <button type="button" className={button} onClick={open}><Download size={14} strokeWidth={1.75} />{tr("mcpSettings.import_from")}</button>} />
        <button type="button" className={button} onClick={() => setEditing({ server: null })}><Plus size={14} strokeWidth={1.75} />{tr("mcpSettings.add")}</button>
      </div>
      {scope === "project" && list?.unconfirmed && (
        <InlineBanner variant="warning" message={tr("mcpSettings.this_repository_file_is_not")} />
      )}
      {list?.servers.length === 0 && <p className="text-[12.5px] text-text-muted">{tr("mcpSettings.no_server")}</p>}
      {list?.servers.map((s) => (
        <div key={s.name} className="flex items-center gap-2 rounded-[10px] border border-border bg-surface-raised px-3 py-2">
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="font-medium">{s.name}</span>
            <span className="truncate font-mono text-[11.5px] text-text-muted">{s.url ?? `${s.command} ${(s.args ?? []).join(" ")}`}</span>
          </div>
          {secrets(s) > 0 && <span className="inline-flex items-center gap-1 text-[11.5px] text-text-muted" title={tr("mcpSettings.values_kept_in_the_keychain")}><KeyRound size={13} strokeWidth={1.75} />{secrets(s)}</span>}
          <button type="button" className={button} aria-label={tr("mcpSettings.edit", { name: s.name })} onClick={() => setEditing({ server: s })}><Pencil size={14} strokeWidth={1.75} /></button>
          <button type="button" className={button} aria-label={tr("mcpSettings.remove_2", { name: s.name })} onClick={() => void remove(s)}><Trash2 size={14} strokeWidth={1.75} /></button>
        </div>
      ))}
      {editing && (
        <ServerForm
          initial={editing.server} scope={scope} onClose={() => setEditing(null)}
          onSave={(server, secretValues) => {
            setEditing(null);
            const others = (list?.servers ?? []).filter((x) => x.name !== server.name);
            void write([...others, server], secretValues);
          }}
        />
      )}
    </div>
  );
}
