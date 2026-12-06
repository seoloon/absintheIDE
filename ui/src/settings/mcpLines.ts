/** A value of a server: plain text, or a reference to the credential store (the files never hold a secret). */
export type Value = string | { secret: string };

export const KEPT = "(trousseau)";
const SECRET = "secret:";

/** The lines of a form field: `NOM=valeur`; `NOM=secret:valeur` stores the value in the credential store; an existing
 * reference reads `NOM=(trousseau)` and is kept as it is. */
export const toLines = (m: Record<string, Value> | undefined) => Object.entries(m ?? {}).map(([k, v]) => `${k}=${typeof v === "string" ? v : KEPT}`).join("\n");

/** The map the lines give, and the secrets to store (`credential name` → value). Pure: given the references kept. */
export function fromLines(text: string, scope: string, server: string, old: Record<string, Value> | undefined): { map: Record<string, Value>; secrets: Record<string, string> } {
  const map: Record<string, Value> = {};
  const secrets: Record<string, string> = {};
  for (const raw of text.split("\n")) {
    const at = raw.indexOf("=");
    if (at <= 0) continue;
    const key = raw.slice(0, at).trim();
    const value = raw.slice(at + 1).trim();
    const kept = old?.[key];
    if (value === KEPT) {
      // The placeholder stands for an existing reference; without one the line means nothing.
      if (kept && typeof kept !== "string") map[key] = kept;
    } else if (value.startsWith(SECRET)) {
      // An empty secret would overwrite the real one: the line is ignored.
      if (value.length === SECRET.length) continue;
      const name = `mcp:${scope}:${server}:${key}`;
      secrets[name] = value.slice(SECRET.length);
      map[key] = { secret: name };
    } else map[key] = value;
  }
  return { map, secrets };
}

