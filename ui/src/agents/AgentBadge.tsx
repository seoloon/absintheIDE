import { agentBadge, agentName } from "./agentsStore";

/** An agent's two letters (CC, CX, OC, GE: `agents.toml`'s `badge`), as the sessions show them (jet-01 Agents). */
export function AgentBadge({ agent }: { agent: string }) {
  return (
    <span title={agentName(agent)} className="inline-flex h-[18px] min-w-[22px] shrink-0 items-center justify-center rounded-[5px] border border-border bg-surface-raised px-1 font-mono text-[9.5px] font-semibold text-text-muted">
      {agentBadge(agent)}
    </span>
  );
}
