# Git, tasks and debugging

## Git

The Git panel (`Ctrl+Shift+G`) stages by file, block or line, commits (`Ctrl+Enter`), shows diffs side by side and
resolves conflicts. History with its graph is on `Ctrl+Shift+H`. Branches, remotes, worktrees and pull requests are in
the same panels.

## Tasks and debugging

Absinthe detects the project (Cargo, npm, pnpm…) and offers its tasks. `Maj+F10` runs the chosen one, `Ctrl+F2`
stops it. Click in the margin (or `F9`) to set a breakpoint, `F5` to debug Node.js or native code. Native debugging
needs the *codelldb* module (*Settings › Modules*).

## Terminal

`` Ctrl+` `` (the key left of `1`) opens a terminal in the project folder, with command markers and suggestions as you
type.
