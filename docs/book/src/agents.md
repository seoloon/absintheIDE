# AI agents

Absinthe runs the coding agents you already use: Claude Code, Codex, OpenCode and Gemini CLI. It has no AI service of its
own; each agent uses your account with its provider.

## Installing an agent

*Settings › Agents* shows which agents are installed and signed in. *Install*, *Sign in* and *Update* type the command in a
terminal you can see, after you have read it.

## A session

Open the Agents panel (`Ctrl+Shift+A`) and choose *New session*, or press `Ctrl+Shift+K` to ask a question straight away.
Several sessions can work at the same time, each in its own tab or window.

**Every session works in a copy of your project**: a Git worktree on its own branch, or a full copy of the folder when the
project is not in a Git repository. Your files do not change while the agent works. `.env` files and files ignored by Git
stay out of the copy.

## Reviewing the changes

The conversation lists the files the agent changed. *Accept* brings a whole file into your project, *Reject* leaves it
in the copy. If you changed the same file meanwhile, Absinthe shows the two versions instead of overwriting yours.

*View diff* shows your file next to what the agent still proposes for it, one hunk at a time. For the hunk under the
cursor, *Accept hunk* puts the agent's text in your file and *Reject hunk* hides it until the agent changes it again;
both are also in the right-click menu. A hunk you changed too is marked as a conflict: *Keep mine* rejects it, *Take the
agent's* shows what it will replace and asks first. An accepted hunk is an edit of your file, not written until you
save; *Undo accept* takes it back as long as that hunk has not changed since. *Accept all* (every hunk but the conflicts) and *Reject
all* act on the whole file, from the header when the diff is wide enough, and from the right-click menu.

## What an agent may do

When an agent wants to run a command, reach the network or leave its copy, it asks you. *Allow once* answers this request;
*Always for this project* writes a rule. You can edit the rules, and choose how much the agent may do on its own (*Ask
before writing*, *Accept edits*, *Plan only*), in the settings of the session, at the right of the Agents layout.

A repository can contain settings for an agent: commands, servers, permissions. Absinthe shows them to you and waits for
your approval before any session uses them, and asks again when they change.

## MCP servers

*Settings › MCP servers* lists the tools given to the agents when a session starts. Add one by hand or import those of
Claude Code and Codex. A secret goes to your system's keychain, never to the file.

## Limits

Sessions are not available yet on a project opened over SSH. Run the agent in a remote terminal instead.
