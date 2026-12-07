import { BINDINGS, comboLabel } from "../workbench/keymap.ts";

/** `docs/book/src/shortcuts.md`, written from the bindings (checked by a test). */
const code = (text: string) => (text.includes("`") ? `\`\` ${text} \`\`` : `\`${text}\``);

export function shortcutsPage(): string {
  const rows = (editor: boolean) => BINDINGS.filter((b) => !!b.scope === editor)
    .map((b) => `| ${b.label} | ${code(comboLabel(b, false))} | ${code(comboLabel(b, true))} |`).join("\n");
  const table = (title: string, editor: boolean) => `## ${title}\n\n| Action | Windows | macOS |\n|---|---|---|\n${rows(editor)}\n`;
  return `# Keyboard shortcuts\n\nThe names are those of the interface in English. Change them in *Settings › Shortcuts* or \`keybindings.json\`.\n\n${table("Everywhere", false)}\n${table("In the editor, terminal or SQL console", true)}`;
}
