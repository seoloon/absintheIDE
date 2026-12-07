# Editor and projects

- Open a folder (`Ctrl+O`) or a single file with *Ouvrir avec Absinthe* in the file manager: it opens in the project
  that holds it, or its folder becomes the project.
- Every panel can be moved, split or pulled out into its own window; each project keeps its layout.
- `Ctrl+K` searches files, commands, symbols, tasks and projects. `Ctrl+P` goes to a file, `Ctrl+G` to a line.
- `Ctrl+Shift+F` searches and replaces across the project, with a preview before anything changes.
- Completion, hover, definition, rename, quick fixes and formatting come from the language servers shipped with the
  app; *Settings › Modules* updates them, and *Problems* (`Ctrl+Shift+M`) lists what they report.

## Restricted mode

A project you have not trusted opens restricted: no language server, task, build script, Git hook or plugin program
from it runs until you choose *Faire confiance*.
