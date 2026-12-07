# Absinthe: technical guide

Everything a developer needs to work on Absinthe. For what the app does, see the [README](README.md).

## Stack

| Layer | Choice |
| --- | --- |
| Shell | [Tauri 2](https://tauri.app) (Rust core + system webview: WebView2 on Windows, WKWebView on macOS) |
| Core | Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` |
| UI | React 19, TypeScript, Tailwind v4, Vite, the CoreSys component library [cscl-ui](https://github.com/coresys-dev/cscl-ui) |
| Editor | CodeMirror 6 (`@codemirror/lsp-client`, `@codemirror/merge`) |
| Panels | dockview (every panel can be moved, split or detached to its own window) |
| Terminal | xterm.js on the UI side, `portable-pty` in the core |
| Language intelligence | Language Server Protocol, one multiplexed client per language server in the Rust core |
| Debugging | Debug Adapter Protocol (js-debug, CodeLLDB) |
| Agents | Agent Client Protocol (ACP) |

Why Tauri and not Slint, why CodeMirror, why the core owns the state: see `docs/adr/`.

## Repository layout

```
crates/
  core/       settings, workspace state, terminals, file operations, events
  lsp/        LSP client, multiplexer, supervisor of language servers
  dap/        DAP client, breakpoints, launch configurations
  git/        Git read side, serialised write queue, status refresher, pull-request card (via `gh`)
  project/    project detection (Cargo, npm, pnpm…) and tasks
  search/     project search and replace, file index
  i18n/       English and French messages of the core
  agents/     ACP client, session manager, worktree/copy workspaces, proposals, MCP, journal
src-tauri/    the Tauri app: commands, events, windows, capabilities, updater
ui/           the React front end (src/<feature>/ per area: editor, git, agents, lsp, palette, settings…)
servers/      manifest of the language servers and tools shipped with the app, with pinned versions and SHA-256
scripts/      fetch-servers, release tooling, perf and test drivers
docs/         adr/ (decisions), superpowers/ (designs and plans), perf/, checklists/, design/ (visual reference)
```

## Architecture in short

- **The Rust core owns the state.** The webview renders and sends commands; it never holds the truth (ADR 0002). Commands are Tauri commands; changes come back as events.
- **One LSP client per server, shared by every window** (ADR 0007). The core multiplexes documents and diagnostics.
- **Panels are dockview panels** in one or several windows, with a window-level title bar and a free layout (no locked panels).
- **Restricted mode.** An unknown folder is opened "not trusted": rust-analyzer, ESLint, Tailwind, Git hooks, tasks, Cargo and dependency tooling stay off until the user trusts the project.
- **Agents (ADR 0008).** Each ACP session works in its own copy of the project: a git worktree, or a plain copy for non-git folders. The agent proposes changes; the IDE shows them as hunks in the diff view, and only accepted hunks reach the real files. Permission rules are held by the IDE. An agent configuration found inside the repository asks for confirmation before use. MCP servers are configured in a user file plus `.absinthe/mcp.toml`; their secrets live in the OS keychain.
- **Shipped tools.** `scripts/fetch-servers.mjs` downloads a private Node.js, rust-analyzer, taplo, slint-lsp, js-debug, CodeLLDB, a portable Git (Windows) and the pinned npm language servers listed in `servers/package.json`. Every download is checked against its SHA-256 in `servers/manifest.toml`. It runs from `beforeDevCommand` and `beforeBuildCommand`.

## Prerequisites

- Rust via rustup (the toolchain is read from `rust-toolchain.toml`).
- Node.js and pnpm (`packageManager` in `package.json`).
- Windows: Microsoft C++ Build Tools, WebView2. macOS: Xcode command line tools.
- Network access on the first build (language servers and Node are downloaded).

## Everyday commands

```sh
pnpm install
pnpm app:dev            # tauri dev: Vite on :1420 + the Rust app, hot reload for the UI
pnpm typecheck          # tsc --noEmit
pnpm lint               # cargo clippy --workspace -- -D warnings
pnpm test               # UI tests (node:test) + cargo test --workspace
pnpm check              # typecheck + lint + test
pnpm app:build          # release build and installer (needs the updater signing key, see below)
```

Before sending a change, run `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm -C ui typecheck` and `pnpm -C ui test`.

Build without installer or signing key:

```sh
pnpm tauri build --no-bundle --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

### Build directory

Rust build output can be large. Point `CARGO_TARGET_DIR` at a disk with room (the default is `target/` in the repo).

## Tests

- **Rust:** `cargo test --workspace`. Crates have unit tests and integration tests (`crates/git/tests`, and so on). Agent tests use fake ACP agents (`crates/agents/src/bin`), so no account is needed.
- **UI:** `pnpm -C ui test` runs `node:test` on pure modules. Keep tested modules free of Tauri imports (the `.pure.ts` pattern).
- **End to end:** build a debug binary and drive the real app through the webview debugging port:
  ```sh
  # Windows: WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
  # ABSINTHE_CONFIG_DIR=<scratch dir> keeps your real settings untouched
  node scripts/test/cdp.mjs <window> eval '<js>'      # also: shotat, key, type
  ```
- **Performance:** budgets in `docs/adr/0006-budgets-de-performance.md`, probes in `scripts/perf/`; `ABSINTHE_PERF*` variables switch them on.
- **Manual checks** that need a mouse, real accounts or a Mac: `docs/a-verifier.md` (French).

## Environment variables

| Variable | Purpose |
| --- | --- |
| `ABSINTHE_CONFIG_DIR` | Use another settings/data directory (tests, scratch profiles) |
| `ABSINTHE_UPDATE_BASE_URL` | Use another update channel URL; also enables update checks in dev builds |
| `ABSINTHE_AGENT_TRACE` | Trace the ACP traffic of agents |
| `ABSINTHE_PERF`, `ABSINTHE_PERF_*` | Performance probes |

## Data and settings

Settings, recent projects, agent sessions and journals live in the app data directory (identifier `com.seoloon.absinthe`). Secrets (MCP keys) go to the OS keychain, never to files. Keyboard shortcuts are in `keybindings.json`; MCP servers in `mcp.toml`.

## Releases and updates

Builds are made on the maintainer's machines (not in CI); GitHub hosts the release files and the updater manifests. Installers are signed with the Tauri updater key; the public key is in `src-tauri/tauri.conf.json`. Stable and beta channels are JSON files published on a `updates` release. The full procedure (bump, build, upload, channel promotion) is in [`docs/release.md`](docs/release.md). Third-party licences: [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

## Conventions

- Windows and macOS are the targets. Linux is not supported yet.
- The interface is in English and French: every message has a key in both `locales/en.json` and `locales/fr.json` (see `CLAUDE.md`).
- Every action has a visible entry point (menu, button or palette), not only a shortcut or a right-click.
- Shortcuts that depend on a typed character work on AZERTY, QWERTY and QWERTZ; punctuation shortcuts are bound by physical key (`code`).
- Keep the UI responsive: no fixed waits when typing, the smallest debounce that fits the budget.
- Commit messages follow Conventional Commits (`feat(scope): …`, `fix(scope): …`).

## More documentation

- [`docs/book/`](docs/book/): the user and plugin guide (also shown in the app with F1).
- [`docs/adr/`](docs/adr/): decisions (French). [`docs/design/`](docs/design/): the visual reference (mockups, tokens, brand).
- [`docs/release.md`](docs/release.md): publishing a version (French).
- [`docs/cahier-des-charges.md`](docs/cahier-des-charges.md): the original product brief (French).
- [`docs/handoff.md`](docs/handoff.md), [`docs/phase7-finition.md`](docs/phase7-finition.md), [`docs/a-verifier.md`](docs/a-verifier.md): working notes (French).
