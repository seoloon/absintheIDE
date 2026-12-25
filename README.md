<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/logo-light.svg">
    <img alt="Absinthe" src="docs/assets/logo-dark.svg" width="420">
  </picture>
</p>

<p align="center">
  <strong>A fast, calm, modern IDE, built in Rust, with AI agents that work next to you instead of over you.</strong>
</p>

<p align="center">
  <img alt="Absinthe showing a Rust project" src="docs/assets/preview.png" width="900">
</p>

> **Early alpha.** Absinthe is usable every day on Windows and is changing fast. macOS builds are not fully validated yet. Expect rough edges, and tell us about them.

## Why Absinthe

Most IDEs make you choose: the polish of a JetBrains IDE, the openness of VS Code, or the speed of Zed. Absinthe aims to bring the best of the three together in one small, quick app, with a design that stays out of your way.

## What you get

**A real code editor.** Native and drawn by your graphics card, so it stays quick on files of 100,000 lines. Several cursors and block selection. And an interface you can rearrange: every panel can be moved, split, or pulled out into its own window.

**Code intelligence out of the box.** Completion, hover, go to definition, rename, quick fixes, inlay hints and formatting through language servers that ship with the app: Rust (rust-analyzer), TypeScript and JavaScript, Next.js, Tailwind CSS, ESLint, Prettier and Slint. Nothing to install first.

**Git you can see.** Stage block by block, resolve merge conflicts in the editor, review diffs side by side, browse a history graph, manage branches, remotes and worktrees, and follow your pull requests, all without leaving the window.

**Run, debug, repeat.** Absinthe detects your project (Cargo, npm, pnpm…) and offers its tasks in one click. Set breakpoints and debug Node.js and native code.

**A terminal that understands you.** Integrated terminals with command markers, suggestions as you type, and a shell that opens in the right folder.

**Find anything.** One palette for files, commands, symbols, tasks and projects. Project-wide search and replace with a preview before anything changes.

**AI agents, on your terms.** Run Claude Code, Codex, OpenCode or Gemini CLI side by side, each in its own isolated copy of your project. Compare what an agent proposes with your files, accept or reject each change, and keep full control of what it is allowed to do. Your files are never touched until you say so.

**Containers, databases, remote hosts.** A Docker panel, a database explorer with SQL and Redis consoles, and projects opened over SSH.

**Safe by default.** Opening an unknown folder starts in a restricted mode: nothing from the project runs until you trust it.

**Yours to shape.** English or French interface, light and dark themes, an interface scale from ×0.5 to ×2 (Windows), and keyboard shortcuts you can change. Works on AZERTY, QWERTY and QWERTZ keyboards.

**Plugins.** Themes, language servers, commands and panels of their own (forms, tables, charts, a code editor, diffs), sandboxed, with permissions you accept first. An official catalogue is there from the start. See [Writing plugins](docs/book/src/plugins-write.md).

**Stays up to date.** Signed updates on a stable or beta channel, never installed without your say.

## What is coming

Validated macOS builds, and more plugins in the official catalogue.

## Download

Beta builds are on the [Releases](../../releases) page. You can also build it yourself (below).

## License

[MIT](LICENSE). Made by [Seoloon](https://github.com/seoloon).

For how Absinthe works inside, see [TECHNICAL.md](TECHNICAL.md).

---

## Build it locally

You need:

- **Rust**, via [rustup](https://rustup.rs). The right version is picked up from `rust-toolchain.toml`.
- a recent **Node.js** and **pnpm** 11 (`npm i -g pnpm`).
- **Windows:** the Microsoft C++ Build Tools. **macOS:** the Xcode command line tools.
- **Git**, on your `PATH`.

Then:

```sh
git clone https://github.com/seoloon/absintheIDE.git
cd absintheIDE
pnpm install

# Run it from source
pnpm dev

# Or make an installer for this machine (unsigned)
pnpm build
```

The installer is in `target/release/bundle/`. The first build downloads the language servers and a private Node.js runtime, so it takes a while and needs a network connection.

More options (checks, tests, installers, releases) are in [TECHNICAL.md](TECHNICAL.md).
