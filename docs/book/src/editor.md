# Editor and search

## Opening files

Open a file from the Explorer, with `Ctrl+P`, or from your system's file manager with *Open with Absinthe*: the file opens
in the project that holds it, or its folder becomes the project.

In the Explorer, right-click to create, rename or move to the trash, copy a path or open a terminal there.

There is nothing to save: a file is written shortly after you stop typing. `Ctrl+S` still writes it at once. If a file
changes on disk before your changes are written, the editor says so, stops writing it and lets you choose: reload it, or
keep your version.

## Several cursors

`Alt`+click (`⌥`+click) adds a cursor, and `Ctrl+Alt+↑` / `↓` (`⌘⌥↑` / `↓`) adds one on the line above or below.
`Alt+Shift`+drag selects a block. What you type goes to every cursor.

## Help while you type

Completion, documentation on hover, *Go to definition* (`F12`), *Find references* (`Shift+F12`), *Rename symbol* (`F2`),
*Show fixes* (`Alt+Enter`), *Format document* (`Shift+Alt+F`) and inlay hints come from language servers that ship with
Absinthe. There is nothing to install for:

- Rust (rust-analyzer), with `Cargo.toml` and other TOML files;
- TypeScript and JavaScript, with ESLint and Tailwind CSS when the project uses them;
- HTML, CSS, SCSS and JSON;
- Slint.

About two hundred other languages are coloured without a server. You can add a server for them: see *Configuration
files*, or install a plugin, which can also bring a grammar, snippets, a file icon, indentation and a debugger for a
language (*Plugin development guide*).

*Settings › General › Editor* turns inlay hints on or off and chooses the languages formatted on `Ctrl+S` (`⌘S`);
automatic saves leave your text as you typed it. *Format document* formats on demand. Both use the project's Prettier
when the project is trusted and has a Prettier configuration, else the file's language server.

## Problems

*Problems* (`Ctrl+Shift+M`) lists the errors and warnings of the project. Right-click one to copy it, see its fixes, or
give it to an agent.

If a language server seems stuck, click its state in the status bar to restart it or read its output.

## Searching the project

`Ctrl+Shift+F` searches every file of the project, the text you have not saved included. Match case (`Alt+C`), whole word
(`Alt+W`) and regular expressions (`Alt+R`) are beside the field; two more fields keep or leave out files
(`*.ts, src/**`). Files ignored by Git are left out unless you ask for them.

*Replace all…* always shows a preview first: untick what you want to leave alone, then confirm. Files that changed since
the search are left aside, never overwritten.

In a single file, `Ctrl+F` finds and replaces.

## Previews

`Ctrl+Shift+V` opens the preview of a Markdown or SVG file beside it; it follows what you type, unsaved changes included. On a `.slint` file it opens the
Slint preview window.

A picture opens in a viewer instead of the editor: PNG, JPEG, GIF, WebP, BMP, ICO, ICNS and the other common formats, shown
at its own size or smaller to fit. An SVG file also opens as a picture, filling the tab; *Open as text* replaces it with the editor. A video shows its size and *Open with the default app*: it
plays in your system's player. The same button is on pictures.
