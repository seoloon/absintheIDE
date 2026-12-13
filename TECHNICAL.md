# Absinthe: technical guide

Everything a developer needs to work on Absinthe. For what the app does, see the [README](README.md).

## Stack

| Layer | Choice |
| --- | --- |
| Language | Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` |
| Interface | [GPUI](https://www.gpui.rs) (Zed's GPU-drawn UI framework) with `gpui-component`: dock, editor, inputs |
| Icons | [Tabler Icons](https://tabler.io/icons) (MIT, `crates/app/assets/tabler`), served in place of the kit's Lucide ones (`icons.rs`) |
| Terminal | `alacritty_terminal` (emulation) and `portable-pty` |
| Language intelligence | Language Server Protocol, one multiplexed client per language server |
| Debugging | Debug Adapter Protocol (js-debug, CodeLLDB) |
| Agents | Agent Client Protocol (ACP) |
| Plugins | WebAssembly components (wasmtime), panels described in JSON |
| Packages | NSIS, `.app` and `.dmg`, made by Tauri's command line tool, used as a packer only |

Why these choices: see `docs/adr/`, above all 0002 (the core owns the state) and 0012 (GPUI).

## Repository layout

```
crates/
  app/        the application: windows, panels, and the shell that ties the core crates together
  core/       settings, documents, terminals, file operations, events
  lsp/        LSP client, multiplexer, supervisor of language servers
  dap/        DAP client, breakpoints, launch configurations
  git/        Git read side, serialised write queue, status refresher, pull-request card (via `gh`)
  project/    project detection (Cargo, npm, pnpm…) and tasks
  search/     project search and replace, file index
  agents/     ACP client, session manager, session copies, proposals, MCP, journal
  db/ docker/ remote/   databases, Docker engine, projects over SSH
  plugins/    plugin packages, permissions, WebAssembly host, signed indexes
  plugin-ui/  the elements of a plugin's panel, shared by the IDE and the plugins (ADR 0013)
  i18n/       the messages of `locales/` for Rust
locales/      English and French messages
servers/      manifest of the language servers and tools shipped with the app, with pinned versions and SHA-256
scripts/      dev, fetch-servers, release tooling, perf and test helpers
third_party/  gpui-component, with our patches (ADR 0012)
docs/         book/ (the user guide), adr/ (decisions), design/ (visual reference), release.md, a-faire.md
```

### The application (`crates/app/src`)

| File | Role |
| --- | --- |
| `main.rs` | Start-up, fonts, theme, icons, key bindings |
| `shell.rs`, `shell/` | `Shell` (one per process: runtime, settings, terminals, servers, agents, updates) and `Project` (one per open folder). No drawing |
| `windows.rs`, `instance.rs` | Home and project windows; a second launch is handed to the running one |
| `workbench.rs`, `workbench/` | A project window: the dock, the title bar, activity bar and status bar, the Git, Docker, dependencies and Cargo panels |
| `editor.rs`, `terminal.rs`, `agents/`, `db/`, `settings/`… | The other panels |
| `ui/` | The interface's primitives: buttons, menus, dialogs, pickers, tooltips |
| `style.rs` | The design tokens GPUI's theme lacks; a plugin theme's colours put into it (`theme_json`, `PLACES`) |
| `commands.rs`, `keymap.rs` | The palette's commands; the shortcuts |
| `help.rs` | The guide (`docs/book`), built into the app |

## Architecture in short

- **The core owns the state, the interface draws it** (ADR 0002). A document, a terminal or a debugging session lives in the
  core and survives the window that shows it.
- **One LSP client per server, shared by every window** (ADR 0007).
- **Free layout.** Panels are tabs of a dock, in one or several windows. Nothing is locked in place.
- **Restricted mode.** An unknown folder is opened "not trusted": rust-analyzer, ESLint, Tailwind, Git, tasks, Cargo and
  dependency tooling stay off until the user trusts the project.
- **Agents** (ADR 0008). Each session works in its own copy of the project: a Git worktree, or a plain copy for a folder
  without Git. Only what the user accepts reaches the real files. Permission rules are held by the IDE. An agent
  configuration found inside the repository asks for confirmation before use.
- **Shipped tools.** `scripts/fetch-servers.mjs` downloads a private Node.js, the language servers and js-debug into
  `crates/app/resources/servers/`. Every download is checked against its SHA-256 in `servers/manifest.toml`.

## Prerequisites

- Rust via rustup, Node.js, pnpm (`packageManager` in `package.json`), Git.
- Windows: Microsoft C++ Build Tools. macOS: Xcode command line tools.
- Network access on the first run (language servers and Node are downloaded).

## Everyday commands

```sh
pnpm install            # the packer, only needed for installers
pnpm dev [folder]       # builds and runs the app (release build without LTO)
pnpm lint               # cargo clippy, warnings refused
pnpm test               # cargo test --workspace, and the scripts' tests
pnpm check              # both
pnpm build              # the installer of this machine, unsigned
```

`pnpm lint` and `pnpm test` must pass before a change is sent.

Rust build output is large. Point `CARGO_TARGET_DIR` at a disk with room (the default is `target/` in the repo).

`pnpm dev` uses your real settings and projects. Set `ABSINTHE_DATA_DIR` to another folder to work apart from them: it also
uses another keychain service, and can run beside the installed app.

## Tests

- `cargo test --workspace`: unit and integration tests. Agent tests use fake ACP agents (`crates/agents/src/bin`), so no
  account is needed. Tests that need a server, Docker or the shipped tools are `#[ignore]`.
