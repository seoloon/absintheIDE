# Writing plugins

A plugin is a folder with an `absinthe-plugin.toml`. Four working examples are in `examples/plugins/`:

| Example | Shows |
|---|---|
| `night-theme` | a theme, no code |
| `lua-language` | colouring, snippets, a language server, a terminal command, a menu entry and a shortcut |
| `word-count` | WebAssembly code reading the current document |
| `notes-panel` | a panel of its own talking to the plugin's code |

## Manifest

```toml
id = "yourname.hello"        # publisher.name, [a-z0-9-]
name = "Hello"
version = "1.0.0"
publisher = "Your name"
description = "…"            # optional, like license and repository
api = "^1.0"                 # plugin API version
wasm = "plugin.wasm"         # only if the plugin has code
activation = ["language:lua"] # which documents' events your code receives (see Events)

[dependencies]               # optional, other plugins
"someone.base" = "^1.0"

[permissions]                # ask for what you use, nothing more
process = ["lua"]            # program names found on the PATH
network = ["api.example.com"]# exact HTTPS hosts, redirects are not followed
fs = ["project:read"]        # or "project:write"
documents = ["read"]         # and "write"
secrets = true               # your own entries in the system keychain

[contributes]
languages = "languages.toml"
themes = [{ id = "night", label = "Night", kind = "dark", tokens = "themes/night.json" }]
commands = [
  { id = "yourname.hello.run", title = "Run", terminal = ["lua", "${file}"] },
  { id = "yourname.hello.say", title = "Say hello", wasm = true },
]
keybindings = [{ command = "yourname.hello.run", key = "F8" }]
menus = [{ where = "editor", command = "yourname.hello.run", when = "language:lua" }]
snippets = [{ language = "lua", path = "snippets/lua.json" }]
panels = [{ id = "main", title = "Hello", entry = "panel/index.html" }]
```

Unknown keys are refused. Command ids start with your plugin id.

## What you can contribute without code

- **Themes**: a JSON object of CSS variables (`--color-bg`, `--color-surface`, `--color-text`, `--color-accent`…)
  whose values are colours only.
- **Languages**: `[[language]]` (`id`, `extensions`, optional `highlight`) and `[[server]]` (`id`, `command`,
  `languages`, `root_markers`). `command` must be listed in `permissions.process`. A plugin cannot replace a built-in
  or user entry.
  `highlight` names one of the bundled colouring modes: `clojure`, `cmake`, `crystal`, `d`, `diff`, `dockerfile`,
  `erlang`, `fortran`, `go`, `groovy`, `haskell`, `julia`, `lua`, `nginx`, `pascal`, `perl`, `powershell`,
  `properties`, `protobuf`, `python`, `r`, `ruby`, `shell`, `swift`.
- **Snippets**: the VS Code snippet file format (`prefix`, `body`, `description`), offered with completions.
- **Terminal commands** run in a visible terminal, in a trusted project. `${file}`, `${projectRoot}` and
  `${selection}` are each passed as one argument.
- **Menus**: `where` is `editor`, `editor-tab`, `explorer` or `problems`; `when` is optional (`language:<id>`).
- **Shortcuts**: a built-in shortcut always wins, and `Ctrl+Alt` combinations are refused (they type characters on
  many keyboards). The user can move or disable yours in `keybindings.json` (`"plugin.<command id>"`).

## Code (WebAssembly)

Build a component for `wasm32-wasip2`. The interface (`crates/plugins/wit/absinthe-plugin.wit`):

```wit
{{#include ../../../crates/plugins/wit/absinthe-plugin.wit}}
```

`run-command` receives the command id without your plugin id, and JSON arguments:
`{"file": "src/main.rs", "selection": "…"}` (the active file relative to the project and the selected text, or
`null`). The string you return is shown to the user.

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2   # then copy the .wasm to plugin.wasm
```

Limits: no direct access to files, network or environment (only the `host` functions); 256 MB of memory;
1 second to activate and 5 seconds per call of your own computing (time spent waiting for the IDE or the user is not
counted). A plugin that exceeds them is stopped until *Réactiver* or the next start. Writing under `.git`,
`.absinthe`, `.vscode` and `.husky` is refused.

### Events

`on-event` receives `document-opened` and `document-saved` with the project-relative path, for the documents your
`activation` list matches: `startup` (all of them), `language:<id>`, `file:*.<ext>`.

## Panels

A panel is an HTML page of your plugin, shown in a frame that has no access to the IDE, to the network or to
other plugins' files (use relative addresses for your own). Include the kit to get the IDE's colours and talk to your code:

```html
<link rel="stylesheet" href="../_absinthe/kit.css">
<script src="../_absinthe/kit.js"></script>
```

(adjust `../` to your page's depth). Scripts must be files: inline scripts are blocked.

| `window.absinthe` | Does |
|---|---|
| `post(text)` | calls `on-panel-message`; resolves with its answer |
| `onMessage(listener)` | receives what your code sends with `post-to-panel` |
| `contextMenu(labels, event)` | shows the IDE's menu; resolves with the chosen index |
| `state.get()` / `state.set(text)` | small state kept by the IDE |

## Trying and sharing

What your code logs, what it was refused and why it stopped are in its journal: *Settings › Plugins › Journal*
(*Réglages › Plugins*).

Load your folder with *Charger un dossier (développement)*. To share it, from the Absinthe repository:

```sh
cargo run -p absinthe-plugins --bin absinthe-plugin -- pack path/to/plugin
```

Users can install the `.absplugin` file, or a Git repository (the highest `vX.Y.Z` tag).

### Running an index

An index is a static `index.json` signed with [minisign](https://jedisct1.github.io/minisign/), hosted anywhere over
HTTPS. Users add its address and your public key.

```sh
absinthe-plugin index add index.json hello.absplugin https://example.com/hello-1.0.0.absplugin
absinthe-plugin index sign index.json minisign.key     # writes index.json.minisig
```

Setting `revoked` on a version in `index.json` (then signing again) turns that version off for those who have it.
