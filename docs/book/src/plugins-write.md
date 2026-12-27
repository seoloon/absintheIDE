# Writing plugins

A plugin is a folder with an `absinthe-plugin.toml`. This page is the short tour; the [Plugin development
guide](plugins-guide.md) has every field and many complete recipes. Six working examples are in `examples/plugins/`:

| Example | Shows |
|---|---|
| `night-theme` | a theme, no code |
| `lua-language` | a language, its server installed as a tool, a terminal command, a menu entry and a shortcut |
| `word-count` | WebAssembly code reading the current document |
| `notes-panel` | a panel used for real: notes per project, Markdown preview |
| `ui-gallery` | every panel element: components, charts, code editor and diff, free layout |
| `runner` | background programs, timers, a connection, problems, the status bar, a setting |

## Manifest

```toml
id = "yourname.hello"        # publisher.name, [a-z0-9-]
name = "Hello"
version = "1.0.0"
publisher = "Your name"
description = "…"            # optional, like license and repository
api = "^1.2"                 # plugin API version (1.2: background programs, timers, more events)
wasm = "plugin.wasm"         # only if the plugin has code
activation = ["language:lua"] # which documents' events your code receives (see Events)

[dependencies]               # optional, other plugins
"someone.base" = "^1.0"

[permissions]                # ask for what you use, nothing more; each one may be refused
process = ["lua"]            # program names found on the PATH
network = ["api.example.com"]# exact HTTPS hosts, redirects are not followed; "localhost": this computer
fs = ["project:read"]        # "project:write", "home:read|write", "any:read|write"
documents = ["read"]         # and "write"
secrets = true               # your own entries in the system keychain
editor = true                # open files, read the active file's name and the selection
diagnostics = true           # list problems
status-bar = true            # texts in the status bar
git = true                   # run Git in the project
terminal = true              # type in the terminals you open
tools = true                 # install and run the [[tool]]s below
# full = true                # everything, like an installed program; the user may refuse it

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

[[setting]]                  # optional, shown on your plugin's page
id = "port"
type = "number"              # bool, string, number or choice (with choices = ["a", "b"])
default = 30120
title = "Port"
title_fr = "Port"            # optional, like description and description_fr
description = "The port to listen to."
```

Unknown keys are refused. Command ids start with your plugin id.

## What you can contribute without code