- **Seeing a change (Windows):** `scripts/test/driver.ps1` starts the app, clicks, types and captures its own window, without
  touching the desktop.
- **Performance:** budgets in `docs/adr/0006-budgets-de-performance.md`. `ABSINTHE_TYPING_PROBE=<file>` records the time
  between each key and the frame that shows it. `scripts/perf/` makes big files.
- **By hand:** what needs a mouse, real accounts or a Mac is in `docs/a-faire.md` (French).

## Environment variables

| Variable | Purpose |
| --- | --- |
| `ABSINTHE_DATA_DIR` | Use another data folder (tests, scratch profiles) |
| `ABSINTHE_SERVERS_DIR` | Use these shipped servers (set by `pnpm dev`) |
| `ABSINTHE_UPDATE_BASE_URL` | Use another update channel |
| `ABSINTHE_AGENT_TRACE` | Trace the ACP traffic of agents |
| `ABSINTHE_TYPING_PROBE` | Record typing latency to this file |

## Data and settings

Everything is in the data folder (`com.seoloon.absinthe`, under `%APPDATA%` or `~/Library/Application Support`): settings,
recent projects, layouts, agent sessions, `keybindings.json`, `languages.toml`, `agents.toml`, `mcp.toml`. Secrets go to the
system's keychain, never to files.

## Releases and updates

Builds are made on the maintainer's machines (not in CI); GitHub hosts the release files and the update channels, which are
JSON files published on an `updates` release. Updates are signed with the publisher's key; the public key is in
`crates/app/src/shell/update.rs` and `crates/app/tauri.conf.json`. The full procedure is in
[`docs/release.md`](docs/release.md). Third-party licences: [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

## Conventions

- Windows and macOS are the targets. Linux is not supported yet.
- The interface is in English and French: every message has a key in both `locales/en.json` and `locales/fr.json` (see
  `CLAUDE.md`).
- Every action has a visible entry point (menu, button or palette), not only a shortcut or a right-click.
- Shortcuts work on AZERTY, QWERTY and QWERTZ: punctuation is bound by physical key, and `Ctrl+Alt` is never used.
- Keep the interface responsive: no fixed waits when typing, the smallest debounce that fits the budget, nothing slow on the
  main thread.
- A known limit is noted in the code as `// shortcut: <limit>, <when to lift it>`.
- Commit messages follow Conventional Commits (`feat(scope): …`, `fix(scope): …`).

### GPUI traps

- Reading the `Workbench` while it is being updated panics. A panel it creates, or a callback it runs, defers: `cx.defer`.
- Group headers are drawn after the workbench: call `window.refresh()` when the active tab changes.
- `KeyBinding::new` wants a `&'static str`: a computed one is leaked once.
- `tr!` gives a `&'static str` without arguments, a `String` with them. Plurals go through `trn!` (in French, 0 is singular).
- GPUI's scrollbar covers the content: leave it room where a list can overflow.

## More documentation

- [`docs/book/`](docs/book/): the user and plugin guide (also shown in the app with F1).
- [`docs/adr/`](docs/adr/): decisions (French). [`docs/design/`](docs/design/): the visual reference (mockups, tokens, brand).
- [`docs/release.md`](docs/release.md): publishing a version (French).
- [`docs/a-faire.md`](docs/a-faire.md): what is left to do and to check (French).
- [`docs/cahier-des-charges.md`](docs/cahier-des-charges.md): the original product brief (French).
