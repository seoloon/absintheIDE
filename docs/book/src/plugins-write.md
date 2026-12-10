# Writing plugins

A plugin is a folder with an `absinthe-plugin.toml`. Four working examples are in `examples/plugins/`:

| Example | Shows |
|---|---|
| `night-theme` | a theme, no code |
| `lua-language` | colouring, snippets, a language server, a terminal command, a menu entry and a shortcut |
| `word-count` | WebAssembly code reading the current document |
| `notes-panel` | a panel of its own: a view, the user's input, the code's answer |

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
panels = [{ id = "main", title = "Hello" }]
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
counted). A plugin that exceeds them is stopped until *Re-enable* or the next start. Writing under `.git`,
`.absinthe`, `.vscode` and `.husky` is refused.

### Events

`on-event` receives `document-opened` and `document-saved` with the project-relative path, for the documents your
`activation` list matches: `startup` (all of them), `language:<id>`, `file:*.<ext>`.

## Panels

A panel is drawn by the IDE, with its own components and colours, from a view your code describes in JSON. There is
no page to ship: a panel needs only `id` and `title` (an `entry` is ignored).

When the user opens the panel (*Open panel …* in the command palette), your code's `on-panel-message` receives
`{"event":"open","values":{…}}` and answers with the view. Each later event gets an answer too: a view replaces the
one shown, `none` leaves it as it is. `post-to-panel(panel, view)` replaces the view at any time while the panel is open.

```json
{"items": [
  {"type": "heading", "text": "Notes"},
  {"type": "input", "id": "text", "lines": 8, "placeholder": "Write here…"},
  {"type": "row", "items": [{"type": "button", "id": "count", "label": "Count", "primary": true}]},
  {"type": "text", "text": "12 words", "muted": true}
]}
```

| Element | Fields |
|---|---|
| `heading` | `text` |
| `text` | `text`, `muted` (optional) |
| `code` | `text` (monospaced block) |
| `input` | `id`, `value`, `placeholder`, `lines` (all but `id` optional; `lines` above 1 makes a multi-line field) |
| `button` | `id`, `label`, `primary` (optional) |
| `list` | `id`, `items`: `[{ "id", "label", "detail", "menu": ["label", …] }]` (`detail` and `menu` optional) |
| `row` | `items`: elements side by side |
| `separator` | |

| Event | Sent when |
|---|---|
| `{"event":"click","id"}` | a button is clicked |
| `{"event":"select","id","item"}` | a list item is clicked (`id` is the list's) |
| `{"event":"menu","id","item","index"}` | an entry of an item's `menu` is chosen (right click on the item) |
| `{"event":"submit","id"}` | Enter is pressed in a single-line input |

Every event also carries `"values"`: the text of each input, by id. The IDE keeps what the user types, per plugin and
panel, across restarts: an `input` without `value` shows the kept text, one with `value` replaces it. A view that
cannot be read (unknown element or field, rows nested deeper than 8, more than 2,000 elements) shows one error
line in the panel and is written to the plugin's journal.

## Trying and sharing

What your code logs, what it was refused and why it stopped are in its journal: *Settings › Plugins › Journal*
(*Settings › Plugins*).

Load your folder with *Load a folder (development)*. To share it, from the Absinthe repository:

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