- **Themes**: a JSON object of CSS variables whose values are colours only: the interface (`--color-bg`,
  `--color-surface`, `--color-text`, `--color-accent`…), the editor, the syntax and the terminal, dark or light
  (`kind`). [The full list](plugins-guide.md#every-colour-a-theme-may-set).
- **Languages**: `languages.toml`, with `[[language]]` and `[[server]]` entries. A plugin cannot replace a built-in
  or user entry.
  - `[[language]]`: `id`, `extensions`, and optionally `name` (status bar), `comment` (the line comment token of
    Ctrl+/), `highlight` (the name of one of the editor's grammars: `lua`, `php`, `zig`… about 200 are built in) or
    `grammar` (a `.sublime-syntax` file of the plugin, for a language the editor does not know). A name or a grammar
    the editor cannot use leaves the file uncoloured.
    `icon` (the name of one of the IDE's Tabler icons, e.g. `file-code`) or `icon_file` (an `.svg` of the plugin,
    64 KB at most, self-contained: no `<image>`, `href` or external `url()`) is the file's icon in the tree and the tabs. `tab_size` (1 to 16) and `hard_tabs` set how Tab
    indents; the status bar shows it.
  - `[[debugger]]`: a debug adapter. `type` is the `type` of the configurations of `.absinthe/launch.toml` that use
    it, `command` (listed in `permissions.process`) and `args` start it (`{port}` is the port it listens on when
    `tcp = true`; otherwise it talks on stdin / stdout), `extensions` lists the files whose breakpoints it takes. It
    never replaces `lldb`, `node` or `chrome`. The user still approves each configuration before it runs.
  - `[[server]]`: `id`, `command`, `args`, `languages`, `root_markers`. `command` must be listed in
    `permissions.process` (a `[[server]]` or a `[[debugger]]` may say `tool = "<id>"` instead, see [Tools](#tools-12)); an `install` command on a `[[server]]` is ignored (the only install command a plugin can propose is a stack tool's, below).
    Completion, hover, go to definition, diagnostics, quick fixes and **formatting** come from the server.
  - `[[stack]]` (1.9): what the project analysis (the home screen, « Detected project » under the explorer) also looks
    for. Only files are read; no plugin code runs, so it applies in restricted mode too.

    ```toml
    [[stack]]
    id = "lua"                                  # a built-in id (rust, python…) wins over yours
    label = "Lua"
    color = "#6b7fd7"                           # optional, hex: the explorer's chip
    files = ["*.lua", ".luarc.json", "*.rockspec"]   # one is enough
    version = [{ file = ".lua-version", regex = "([0-9.]+)" }]   # a root file, 256 KB at most; the first group

    [[stack.package_manager]]
    name = "luarocks"
    files = ["*.rockspec"]
    lockfiles = ["luarocks.lock"]

    [[stack.script]]
    when = "main.lua"
    run = ["lua", "main.lua"]                   # the program, then its arguments

    [[stack.tool]]
    program = "luarocks"
    label = "LuaRocks"
    install = { macos = ["brew", "install", "luarocks"] }    # windows, macos, linux
    ```

    A pattern is an exact file name or `*.ext`, looked for in the root and two folders down (dependencies and build
    folders skipped); a manager and a script count once per folder where they are found, and the script runs there.
    The program of `run` and of `install` must be in `permissions.process`. Each argument is passed as one word, never
    as a line of shell. Running a script still needs a trusted project, and an install command is shown and confirmed.
  - Run and test: a command with a menu entry `when = "language:<id>"` runs a terminal command.
- **Snippets**: the VS Code snippet file format (`prefix`, `body`, `description`). They appear in the completion list
  of the language while its prefix is typed. Tab stops work: after inserting, `$1` (or `${1:name}`, selected) is
  active, Tab goes to the next one and `$0` ends it. Variables (`$TM_FILENAME`) and mirrored stops are not supported.
  A language, its colours, its server and its snippets are read when the app starts (a stack at each analysis); a debugger is read at each launch.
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

A plugin that only answers commands and events uses the `plugin` world. One that runs programs in the background,
keeps connections or sets timers uses `plugin-v2` (`wit_bindgen::generate!({ world: "plugin-v2", … })`), which adds
five exports, and declares `api = "^1.2"`. A plugin built for 1.0 keeps working unchanged. A panel that sends partial
updates or uses a `log` declares `api = "^1.3"`; popovers, menus, dialogs, collapsibles, rich text, virtual lists and
hover or focus events need `api = "^1.4"`; secret inputs, `number`, `date`, `color`, `combobox` and field errors need
`api = "^1.5"`; charts need `"^1.6"`, the code editor and the diff `"^1.7"` (see [Panels](plugins-guide.md#panels)). The
native panels (the panel fields, header, context menus and calls) `"^1.8"`, `[[stack]]` `"^1.9"`, `requires`
`"^1.10"`, and `insert-text` and a zoomable canvas `"^1.11"`. The newest version is 1.11.

Limits: no environment variables, and files and sockets only as your permissions open them (see *Files and sockets
from your language's standard library*); 256 MB of memory;
1 second to activate and 5 seconds per call of your own computing (time spent waiting for the IDE or the user is not
counted). A plugin that exceeds them is stopped until *Re-enable* or the next start. Writing under `.git`,
`.absinthe`, `.vscode` and `.husky` is refused.

### Lifetime

Your code runs once per project: every window of the project shares it, and it stops when the project's last window
closes, with its programs and timers. Changing its permissions or updating it restarts only your plugin. When the user
turns it off, changes its permissions or changes the project's trust, the call it is in ends at once: the program it waits
for is stopped, a question it asked leaves the screen. A plugin that crashes is stopped and named to the user, with its programs.

### Events

`on-event` receives, with the project-relative path:

| Event | When |
|---|---|
| `document-opened`, `document-saved`, `document-closed` | a document of the project (`document-saved` also after each automatic save) |
| `document-changed` | its text changed; while your code is busy, changes are merged into one event |
| `active-editor-changed` | another editor came to the front |
| `selection-changed` | the cursor or selection moved; `selection()` gives the selected text |
| `project-opened`, `project-closed` | the project's first window opened, its last closed (empty path) |
| `settings-changed` | the user changed a setting of the IDE, or one of yours (empty path) |

Your `activation` list says which: `language:<id>` and `file:*.<ext>` for the documents they match, `startup` for all
documents, `project-opened` to start with the project, `*` for everything. What arrives while your code is busy waits
for it, the same event only once. A change of your own settings always reaches you.

### Background programs (1.2)

`spawn(program, args, cwd, env)` starts a program and returns its id at once; its output reaches
`on-process-output(id, stderr, data)` as it comes (pieces that arrive while you are busy are joined), then
`on-process-exit(id, code)`. `write-stdin` sends it input (1 MiB at most at once; empty closes it), `kill` ends it. Up to
16 run at once; they end with your plugin. `env` needs full access.

What may be started: a program of the `PATH` your manifest names (`process = ["fxserver"]`), a program the user picked
for you, or anything with full access; never in a project the user has not trusted. `pick-program(title)` opens a file
dialog: the file the user chooses is yours to start from then on, until they take it back on your page. A file inside
the project, or an interpreter (`cmd`, `powershell`, `python`, `node`…), still needs full access: you could change what
it runs. `run` still runs a program to its end and returns its output.

### Timers (1.2)

`set-timer(id, ms, repeat)` calls `on-timer(id)` after `ms` milliseconds (10 at least), again every `ms` if `repeat`;
the same id replaces the timer, `clear-timer(id)` stops it. Up to 64; a tick that waits while you are busy is not
repeated. `examples/plugins/runner` uses both: it starts a program you pick and logs how long it has run.

### Connections (1.2)

`connect(protocol, host, port)` opens a TCP or UDP connection and returns its id; what arrives reaches
`on-socket-data(id, data)` as it comes, and `on-socket-closed(id)` tells you it ended (the other end closed it, it
failed, or you called `close`). TCP pieces that arrive while you are busy are joined; UDP datagrams are handed over one
by one. `send(id, data)` writes (1 MiB at most at once; a UDP datagram that cannot go is lost, as UDP's are). Up to 16
connections are open at once, 10 seconds to connect, and they close with your plugin.

`localhost`, `127.0.0.1` and `::1` need `network = ["localhost"]`; another host needs its name in `network`; full access
reaches anything. A name is a host on the Internet: if its DNS answers this computer (`127.0.0.1`) it still needs
`localhost`, and if it answers an address of the local network (`192.168.…`, `10.…`, a router, a cloud's metadata
service) it is refused; to reach a machine of the local network, ask for its address (`network = ["192.168.1.10"]`),
which is what the user reads. `examples/plugins/runner` connects to a local port and logs what comes.

`close` lets what you sent go first, then ends the connection; a write the other end does not take for 10 seconds ends
it too.

`fetch` follows the same rule, and also takes plain `http://` to this computer with `localhost`, and any `http://` with
full access.

### Editor and IDE (1.2)

Paths are relative to the project; lines and characters start at 0.

**Show a file** (`editor`). It must exist, inside the project.

```rust
host::open_file("src/main.rs", 2, 0)?; // line 3
```

**Ask the user** (no permission). The dialog names your plugin, and can always be closed: that is `none`.

```rust
let choice = host::ask("Restart the server?", &["Restart".into(), "Later".into()])?; // two buttons at most; none: « OK »
let name = host::prompt("Name of the resource", "my-resource", "");                  // a line of text
```

**List problems** (`diagnostics`). Each call replaces what you said of that file, an empty list clears it,
`clear-diagnostics` clears every file. 1000 a file at most. They go when your plugin stops.

```rust
let problem = Diagnostic { start_line: 2, start_character: 0, end_line: 2, end_character: 4, severity: Severity::Error, message: "boom".into(), code: None };
host::publish_diagnostics("src/main.rs", &[problem])?;
```

**Show a state** (`status-bar`). 64 characters, 8 items at most; the same id replaces, `clear-status` removes. A click runs
the command you name, which must be one of yours, with its full id.

```rust
host::set_status("conn", "Server: on", Some("Connected to port 30120"), Some("yourname.hello.connect"))?;
```

**Run Git** (`git`). The Git the IDE uses, at the project's root, in a trusted project only. Nobody can answer it: it never
asks for a password and opens no editor.

```rust
let status = host::git(&["status".into(), "--porcelain".into()], 10_000)?; // status.stdout, status.code
```

**Type in a terminal** (`terminal`, and `process` for the program). `terminal-open` waits until the command is typed and
returns an id, yours only: you cannot type in the user's own terminals. `\n` is the Enter key. 16 open at most; a project
that is not trusted gets none.

```rust
let shell = host::terminal_open("fxserver", &[])?;
host::terminal_send(shell, "restart my-resource\n")?;
```

**Read your settings** (no permission). `setting-get("port")` gives the text of the value, `"30120"` or `"true"`, your
default until the user changes it. Changing one does not restart your plugin: it receives the event `settings-changed`.

`examples/plugins/runner` uses most of them: its port is a setting, the status bar shows the connection, and the errors the
server says become problems.

### Files and sockets from your language's standard library

Your permissions also open folders and sockets to your own code, through WASI: `std::fs`, `std::net` and their kind in
other languages work there.

| Path | Opened by | Mode |
|---|---|---|
| `/project` | `fs:project:read` or `fs:project:write` | read-only, always: write with `write-file`, which keeps `.git` and the like out of reach |
| `/home` | `fs:home:read`, `fs:home:write` | your personal folder, read-only or writable |
| `/disk/c`, `/disk/d`… (Windows), `/disk` (elsewhere) | `fs:any:read`, `fs:any:write` | every disk, read-only or writable |

Full access opens `/home` and every disk writable (`/project` stays read-only). Sockets reach this computer with
`localhost`, anything with full access; names are resolved with full access only, since a lookup sends the name out:
with `localhost`, use `127.0.0.1`. A read that blocks is not interrupted: your plugin waits as long as the other end
does, and nothing else reaches it meanwhile. Keep anything that may wait (a server that answers late, a connection that
lasts) on `connect`.

### Tools (1.2)

A language server, a debug adapter or a companion program of your own, declared in the manifest. It needs `tools`, which
runs native code outside the sandbox.

```toml
[[tool]]
id = "lua-language-server"
version = "3.19.4"
[tool.windows-x64]             # also macos-arm64, macos-x64, linux-x64, linux-arm64
url = "https://github.com/…/lua-language-server-3.19.4-win32-x64.zip"
sha256 = "…"                   # of that file
size = 4504607                 # in bytes: shown to the user, and the most that is downloaded
program = "bin/lua-language-server.exe"   # in the archive
[tool.macos-arm64]
path = "tools/my-server"       # or a program shipped in your package: nothing to download
```

Archives are `.zip` or `.tar.gz`, HTTPS only, without links. Absinthe asks the user before each download; after a
refusal it asks again only when they do something (running one of your commands, or *Install* in *Settings › Modules*,
where your downloaded tools are listed). Nothing is installed or started in a project that is not trusted.

When an update of your plugin declares another version, the one installed keeps running your language server and
debugger until the user accepts the new one. `tool-path`, `run` and `spawn` only take the declared version.

- `[[server]]` and `[[debugger]]`: `tool = "lua-language-server"` instead of `command`.
- `run`, `spawn`, `open-terminal` and `terminal-open`: give the tool's id as the program.
- A `terminal` command of the manifest whose program is the tool's id runs the installed tool, or the `PATH`'s program
  until it is installed.
- `install-tool(id)` installs it ahead of time; `tool-path(id)` says where it is, `none` until then.

## Panels

A panel is described by your code and drawn by the IDE with its own GPUI: ready-made components (fields, lists,
tables, trees, charts, a code editor, a diff, Markdown…), or a free layout of boxes styled like GPUI elements, with a
canvas. It opens in a tab and works with the keyboard. The Rust crate `absinthe-plugin-ui` writes the views. Everything is in the guide: [Panels](plugins-guide.md#panels).

## Logo and page

`icon = "icon.svg"` in the manifest and a `README.md` beside it give the plugin its logo and its page in
*Settings › Plugins* and in the catalogue: [the rules](plugins-guide.md#the-logo-and-the-page).

## Trying and sharing

What your code logs, what it was refused and why it stopped are in its log: *Settings › Plugins › Log*.

## The official catalogue

Absinthe ships with the author's official personal catalogue enabled by
default:
`https://raw.githubusercontent.com/seoloon/absinthe-plugins/main/index.json`.
The repository is public but contains only official plugins developed by the
author; it is not a community catalogue. Its Minisign public key is pinned in
the application, and the catalogue may start empty.

The repository workflow is local: keep the private key outside Git, create a
GitHub Release asset for each `<id>-<version>`, add the asset to `index.json`,
sign the index, and review the result before pushing it.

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
