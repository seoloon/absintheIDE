# Writing plugins

A plugin is a folder with an `absinthe-plugin.toml`. Three working examples are in `examples/plugins/`:
`night-theme` (no code), `lua-language` (language server and terminal command) and `word-count` (WebAssembly).

## Manifest

```toml
id = "yourname.hello"        # publisher.name, [a-z0-9-]
name = "Hello"
version = "1.0.0"
publisher = "Your name"
description = "…"            # optional, like license and repository
api = "^1.0"                 # plugin API version
wasm = "plugin.wasm"         # only if the plugin has code

[dependencies]               # optional, other plugins
"someone.base" = "^1.0"

[permissions]                # ask for what you use, nothing more
process = ["lua"]            # program names found on the PATH
network = ["api.example.com"]# exact HTTPS hosts, redirects are not followed
fs = ["project:read"]        # or "project:write"
documents = ["read"]         # text of open documents
secrets = true               # your own entries in the system keychain

[contributes]
languages = "languages.toml"
themes = [{ id = "night", label = "Night", kind = "dark", tokens = "themes/night.json" }]
commands = [
  { id = "yourname.hello.run", title = "Run", terminal = ["lua", "${file}"] },
  { id = "yourname.hello.say", title = "Say hello", wasm = true },
]
```

Unknown keys are refused. Command ids start with your plugin id.

- **Themes**: a JSON object of CSS variables (`--color-bg`, `--color-surface`, `--color-text`, `--color-accent`…)
  whose values are colors only.
- **Languages**: `[[language]]` (`id`, `extensions`) and `[[server]]` (`id`, `command`, `languages`,
  `root_markers`). `command` must be listed in `permissions.process`. A plugin cannot replace a built-in or user entry.
- **Terminal commands** run in a visible terminal, in a trusted project. `${file}` and `${projectRoot}` are filled in.

## Code (WebAssembly)

Build a component for `wasm32-wasip2`. The interface (`crates/plugins/wit/absinthe-plugin.wit`):

```wit
{{#include ../../../crates/plugins/wit/absinthe-plugin.wit}}
```

`run-command` receives the command id without your plugin id, and JSON arguments: `{"file": "src/main.rs"}` (the
active file relative to the project, or `null`). The string you return is shown to the user.

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2   # then copy the .wasm to plugin.wasm
```

Limits: no direct access to files, network or environment (only the `host` functions); 256 MB of memory;
1 second to activate, 5 seconds per command, host calls included. A plugin that exceeds them is stopped and loaded
again at the next command. Writing under `.git`, `.absinthe`, `.vscode` and `.husky` is refused.

## Trying and sharing

Load your folder with *Charger un dossier (développement)*. To share it, from the Absinthe repository:

```sh
cargo run -p absinthe-plugins --bin absinthe-plugin -- pack path/to/plugin
```

Not available yet: custom panels, key bindings, menus, snippets, editor events, writing into documents.
