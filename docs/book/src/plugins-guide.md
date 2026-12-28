# Plugin development guide

The complete reference and a collection of recipes. *Writing plugins* is the short tour; this page is what you keep
open while you build. It is written to be read by people and by AI assistants: every rule is stated once, every
field is in a table, and every recipe is a complete, working set of files.

- [Which mechanism do I need?](#which-mechanism-do-i-need)
- [Anatomy of a plugin](#anatomy-of-a-plugin)
- [Manifest reference](#manifest-reference)
- [Permissions](#permissions)
- [`languages.toml` reference](#languagestoml-reference)
- [Recipes without code](#recipes-without-code)
- [Recipes with code (WebAssembly)](#recipes-with-code-webassembly)
- [Panels](#panels)
- [Develop, test, debug](#develop-test-debug)
- [Limits and what is not possible](#limits-and-what-is-not-possible)
- [Publishing](#publishing)
- [Rules for AI assistants](#rules-for-ai-assistants)

## Which mechanism do I need?

Start with the lowest row that does the job: no code means nothing to build, nothing to sandbox, nothing to maintain.

| You want to… | Use | Code? |
|---|---|---|
| change colours | a theme | no |
| support a language: colours, comment key, icon, indentation | `[[language]]` | no |
| completion, hover, diagnostics, go to definition, formatting for it | `[[server]]` (a language server) | no |
| insert boilerplate from a prefix | snippets | no |
| run a program on the current file (run, test, lint, build) | a terminal command + menu + shortcut | no |
| debug a language | `[[debugger]]` (a DAP adapter) | no |
| read or change the open document, call an API, keep state, react to saving | WebAssembly code | yes |
| show your own panel, in a tab | a panel (described by code, drawn by the IDE) | yes |

## Anatomy of a plugin

```text
my-plugin/
├── absinthe-plugin.toml          required: the manifest
├── languages.toml                optional: languages, servers, debuggers
├── syntaxes/lua.sublime-syntax   optional: a grammar
├── icons/lua.svg                 optional: a file icon
├── snippets/lua.json             optional
├── themes/night.json             optional
├── plugin.wasm                   optional: the code
└── src/ Cargo.toml …             your sources
```

- Every path in the manifest is relative to the plugin folder and must stay inside it (a link that points out is
  refused).
- The `id` is `publisher.name`, lower case letters, digits and `-`. Every command id starts with the plugin id
  (`yourname.hello.run`).
- Unknown keys in `absinthe-plugin.toml` are an error: the plugin is not loaded and the reason is in *Settings ›
  Plugins*. In `languages.toml` an unknown key is ignored, so check spelling.
- A plugin never replaces what the IDE or the user already has: a language or server `id` that exists is ignored and
  *Settings › Plugins* says so.

## Manifest reference

```toml
id = "yourname.hello"
name = "Hello"
version = "1.0.0"                # semver
publisher = "Your name"
description = "…"                # optional
license = "MIT"                  # optional
repository = "https://…"         # optional
api = "^1.1"                     # the plugin API this plugin was written for
icon = "icon.svg"                # optional logo, see The logo and the page
wasm = "plugin.wasm"             # only with code
activation = ["language:lua"]    # which documents' events the code receives

[dependencies]                   # optional: other plugins, by id
"someone.base" = "^1.0"

[permissions]                    # see Permissions
process = ["lua"]
network = ["api.example.com"]
fs = ["project:read"]
documents = ["read"]
secrets = true

[contributes]
languages = "languages.toml"
themes    = [{ id = "night", label = "Night", kind = "dark", tokens = "themes/night.json" }]
commands  = [{ id = "yourname.hello.run", title = "Run", terminal = ["lua", "${file}"] },
             { id = "yourname.hello.say", title = "Say hello", wasm = true }]
keybindings = [{ command = "yourname.hello.run", key = "F8" }]
menus     = [{ where = "editor", command = "yourname.hello.run", when = "language:lua" }]
snippets  = [{ language = "lua", path = "snippets/lua.json" }]
panels    = [{ id = "main", title = "Hello" }]

[[setting]]                      # optional, shown on your plugin's page
id = "port"
type = "number"                  # bool, string, number or choice (with choices = ["a", "b"])
default = 30120
title = "Port"

# [[tool]]                       # optional, a program the IDE downloads for you: see Writing plugins
```

| Key | Rule |
|---|---|
| `activation` | `startup` (every document), `language:<id>`, `file:*.<ext>`. Commands and panels load the code on demand whatever this says; `activation` is only for `on-event`. |
| `requires` | 1.10: programs the user installs themselves, by name (`requires = ["uv"]`, before the first `[table]`). Looked for in the `PATH` when a project opens; each one missing is told in a notification. `java` is also satisfied by `JAVA_HOME`. |
| `themes[].kind` | `dark` or `light`. |
| `commands[]` | `terminal = [program, args…]` **or** `wasm = true`. A terminal command's program must be in `permissions.process`. Every command is listed in the command palette under its `title`. |
| `commands[].terminal` | `${file}` (active file), `${projectRoot}`, `${selection}`: each replaced inside **one** argument, never split, never run by a shell. |
| `keybindings[].key` | `Ctrl+Shift+K`, `F8`, `Alt+Left`… A key alone (except `F1`–`F24`) is refused, `Ctrl+Alt` is refused (AltGr types characters on many keyboards), a built-in shortcut always wins. On macOS `Cmd` is its own key; elsewhere it means `Ctrl`. The user can move or disable it in `keybindings.json` (`"plugin.<command id>"`). |
| `menus[].where` | `editor`, `editor-tab`, `explorer`, `problems`. |
| `menus[].when` | optional, `language:<id>`. The command appears only for files of that language (never for a folder). |
| `panels[]` | `id` and `title`. Since 1.8: `title_fr`, `icon` (a Tabler icon's name, or an `.svg` of the plugin in one color: only its shape is used, tinted like the others), `toolbar = true` (a button on the tool bar), `location` = `left` or `center` (`left` when on the tool bar). |
| `commands[].panel` | 1.8: instead of `terminal` or `wasm`, the command shows or closes that panel; give it a `keybindings` entry for a shortcut. |
| `[[setting]]` | `id`, `type`, `default`, `title`; `choices` for a choice; `title_fr`, `description`, `description_fr` are optional. Read with `host::setting_get`. |
| `[[tool]]` | a language server, debugger or companion program, downloaded or shipped in the package. Needs `tools`. See [Tools](plugins-write.md#tools-12). |

### The logo and the page

*Settings › Plugins* and the catalogue show each plugin with its logo, and a page with its description, permissions,
versions, repository and `README.md`.

- **Logo** (`icon`, needs `api = "^1.1"`): an SVG or a PNG, square, 64 KB at most. An SVG holds shapes and colours only:
  no `style`, entity, `<?xml …?>` line, picture or link; give it a `width` and `height` of 128. A PNG is 512 px a side
  at most. `pack` refuses a logo that would not be shown. Without one, the plugin's initial stands in.
- **`README.md`**, at the root of the plugin, by that name: Markdown, 32,000 characters at most. Like a panel's, it loads
  no image, and its links open only once the user has confirmed the address.

`index add` copies both into the signed index, so they show before anything is downloaded.

## Permissions

Ask for what you use, nothing more. The user sees the list before installing, can withdraw any one later, and a
plugin whose new version asks for more is asked about again.

| Permission | Written as | Gives |
|---|---|---|
| program | `process = ["luacheck"]` | run that program found on the `PATH` (a name, never a path): as a terminal command, with `host.run`, or as a language server or debug adapter. **Not sandboxed**: the program can do what the user can. |
| network | `network = ["api.example.com"]` | HTTPS requests, and TCP or UDP connections, to that exact host. Redirects are not followed. `"localhost"`: the programs running on this computer. |
| files | `fs = ["project:read"]` or `["project:write"]` | read / write files of the project through `host`. Writing under `.git`, `.absinthe`, `.vscode`, `.husky` is refused. |
| files outside | `fs = ["home:read"]`, `"home:write"`, `"any:read"`, `"any:write"` | the user's personal folder, or every disk, through your language's standard library. |
| documents | `documents = ["read"]`, `["read", "write"]` | the text of open documents; changing them in the editor (undoable, never saved for you). |
| secrets | `secrets = true` | your own entries in the system keychain. |
| editor | `editor = true` | open files of the project, know the active one and the selection. |
| problems | `diagnostics = true` | list problems in *Problems*. |
| status bar | `status-bar = true` | texts in the status bar. |
| clipboard | `clipboard = true` | put text on the clipboard. |
| Git | `git = true` | run any Git command in the project. Close to running a program. |
| terminal | `terminal = true` | type in the terminals you open (their program in `process`). |
| tools | `tools = true` | install and run the `[[tool]]`s you declare. **Not sandboxed.** See [Tools](plugins-write.md#tools-12). |
| full access | `full = true` | everything an installed program can do. Never ticked for the user. |

Always allowed: `log`, `notify`, `storage-get` / `storage-set` (your own key-value store), `pick`, `ask`, `prompt`,
`pick-program`, `setting-get`, timers and `post-to-panel`.

In a project the user has not trusted, programs do not run: no terminal command, no `host.run`, no language server,
no debug adapter.

## `languages.toml` reference

One file per plugin, declared by `languages = "languages.toml"`, with four kinds of tables.

### `[[language]]`

| Key | Type | Meaning |
|---|---|---|
| `id` | string, required | the language id. It is what `when = "language:<id>"`, `activation` and a snippets entry's `language` use. |
| `extensions` | list, required | file extensions without the dot: `["lua"]`. |
| `name` | string | shown in the status bar. Default: the `id`. |
| `comment` | string | the line comment token `Ctrl+/` toggles: `"--"`, `"//"`, `"#"`. Without it `Ctrl+/` does nothing for the language. |
| `highlight` | string | the name of a grammar the IDE has (about 200: `lua`, `php`, `zig`, `kotlin`, `haskell`…). |
| `grammar` | path | a `.sublime-syntax` file of the plugin. Wins over `highlight`. For a language the IDE does not know. |
| `icon` | string | the name of one of the IDE's built-in Tabler icons (`file-code`, `brand-python`, `terminal-2`, `json`…). |
| `icon_file` | path | an `.svg` of the plugin, 64 KB at most, drawn in its own colors (tinted with the accent if it uses `currentColor`). Used when `icon` is not a built-in name. It starts with `<svg`, is valid SVG (with its `xmlns`) measures 1024 px at most and has no `<text>` (draw letters as paths). Must be self-contained: an SVG with `<image>`, `href`, `url()` to anything but `#id`, `style`, scripts, entities or escapes is refused. |
| `tab_size` | 1 to 16 | width of an indent level. Default 2. |
| `hard_tabs` | bool | Tab inserts a tab character. Default `false`. |
| `enabled` | bool | `false` ignores the entry. |

A language `id` the IDE already has is ignored. A file with no usable grammar is shown uncoloured and everything else
still works.

### `[[server]]`

A language server, talking LSP on stdin / stdout. Completion, hover, go to definition, references, rename,
diagnostics, quick fixes, inlay hints and **formatting** (`Shift+Alt+F`, and on save if the user chose the language)
all come from it: you write no other code.

| Key | Meaning |
|---|---|
| `id` | unique among all servers. |
| `command`, `args` | the program and its arguments. `command` **must** be in `permissions.process`. |
| `tool` | instead of `command`: the id of a `[[tool]]` of yours, which Absinthe installs when it is needed. |
| `languages` | the language ids it serves. With several servers for one language, completions and quick fixes are merged and the rest is asked to the first one able to answer. |
| `root_markers` | files that mark the root of a project for the server: `".luarc.json"` or `{ file = "Cargo.toml", contains = "[workspace]" }`. The nearest to the open file wins. An empty list means the project root; no marker found means no server. |
| `workspace_markers` | the highest folder containing one becomes the root instead. |
| `env` | environment variables of the process. |
| `init_options`, `settings` | sent as `initializationOptions` and as answers to `workspace/configuration`. `{root}` and `{root_uri}` are replaced by the server's root. |
| `embedded` | the server knows only parts of a file (`slint! { }` in Rust): asked first for hover and go to definition. |

Ignored for plugins: `install`, `module`, `package`, `restricted`. A server cannot make the IDE propose a command to
run (only a [stack tool](#stack) can, shown and confirmed), nor start a program the IDE ships. Tell users in your `description` how to install the server, or declare it as a [tool](plugins-write.md#tools-12).

### `[[stack]]`

Since 1.9: what the project analysis also looks for (technology, version, package manager, scripts, tools). Only files
are read. Every field and rule: [Writing plugins](plugins-write.md#what-you-can-contribute-without-code).

### `[[debugger]]`

A debug adapter speaking DAP.

| Key | Meaning |
|---|---|
| `type` | the `type` of the configurations that use it in `.absinthe/launch.toml`. It never replaces `lldb`, `node`, `chrome`. |
| `command`, `args` | the program and its arguments, `command` in `permissions.process`. With `tcp = true`, `{port}` in `args` is the port it must listen on. |
| `tcp` | `true`: it listens on a local port. `false` (default): it talks on stdin / stdout. |
| `extensions` | the files whose breakpoints it takes, without the dot. Empty: every file. |

The user writes the launch configuration; the IDE shows its command and asks for approval before the first run, and
again whenever it changes.

```toml
# .absinthe/launch.toml, in the user's project
[[configuration]]
name = "Debug main.lua"
type = "lua"
request = "launch"
program = "${workspaceFolder}/main.lua"
```

Everything but `name`, `type` and `request` is passed to your adapter as written; `${workspaceFolder}` is replaced by
the project root.

### Snippets

A JSON file in VS Code's format, declared in the manifest (`snippets = [{ language, path }]`).

```json
{
  "Numeric for": { "prefix": "fori", "body": ["for ${1:i} = ${2:1}, ${3:10} do", "\t$0", "end"], "description": "Numeric for loop" }
}
```

They appear in the completion list while the prefix is typed. After inserting: `$1` or `${1:default}` is selected,
**Tab** goes to the next number, `$0` is where the cursor ends, **Esc** or leaving the field ends the snippet.
Choices (`${1|a,b|}`) insert the first. Variables (`$TM_FILENAME`) and mirrored stops (the same number twice) are not
supported: the second occurrence is empty text.

### When these are read

Languages, colours, icons, indentation, snippets and servers are read when the app starts: restart after installing,
updating or toggling a plugin. Debuggers and permissions are read at each launch.

## Recipes without code

Each recipe is the whole plugin.

### A theme

```toml
# absinthe-plugin.toml
id = "yourname.night"
name = "Night"
version = "1.0.0"
publisher = "Your name"
api = "^1.0"

[contributes]
themes = [{ id = "night", label = "Night", kind = "dark", tokens = "themes/night.json" }]
```

```json
{
  "--color-bg": "#0b1020",
  "--color-surface": "#111830",
  "--color-surface-raised": "#18213f",
  "--color-surface-hover": "#1f2a4f",
  "--color-border": "#2a3764",
  "--color-text": "#e6e9f5",
  "--color-text-muted": "#8f9ac2",
  "--color-accent": "#7dd3fc",
  "--color-accent-muted": "#12314a"
}
```

Keys are CSS variables (`--…`). Values are colours only; anything that could load or run something (`url(…)`,
`expression(…)`, `;`, `}`) is refused. The theme is chosen in *Settings › Themes*, where a package that only brings themes is listed (the others are in
*Settings › Plugins*).
`examples/plugins/night-theme` is this plugin.

#### Every colour a theme may set

Write `#rrggbb`, or `#rrggbbaa` for the names of the second and later tables: the IDE ignores the other colour forms,
and names it does not know. A name you leave out keeps Absinthe's colour.

`kind` chooses what you start from: a `dark` theme is applied over Absinthe's dark colours and shows as dark, a `light`
one over the light colours, whatever *Settings › General* says.

**The nine base colours** (`#rrggbb` only). Each replaces one of Absinthe's colours everywhere it is used, the editor
included, so a theme made of these alone is already complete for the interface:

| Name | Where |
|---|---|
| `--color-bg` | window background, title and status bars |
| `--color-surface` | panels, lists, tabs, the editor, the terminal |
| `--color-surface-raised` | popups, the active tab, the current line |
| `--color-surface-hover` | what the pointer is over |
| `--color-border` | borders and scrollbars |
| `--color-text` | text, variables |
| `--color-text-muted` | secondary text |
| `--color-accent` | buttons, caret, links, focus, selection; the hover and pressed shades of buttons and links follow it |
| `--color-accent-muted` | selected rows, active tools |

**States and details.** They win over the base colours.

| Name | Where |
|---|---|
| `--color-on-accent` | text on a filled button (accent, danger, warning, success, info) |
| `--color-input-border` | field borders, switches |
| `--color-selection` | selected text (give it an alpha: `#585b7080`) |
| `--color-danger`, `--color-danger-muted` | errors, deletions; their pale background |
| `--color-warning`, `--color-warning-muted` | warnings, changed files, the stopped line of the debugger; their pale background |
| `--color-success` | success, added lines |
| `--color-info` | information |
| `--color-git-ignored` | files git ignores |

**Editor.** By default it follows `--color-surface`, `--color-text` and `--color-surface-raised`.

| Name | Where |
|---|---|
| `--color-editor-bg`, `--color-editor-text` | background and plain text |
| `--color-editor-active-line` | the current line |
| `--color-editor-line-number` | line numbers, invisible characters |

**Syntax**, for every language. The file icons and the terminal take most of these too.

| Name | Colours |
|---|---|
| `--syntax-keyword` | keywords, markup tags, titles, `this` / `self` |
| `--syntax-function` | functions, link text |
| `--syntax-type` | types, constructors, enums, link addresses |
| `--syntax-string` | strings |
| `--syntax-number` | numbers, constants, escapes |
| `--syntax-boolean` | `true`, `false` |
| `--syntax-macro` | attributes, decorators, macros, preprocessor |
| `--syntax-comment` | comments |
| `--syntax-operator` | operators, punctuation, brackets |
| `--syntax-property` | properties and fields |
| `--syntax-variable` | variables |

**Terminal**: the sixteen named colours, `--terminal-black`, `--terminal-red`, `--terminal-green`,
`--terminal-yellow`, `--terminal-blue`, `--terminal-magenta`, `--terminal-cyan`, `--terminal-white`, and the same with
`--terminal-bright-…` (`--terminal-bright-black`…).

Themes written for these names also load in older versions of the IDE, which apply the base colours only.

### A language the IDE colours, with a server, a run command and snippets

This is `examples/plugins/lua-language`.

```toml
# absinthe-plugin.toml
id = "yourname.lua"
name = "Lua"
version = "1.0.0"
publisher = "Your name"
description = "Lua: snippets, lua-language-server, run with F8. Needs `lua` and `lua-language-server` on the PATH."
api = "^1.0"

[permissions]
process = ["lua", "lua-language-server"]

[contributes]
languages = "languages.toml"
snippets  = [{ language = "lua", path = "snippets/lua.json" }]
commands  = [{ id = "yourname.lua.run", title = "Lua: run the current file", terminal = ["lua", "${file}"] }]
keybindings = [{ command = "yourname.lua.run", key = "F8" }]
menus = [
  { where = "editor",   command = "yourname.lua.run", when = "language:lua" },
  { where = "explorer", command = "yourname.lua.run", when = "language:lua" },
]
```

```toml
# languages.toml
[[language]]
id = "lua"
extensions = ["lua"]
highlight = "lua"
name = "Lua"
comment = "--"
icon = "file-code"
tab_size = 4
hard_tabs = true

[[server]]
id = "lua-language-server"
command = "lua-language-server"
languages = ["lua"]
root_markers = [".luarc.json", ".git"]
```

### A language the IDE does not know at all (your own grammar)

```toml
# languages.toml
[[language]]
id = "mylang"
extensions = ["my", "mylang"]
name = "MyLang"
grammar = "syntaxes/mylang.sublime-syntax"
comment = "//"
icon_file = "icons/mylang.svg"
```

```yaml
# syntaxes/mylang.sublime-syntax
%YAML 1.2
---
name: MyLang
file_extensions: [my, mylang]
scope: source.mylang
contexts:
  main:
    - match: '//.*$'
      scope: comment.line.double-slash.mylang
    - match: '\b(fn|let|if|else|return)\b'
      scope: keyword.control.mylang
    - match: '"'
      scope: punctuation.definition.string.begin.mylang
      push: string
    - match: '\b[0-9]+(\.[0-9]+)?\b'
      scope: constant.numeric.mylang
  string:
    - meta_scope: string.quoted.double.mylang
    - match: '\\.'
      scope: constant.character.escape.mylang
    - match: '"'
      scope: punctuation.definition.string.end.mylang
      pop: true
```

A `.sublime-syntax` file is the format of Sublime Text and `bat`; hundreds exist and most work as they are. Scopes are
mapped onto the theme (`comment`, `string`, `keyword`, `constant`, `storage`, `entity.name`, `variable`…); a scope
the theme has no colour for stays plain. A grammar that does not parse is skipped: the file stays uncoloured and the
reason is in the IDE's log.

### A server with options

`command` is a program name looked up on the `PATH`, never a path. Options go in `args`, `env`, `init_options` and
`settings`:

```toml
[[server]]
id = "pyright-plugin"
command = "pyright-langserver"
args = ["--stdio"]
languages = ["mylang"]
root_markers = ["pyproject.toml", ".git"]
settings = { python = { analysis = { typeCheckingMode = "basic" } } }
```

A language id the IDE already serves (`python`) cannot be declared again. A plugin can still declare a *server* with a
new `id` for such a language: it is added after the existing servers and its completions and quick fixes are merged
with theirs.

### Linting, building, testing with a command

Anything that runs a program on a file or on the project is a terminal command. The user sees the output in a
terminal, and it runs only in a trusted project.

```toml
[permissions]
process = ["cargo", "luacheck"]

[contributes]
commands = [
  { id = "yourname.tools.check", title = "Tools: lint this file", terminal = ["luacheck", "${file}"] },
  { id = "yourname.tools.test",  title = "Tools: run the tests",   terminal = ["cargo", "test"] },
]
menus = [{ where = "editor-tab", command = "yourname.tools.check", when = "language:lua" }]
```

For several arguments from one value, list them separately: `["tool", "--file", "${file}"]`.
`["tool", "--file ${file}"]` is **one** argument, with a space in it.

### A debugger

```toml
# absinthe-plugin.toml
[permissions]
process = ["lua-dap"]
[contributes]
languages = "languages.toml"
```

```toml
# languages.toml
[[language]]
id = "lua"
extensions = ["lua"]
highlight = "lua"

[[debugger]]
type = "lua"
command = "lua-dap"
args = ["--port", "{port}"]
tcp = true
extensions = ["lua"]
```

Breakpoints set in `.lua` files go to this adapter; a launch configuration with `type = "lua"` starts it.

### A file icon only

```toml
[[language]]
id = "env-sample"
extensions = ["sample"]
icon = "key"
```

Built-in names are the files of `crates/app/assets/tabler` in the Absinthe repository, without `.svg`. An unknown name
is ignored (the plain file icon stays). For anything else, ship an `icon_file`.

## Recipes with code (WebAssembly)

### Set-up

Code is a WebAssembly component for `wasm32-wasip2`, written in any language with component tooling; Rust is the
reference. Copy `crates/plugins/wit/absinthe-plugin.wit` into your plugin as `wit/absinthe-plugin.wit`.

```toml
# Cargo.toml
[package]
name = "hello"
version = "1.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
serde_json = "1"
wit-bindgen = "0.57"

[workspace]
```

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/hello.wasm plugin.wasm
```

The interface, which is the whole API:

```wit
{{#include ../../../crates/plugins/wit/absinthe-plugin.wit}}
```

What the exports receive:

| Export | When | Arguments | Return |
|---|---|---|---|
| `activate` | the code is loaded (1 second) | | `ok`, or an error written to the log |
| `run-command(id, args)` | a command with `wasm = true` runs | `id` without your plugin id; `args` is JSON `{"file": "src/main.rs", "selection": "…"}`, each `null` when there is none (`file` relative to the project; both `null` for a file outside it) | the string shown to the user, or an error shown as such |
| `on-event(kind, path)` | something your `activation` matches happens | `kind`: see [Events](plugins-write.md#events) (with `api = "^1.0"` or `"^1.1"`, only `document-opened` and `document-saved`); `path` relative to the project, empty when there is none | nothing |
| `on-panel-message(panel, message)` | something happens in your panel | JSON event, see Panels | a view (JSON), or `none` to leave the panel as it is |

These are the exports of the `plugin` world. Programs in the background, timers and connections need `plugin-v2`, which
adds five: see [Writing plugins](plugins-write.md#background-programs-12).

Every host function that can fail returns `result<_, error>` where the error is `denied(text)` (a permission is
missing or the project is untrusted) or `failed(text)`. The helper and the skeleton every recipe below fits in
(this compiles as it is):

```rust
wit_bindgen::generate!({ world: "plugin", path: "wit" });

use absinthe::plugin::host::{self, Error, Request, TextEdit};
use serde_json::{json, Value};

fn msg(e: Error) -> String {
    match e {
        Error::Denied(m) | Error::Failed(m) => m,
    }
}

struct P;

impl Guest for P {
    fn activate() -> Result<(), String> {
        host::log("ready");
        Ok(())
    }

    fn run_command(id: String, args: String) -> Result<String, String> {
        let args: Value = serde_json::from_str(&args).map_err(|e| e.to_string())?;
        match id.as_str() {
            // "count" => …   (the recipes below)
            _ => Err(format!("unknown command {id}")),
        }
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, _message: String) -> Option<String> {
        None
    }
}

export!(P);
```

### Read the current document

Needs `documents = ["read"]`.

```rust
"count" => {
    let file = args["file"].as_str().ok_or("Open a document first.")?;
    let text = host::document_text(file).map_err(msg)?;
    Ok(format!("{} words, {} lines", text.split_whitespace().count(), text.lines().count()))
}
```

```toml
[permissions]
documents = ["read"]
[contributes]
commands = [{ id = "yourname.hello.count", title = "Count words", wasm = true }]
```

`selection` in the arguments is the selected text; `host::selection()` and `host::active_document()` give the same
when you need them at another moment. `examples/plugins/word-count` is this plugin.

### Change the document in the editor

Needs `documents = ["read", "write"]`. Edits are applied in the editor, can be undone, and are not saved to disk.
Lines and characters start at 0; give the edits against the text you read.

```rust
"shout" => {
    let file = args["file"].as_str().ok_or("Open a document first.")?;
    let text = host::document_text(file).map_err(msg)?;
    let last = text.lines().count().saturating_sub(1) as u32;
    let end = text.lines().last().map_or(0, |l| l.chars().count()) as u32;
    let edit = TextEdit { start_line: 0, start_character: 0, end_line: last, end_character: end, text: text.to_uppercase() };
    host::apply_edits(file, &[edit]).map_err(msg)?;
    Ok("Done".into())
}
```

`insert-text` (1.11, `documents:write`) writes at the cursor of the editor the user last worked in, in place of the
selection: a panel that picks something needs no position.

For a small change give small edits (one per line, or per match): the cursor and the undo history stay where the user
expects.

### Run a program and use its output

Needs `process = ["luacheck"]` and a trusted project. No shell: arguments are passed as given.

```rust
"lint" => {
    let file = args["file"].as_str().ok_or("Open a document first.")?;
    let out = host::run("luacheck", &[file.to_string()], 10_000).map_err(msg)?;
    Ok(if out.code == Some(0) { "No problem".into() } else { out.stdout })
}
```

The last argument is a timeout in milliseconds. To show a program running live to the user, use
`host::open_terminal`.

### Call an API with a stored token

Needs `network = ["api.example.com"]` and `secrets = true`. HTTPS only, redirects are not followed. Ask for the token
in a panel input (see Panels), then keep it with `host::secret_set("token", Some(&token))`.

```rust
"whoami" => {
    let token = host::secret_get("token").map_err(msg)?.ok_or("No token yet: open the panel.")?;
    let req = Request { method: "GET".into(), url: "https://api.example.com/me".into(), headers: vec![("Authorization".into(), format!("Bearer {token}"))], body: None };
    let res = host::fetch(&req).map_err(msg)?;
    Ok(String::from_utf8_lossy(&res.body).into_owned())
}
```

Never put a token in `storage`: it is a plain file. Secrets live in the system keychain, per plugin.

### Let the user choose

```rust
"choose" => {
    let items = vec!["One".to_string(), "Two".to_string()];
    Ok(host::pick("Choose", &items).map_or("Cancelled".into(), |i| items[i as usize].clone()))
}
```

`pick` waits until the user chooses or closes the list (`none`); that waiting time does not count against your
5 seconds.

### React to saving a file

```toml
activation = ["file:*.lua"]
```

```rust
fn on_event(kind: String, path: String) {
    if kind == "document-saved" {
        let n: u32 = host::storage_get("saves").and_then(|s| s.parse().ok()).unwrap_or(0) + 1;
        let _ = host::storage_set("saves", Some(&n.to_string()));
        host::notify(&format!("{path} saved ({n})"));
    }
}
```

Keep `on-event` fast: it runs for every matching document, with the same 5-second limit. `storage-set` with `none`
removes the key.

### Read and write project files

Needs `fs = ["project:read"]` (and `"project:write"` to write). Paths are relative to the project and cannot leave it.

```rust
let names = host::list_dir("src").map_err(msg)?;
let bytes = host::read_file("Cargo.toml").map_err(msg)?;
host::write_file("target/report.txt", b"ok").map_err(msg)?;
```

### Several commands, one menu

```toml
commands = [
  { id = "yourname.t.upper", title = "Text: upper case", wasm = true },
  { id = "yourname.t.lower", title = "Text: lower case", wasm = true },
]
menus = [
  { where = "editor", command = "yourname.t.upper" },
  { where = "editor", command = "yourname.t.lower" },
]
```

### One plugin that needs another

```toml
[dependencies]
"someone.base" = "^1.0"
```

The IDE lists the dependencies when the user installs and installs them in order.

## Panels

A panel is a tab of your own, which the user can move, split or detach like any other. Your code **describes** it, the IDE **draws** it with its own GPUI, and sends your
code what the user does. Nothing of yours runs in the interface, so the sandbox and the permissions stay whole, and
there is no page to ship: declare `panels = [{ id = "main", title = "Hello" }]` and answer.

There are two ways to fill it, mixed freely in the same view:

- **ready-made components** (fields, choices, lists, tables, trees, Markdown…), already in the IDE's look;
- **free layout**: boxes styled like GPUI elements, and a canvas to draw on.

A view is JSON. In Rust, the crate `absinthe-plugin-ui` writes it for you, with GPUI's way of naming things:

```toml
[dependencies]
absinthe-plugin-ui = { git = "https://github.com/seoloon/absintheIDE" }
```

```rust
use absinthe_plugin_ui::*;

fn on_panel_message(_panel: String, message: String) -> Option<String> {
    let event = Event::parse(&message)?;
    let name = event.value("name");
    Some(view([
        div().flex_row().gap(8.).items_center()
            .child(input("name").placeholder("Your name").on_change())
            .child(button("greet", "Greet").primary())
            .into(),
        text(format!("Hello {name}")).muted(),
    ]).to_json())
}
```

`examples/plugins/ui-gallery` shows every element next to its code; `examples/plugins/notes-panel` is a real tool.
Panels need `api = "^1.1"` as soon as they use something beyond `heading`, `text`, `code`, `input`, `button`, `list`,
`row` and `separator`. Partial updates, `log` and `fill` need `api = "^1.3"`; popovers, menus, dialogs,
collapsibles, rich text, virtual lists, `on_hover` and `on_focus` need `api = "^1.4"`; secret inputs, `number`,
`date`, `color`, `combobox` and `error` need `api = "^1.5"`; `chart` needs `api = "^1.6"`; `editor` and `diff` need
`api = "^1.7"`; the panel fields, header, `context` menus and calls of [Native panels](#native-panels-18) need
`api = "^1.8"`. a `[[stack]]` needs `api = "^1.9"`. `requires = ["uv"]` (programs the user installs, checked when a project opens) needs `api = "^1.10"`. `insert-text` and a canvas with `zoom` need `api = "^1.11"`. The newest version is 1.11.

### Native panels (1.8)

A panel can sit where the IDE's own do. *Next.js routes*, in the
[official catalogue](https://github.com/seoloon/absinthe-plugins/tree/main/plugins/next-routes), is built this way.

```toml
activation = ["files-changed"]

[contributes]
panels = [{ id = "routes", title = "Routes", icon = "route", toolbar = true }]
```

- **Tool bar and left column**: the button shows and closes the panel. The user can hide or move the button.
- **Heading**: the title, then `view.header`: up to 4 buttons or menus. Their events come like any other.
- **Right-click**: `context` on a `div` or a list item takes menu entries (icons, separators, submenus). The event is
  `menu`; `key` is the entry's id, and `item` is the row's id for a list, the entry's id for a `div`.
- **Count on the icon**: `host::set_badge("routes", 3)`; 0 removes it.
- **Files changed**: with `files-changed` in `activation`, `on-event` gets `files-changed` (no file name) after files of
  the project change on disk. Wait for the changes to stop with `set_timer`, then `post_to_panel`.
- **Host calls**: `clipboard_write` (`clipboard`), `reveal(path, system)` (`editor`), `project_root`
  (`fs:project:read`).

### How it works

- When the user opens the panel (*Open panel …* in the command palette), `on-panel-message` receives the `open` event
  and returns a view.
- Every later event gets an answer: a view replaces the one shown, `none` leaves it as it is. Events arrive one at a
  time, in order; while your code works, typing and pointer moves are merged into the latest one.
- `host::post_to_panel(panel, view)` replaces the view at any time while the panel is open.
- **State** (the text of an input, a checkbox, the selected row…) is kept by the IDE under the element's `id`, across
  restarts, and sent with every event in `values`. A view that leaves the state out shows the kept one; a view that
  gives it (`value`, `checked`, `selected`) replaces it. Leave the `value` of an input or an editor out unless you
  mean to overwrite what the user wrote. An answer that arrives after they typed more does not take that back.

### Components

| Element | Fields (only `id` is required where there is one) | Sends |
|---|---|---|
| `heading`, `text` | `text`; `text` also `muted` | |
| `code` | `text`, `language` (colors it) | |
| `markdown` | `text` | |
| `input` | `id`, `value`, `placeholder`, `lines` (above 1: several), `fill` (takes the height left), `change`, `secret`, `error` | `submit` (Enter, single line), `change` (when `change` is true) |
| `button` | `id`, `label`, `icon`, `tooltip`, `primary`, `danger`, `ghost`, `disabled` | `click` |
| `checkbox`, `switch` | `id`, `label`, `checked` | `change` (`item` is `true` or `false`) |
| `radio`, `select`, `tabs` | `id`, `options`: `[{ "id", "label" }]`, `selected`; `select` also `placeholder` and `error` | `change` (`item` is the option's id) |
| `slider` | `id`, `min`, `max`, `step`, `value` | `change` when released |
| `number` | `id`, `value`, `min`, `max`, `step`, `placeholder`, `error` | `change` on Enter, on leaving the field and on each step |
| `date` | `id`, `value`, `min`, `max` (all `YYYY-MM-DD`), `placeholder`, `error` | `change` |
| `color` | `id`, `value` (`#rrggbb`), `error` | `change` |
| `combobox` | `id`, `options`, `selected`, `placeholder`, `error` | `change` (`item` is the option's id) |
| `list` | `id`, `selected`, `items`: `[{ "id", "label", "detail", "icon", "menu": ["…"] }]` | `select`, `menu` |
| `table` | `id`, `columns`, `rows`: `[{ "id", "cells" }]`, `selected` | `select` |
| `tree` | `id`, `items`: `[{ "id", "label", "icon", "open", "children" }]`, `selected` | `select`; answer with `open` changed to fold or unfold |
| `log` | `id`, `lines`, `follow` (true by default), `fill` | |
| `progress` | `value` (0 to 100) | |
| `badge` | `text`, `color` | |
| `icon` | `name` (a [Tabler icon](https://tabler.io/icons)), `size`, `color` | |
| `image` | `data` (base64), `format` (`png`, `jpeg`, `gif`, `webp`, `svg`), `width`, `height` | |
| `split` | `id`, `items` (side by side, resizable), `vertical`, `sizes` | |
| `popover` | `id`, `trigger` (a `button`), `items`, `open`, `change` | `change` when `change` is true |
| `menu` | `id`, `trigger`, `entries`: `[{ "id", "label", "icon", "danger", "disabled", "checked", "entries" }]` or `{ "separator": true }` | `menu` (`item` is the entry) |
| `dialog` | `id`, `title`, `items`, `trigger`, `open`, `change` | `change` when `change` is true |
| `collapsible` | `id`, `title`, `items`, `open`, `change` | `change` when `change` is true |
| `rich` | `id`, `spans`: `[{ "text", "color", "bg", "bold", "italic", "underline", "strikethrough", "mono", "click", "link" }]` | `click` (`item` is the span's `click`) |
| `virtual` | `id`, `row_height` (16 to 400), `rows` (elements), `fill` | what its rows send |
| `row`, `column` | `items` | |
| `chart` | `kind`, `labels`, `series`, `height`, `description`: see [Charts](#charts) | |
| `editor` | `id`, `value`, `language`, `read_only`, `change`, `height`, `fill`: see [Code editor and diff](#code-editor-and-diff) | `change` when `change` is true |
| `diff` | `id`, `before` and `after`, or `patch`; `path`, `split`, `height`, `fill` | |
| `spacer`, `separator` | | |

Up to 200 rows a `list`, `table` or `tree` is as tall as its content. Past that it scrolls by itself, 400 px high, or
over the height left with `fill: true`, and only the rows in sight are built. A `log` always scrolls by itself: it
keeps its last 10,000 lines (40,000 and 3 MiB for all the logs of a view) and stays at the end as lines arrive, unless
`follow` is false or the user scrolled up. A line too long for the panel is cut.

The `tabs` element is the bar only: show the content of the chosen tab yourself (`values[id]`, the first option until
one is chosen).

The view stays inside its panel, whatever it positions. `markdown` loads no image (use `image`), and a link in it
opens only if it is `http` or `https`, once the user has confirmed the address. The pictures of a view decode to at
most 33 million pixels together (frames included), and an SVG may not embed an image or declare entities.

### Field messages and secrets

`error: "…"` turns a field red and shows the text under it, on `input`, `number`, `date`, `color`, `select` and
`combobox`. Your code decides what is wrong and in which language (`context.locale`); send the field without `error`
to clear it. A number is given to you with a `.` and within its `min` and `max`; empty means nothing was typed.

```rust
input("token").secret().error("Token refused")
```

A `secret` input hides what is typed. What the IDE guarantees: it never writes it to disk, and it sends it in `values`
**only with `click` and `submit`** events. The view is refused if the field has a `value` other than `""` (which
empties it), `change`, `lines` above 1, `fill`, or an `id` used elsewhere. It is forgotten when the field leaves the
view or the panel closes.

What the IDE cannot guarantee is what your code does next. To keep a secret, use `host::secret_set` (the system
keychain, permission `secrets`), never `storage_set` or a file, and do not send it back in a view.

### Assembled components

The Rust SDK puts the elements together into the usual pieces. They are ordinary elements: nothing more to declare.

| Function | What it shows |
|---|---|
| `card(title, body, footer)` | A framed block; an empty title or footer is left out |
| `alert(Tone::Info, message)` | A message with the icon and color of its tone: `Info`, `Success`, `Warning`, `Danger` |
| `toolbar(items)` | Buttons side by side; a `separator()` stands upright between them |
| `accordion([collapsible(…)])` | Framed sections, any number open |
| `breadcrumb(id, choices)` | The way to where one is, each level a button |
| `pagination(id, page, pages)` | `‹ 3 / 12 ›`, pages counted from 1 |
| `steps(id, choices, current)` | The numbered steps of a task |
| `form([(label, field)], submit)` | Fields under their labels, and the button that sends them |

A click on a part of a breadcrumb, a pagination or the steps comes with the id `{id}:{part}`; `event.part(id)` gives
the part (`prev` and `next` for a pagination). Which page or step is the current one is yours to keep.

```rust
if let Some(step) = event.part("pages") { /* "prev" or "next" */ }
view([breadcrumb("path", [choice("src", "src")]), pagination("pages", 3, 12)]);
```

### Keyboard

A panel works without a mouse, with nothing to declare. **Tab** goes through fields, buttons (the triggers of menus,
popovers and dialogs included), tabs, folding titles and boxes with `click: true`, outlining the one it is on; **Enter**
or **Space** presses it. Enter in a single line field sends `submit`. An open dialog keeps Tab inside it, **Escape**
closes it or the popover, and the focus goes back where it was. The arrows move through an open menu. The rows of a
`list`, `table` or `tree` and the links of a `rich` text are not reached by Tab: give what matters a button too.

### Charts

`chart(kind, labels, series)` is drawn by the IDE: as wide as what holds it, in the theme's colors, numbers written as
the user's language does, with a tooltip under the pointer. It needs `api = "^1.6"`.

```rust
chart(ChartKind::Line, ["Mon", "Tue"], [series("Passed", [12., 18.]), series("Failed", [3., 1.]).color("danger")])
    .height(160.)
    .description("Test results of the week");
```

| Kind | Series |
|---|---|
| `Line`, `Area` | 1 to 5 |
| `Bar`, `Pie`, `Donut` | 1 |

Every series has one value per label. 500 labels at most, finite values within ±1e15, none below zero on a pie or a
donut, `height` from 80 to 600 pixels (200 by default). A view that breaks one of these is refused. A chart takes no
event, and cannot be in a virtual list's row. `description` is what screen readers say (the series' names otherwise).

### Code editor and diff

Both need `api = "^1.7"`.

```rust
editor("source").value(text).language("rust").on_change().height(240.);
editor("shown").value(text).language("json").read_only();
diff("changes", before, after).path("src/main.rs").split();
patch_diff("review", output_of_git_diff).fill();
```

`editor` is the IDE's code editor: highlighting, line numbers, search. Its text is in `values`, like an input's, and is
kept on disk; `on_change` sends a `change` event as the user types. 256 KiB at most: a longer `value` is refused with
the view, and typing past it does nothing. It has no completion or diagnostics.

`diff` compares two texts, or shows a `patch_diff` as `git diff` writes it, read only, side by side with `.split()`.
`path` names the file and picks its highlighting. 256 KiB for each text, 512 KiB for a patch.

4 editors and 4 diffs at most in a view, 80 to 800 pixels high (300 by default), and not in a virtual list's row.

### Popovers, menus, dialogs and folding

Opening, closing and folding happen in the IDE, without a call to your code; set `change: true` to be told.

```rust
popover("more", button("more-button", "").icon("dots"), [button("rename", "Rename").ghost()]);
menu("file", button("file-button", "File"), [entry("new", "New"), separator_entry(), entry("delete", "Delete").danger()]);
dialog("confirm", "Delete the file?", [row([spacer(), button("yes", "Delete").danger()])]).with_trigger(button("ask", "Delete…"));
collapsible("net", "Network", [input("host"), input("port")]);
```

- A dialog covers the window, under a line naming your extension. The user can always close it (×, Escape, a click
  outside). One shows at a time, and it closes when its panel is hidden.
- `open: true` only opens in the answer to something the user did (a click, a choice, a key, typing); from a timer or
  `post_to_panel` it opens nothing, nor in the answer to the `change` of a closing: what the user closed stays closed.
  `open: false` always closes. A collapsible takes `open` at any time.
- Give `open` only when you mean it: it is a state like `checked`, so a view that keeps `.open(true)` after the user
  closed the dialog opens it again at their next gesture.
- A popover or a dialog holds neither another popover nor a dialog; menus and drop-downs are fine.

### Rich text and virtual lists

```rust
rich([span("3 errors").color("danger").click("errors"), span(" in "), span("main.rs").mono()]).id("summary");
virtual_list("hits", 28., results.iter().map(row_of)).fill();
```

A `link` is a web address, shown to the user before it opens. A `virtual` list builds only the rows in sight, each
`row_height` px high, 400 px in all or what is left with `fill`. A row holds `div`, `row`, `column`, `text`,
`heading`, `rich`, `badge`, `icon`, `button`, `checkbox`, `switch`, `progress`, `menu`, `spacer` and `separator`; give
the buttons of each row their own `id`.

### Free layout

A `div` is a box. Its `style` names GPUI's ideas; every field is optional.

| Group | Fields |
|---|---|
| layout | `direction` (`row`, `column` by default), `wrap`, `grow`, `shrink`, `gap`, `columns` (a grid), `align`, `justify`, `overflow` (`scroll`, `hidden`) |
| space and size | `padding`, `padding_x`, `padding_y`, `margin`, `margin_x`, `margin_y`, `width`, `height`, `min_width`, `min_height`, `max_width`, `max_height` (pixels, `"full"` or `"50%"`) |
| look | `bg`, `color`, `border`, `border_color`, `radius`, `shadow`, `opacity`, `cursor` |
| text | `font_size`, `line_height`, `weight`, `mono`, `italic`, `underline`, `strikethrough`, `truncate` |
| place | `position` (`absolute`), `top`, `left`, `right`, `bottom` |

Colors are the theme's (`background`, `surface`, `hover`, `border`, `foreground`, `muted`, `accent`, `on-accent`,
`danger`, `success`, `warning`), so a panel follows the user's theme; `#rrggbb` and `#rrggbbaa` work too.

`hover` is a second style (`bg`, `color`, `border_color`, `opacity`, `underline`) applied under the pointer, without
asking your code. What a box answers to (all but `tooltip` and `drag` need an `id`):

| Field | Event |
|---|---|
| `click: true` | `click` |
| `keys: ["enter", "secondary-s"]` | `key` (`key` is the entry), once the box was clicked; `secondary` is Cmd on macOS, Ctrl elsewhere |
| `menu: ["Rename", "Delete"]` | `menu` (`index`), on right click |
| `drag: "text it carries"` | |
| `drop: true` | `drop` (`item` is the carried text) |
| `tooltip: "…"` | |
| `on_hover: true` | `hover` (`item` is `enter` or `leave`; waiting ones are merged) |
| `on_focus: true` | `focus`, `blur` |

The view itself takes a `style` too (by default a scrolling column, 16 px of padding, 12 px apart).

A `canvas` (`width`, `height`, `shapes`) draws from its top left corner: `rect` (`x`, `y`, `w`, `h`, `color`,
`radius`), `circle` (`x`, `y`, `r`, `color`), `path` (`points`, `color`, `width`, `closed` to fill) and `text` (`x`,
`y`, `text`, `color`, `size`). With `pointer: true` it sends `pointer` events: `item` is `down`, `move` (while pressed)
or `up`, with `x` and `y`. With `zoom: true` (`api = "^1.11"`) it takes the space left in the view, the wheel zooms
about the cursor and a drag moves the drawing, which starts fitted; `pointer` then only sends `up` for a click, in the
drawing's own coordinates. Give the view `overflow: "hidden"` so that it does not scroll.

### Partial updates

Sending the whole view for every change is fine for a form, not for a large table or a console. In Rust, keep one
`Panel` per panel and let it send what changed:

```rust
static PANEL: std::sync::Mutex<Panel> = std::sync::Mutex::new(Panel::new());

fn on_panel_message(_panel: String, message: String) -> Option<String> {
    let event = Event::parse(&message)?;
    // Build the whole view as before: a whole one goes at `open`, then only the differences.
    Some(PANEL.lock().unwrap().answer(view_of(&event), &event))
}
```

`panel.update(view)` does the same for `post_to_panel`, and `panel.append("console", lines)` adds lines to a log
without building the view again. Elements are compared rank by rank: one inserted in the middle of a column sends the
following ones again.

In another language, give the whole view a `rev` number, then send updates naming the `rev` they change (`base`) and
the one they make:

```json
{"base":7,"rev":8,"patch":[
  {"op":"replace","at":[0,2],"node":{"type":"text","text":"Ready"}},
  {"op":"insert","at":[1,0],"node":{"type":"separator"}},
  {"op":"remove","at":[3]},
  {"op":"append","id":"console","lines":["done"]}
]}
```

`at` holds the ranks from the root, through `div`, `row`, `column`, `split`, `popover`, `dialog`, `collapsible` (their
`items`) and `virtual` (its `rows`); operations apply one after the other. `append` takes `lines` for a `log`, `rows`
for a `table`, `items` for a `list`, `nodes` for a `virtual` list. An update whose `base` is not the shown
`rev`, or that does not fit, changes nothing: the panel sends `open` again, and you answer with a whole view. A patch
holds 5,000 operations at most, and `post_to_panel` drops a message over 1 MiB.

### Events

```json
{"event":"menu","id":"notes","item":"3","index":0,"values":{"note3":"…"},
 "context":{"locale":"fr","dark":true,"project":"my-app","project_key":"9f2c…"}}
```

`event` is `open`, `click`, `change`, `submit`, `select`, `menu`, `key`, `drop`, `pointer`, `hover`, `focus` or `blur`. `context` gives the IDE's
language and theme, the project's folder name and a key that tells projects apart without giving their path: use it to
keep data per project. In Rust, `Event::parse`, `event.is("click", "new")`, `event.value("name")`.

### Limits

A view is refused (the panel shows one error line, the plugin's log says why) when it holds an unknown element or
field, more than 5,000 elements drawn at once (list items, table cells, options and points count; a long list, table,
tree or log counts 50; a virtual list 50 times its largest row), more than 50,000 with the rows of the long ones,
more than 16 levels, more than 4 MiB, more than 4 editors or 4 diffs, or a box that sends events without an `id`. What a closed popover, dialog or
collapsible holds counts too. A menu holds 100 entries (submenus included), a rich text 1,000 spans. Every change
goes through your code: fine for tools, consoles and dashboards; not for games or smooth animation.

### A to-do list

```rust
fn view_of(todos: &[String]) -> String {
    let items = todos.iter().enumerate().map(|(i, t)| item(i.to_string(), t).menu(["Done"]));
    view([
        heading("To do"),
        row([input("new").value("").placeholder("Add…"), button("add", "Add").primary()]),
        list("todos", items),
    ])
    .to_json()
}

fn load() -> Vec<String> {
    host::storage_get("todos").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn on_panel_message(_panel: String, message: String) -> Option<String> {
    let e = Event::parse(&message)?;
    let mut todos = load();
    match (e.event.as_str(), e.id.as_str()) {
        ("open", _) => {}
        ("click", "add") | ("submit", "new") => {
            let text = e.value("new").trim().to_string();
            if text.is_empty() {
                return None;
            }
            todos.push(text);
        }
        ("menu", "todos") => {
            let i: usize = e.item.parse().ok()?;
            if i < todos.len() {
                todos.remove(i);
            }
        }
        _ => return None,
    }
    let _ = host::storage_set("todos", Some(&serde_json::to_string(&todos).ok()?));
    Some(view_of(&todos))
}
```

`.value("")` on the input clears it after *Add*.

## Develop, test, debug

1. Make the folder, then *Settings › Plugins › Load a folder (development)*. A manifest that cannot be read is
   reported on the same page, with the plugin and the file.
2. Restart the app after changing `languages.toml`, a grammar, a snippet file or an icon. Code (`plugin.wasm`) and
   permissions are read again by *Re-enable* or the next launch; debuggers at each launch.
3. Read the log: *Settings › Plugins › Log*. `host::log` writes there, so do refusals, limits hit and panel errors.
4. Pack: `cargo run -p absinthe-plugins --bin absinthe-plugin -- pack path/to/plugin` writes a `.absplugin`.

| Symptom | Cause |
|---|---|
| the plugin is not listed, or an error names a key | unknown key or invalid value in `absinthe-plugin.toml`; a command id not starting with the plugin id; a path leaving the folder |
| the language has no colours | `highlight` names a grammar the IDE lacks; the `grammar` file has a YAML error; the extension belongs to a built-in language; you did not restart |
| the language appears but there are no completions | the server is not on the `PATH`, `command` is not in `permissions.process`, the project is not trusted, no `root_markers` file found |
| `Ctrl+/` does nothing | no `comment` for the language |
| a snippet does not appear | `language` in the manifest is not the language `id`; the prefix is typed in another language's file; no restart |
| the shortcut does nothing | refused (`Ctrl+Alt`, a bare key) or shadowed by a built-in one: it is listed under the plugin in *Settings › Plugins* |
| the command is missing from a menu | the `when` language does not match; the entry is for a folder |
| `denied` from a host function | a permission is missing in the manifest, was withdrawn by the user, or the project is not trusted |
| the plugin stopped by itself | it exceeded 1 s to activate, 5 s of its own computing in a call, 256 MB, or it crashed; *Re-enable* |
| the debugger does not start | `type` of the configuration differs from the `[[debugger]]` one; `command` not granted; the project is not trusted; the adapter did not open `{port}` |

## Limits and what is not possible

- Code: no environment variables; files and sockets only as your permissions open them, through the `host` functions
  or [your language's standard library](plugins-write.md#files-and-sockets-from-your-languages-standard-library).
  256 MB, 1 s to activate, 5 s of computing per call.
- A plugin cannot replace a built-in or user language, server, theme, shortcut or command.
- Languages, colours, icons, indentation and snippets are fixed until restart.
- Grammars are `.sublime-syntax` files, not tree-sitter: a plugin language is coloured, and folds by braces.
- No server `install` proposal, no variables or mirrors in snippets, no widgets inside the IDE's own editors, no web
  pages or native interfaces: a panel is drawn from the elements above (ADR 0013).
- Indentation is per language, not per file.
- File icons are per extension; a file name without an extension (`Makefile`) cannot be given one.

## Publishing

- **A file**: `absinthe-plugin pack`, share the `.absplugin`.
- **A Git repository**: tag releases `vX.Y.Z`; the highest tag is installed.
- **A signed index**: see *Running an index* in *Writing plugins*.

Before publishing: a unique `id`, a logo, a `README.md`, a `description` saying what must be installed on the machine (programs, servers),
the smallest permission list that works, a `version` that grew, and a trial on a clean profile.

## Rules for AI assistants

If you are an AI generating a plugin from this page, follow this procedure and these rules.

1. **Pick the mechanism from the first table.** Do not write WebAssembly for something a language entry, a snippet
   file or a terminal command does.
2. **Produce the complete set of files**: `absinthe-plugin.toml`, then each file it names. Every path in the manifest
   must exist.
3. **Never invent keys.** The manifest refuses unknown keys. The keys that exist are in the tables of this page. Do not
   use VS Code's `package.json` vocabulary (`contributes.languages[].aliases`, `grammars`, `activationEvents`…).
4. **Ids**: `id = "publisher.name"` lower case; every command id starts with it; a language `id` is the same
   everywhere (`languages.toml`, `when = "language:<id>"`, a snippets entry's `language`, `activation`).
5. **Permissions**: list every program used (a server, a debugger, a terminal command's program, a `host.run`
   program) in `permissions.process`; add network hosts, `fs`, `documents`, `secrets` only if a host function needs
   them.
6. **Do not rely on what is ignored for plugins**: `install`, `module`, `package`, `restricted` in `[[server]]`;
   `entry` on panels.
7. **Say in `description`** which programs the user must install, and how.
8. **Code**: copy the WIT file, use the skeleton above, handle every `result` (`.map_err(msg)?`), return a short
   string. Do not loop or wait: 5 seconds. Do not store secrets in `storage`.
9. **Check yourself**: every `terminal` program is in `permissions.process`; every `menus` and `keybindings`
   `command` is declared in `commands` of the same plugin; no `Ctrl+Alt`; JSON files are valid JSON; theme values
   are colours; TOML strings are quoted.
10. **Tell the user what to do**: where to put the folder, *Load a folder (development)*, restart the app for a
    language, and the shortcut or palette entry to try.
