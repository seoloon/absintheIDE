# Configuration files

Absinthe works without any of these files. They are plain text: edit them with anything.

## In a project

They live in the project's `.absinthe` folder, so they can be committed and shared. What they run asks for your approval
the first time, and again when it changes.

### `run.toml`: run configurations

```toml
[[run]]
name = "API"
command = "cargo run -p api"     # one line, for the terminal's shell
cwd = "server"                   # optional, from the project's root
env = { RUST_LOG = "debug" }     # optional
debug = "api"                    # optional, a configuration of launch.toml
```

### `launch.toml`: debug configurations

```toml
[[configuration]]
name = "api"
type = "lldb"                    # lldb (Rust, native code), node or chrome
request = "launch"               # or "attach"
program = "${workspaceFolder}/target/debug/api"
args = ["--port", "8080"]
cwd = "${workspaceFolder}"

[[configuration]]
name = "server"
type = "node"
request = "attach"
port = 9229
```

The other options are passed to the debugger as they are written.

### `mcp.toml`: MCP servers of the project

```toml
[[server]]
name = "docs"
url = "https://example.com/mcp"

[[server]]
name = "files"
command = "npx"
args = ["-y", "some-mcp-server"]
env = { TOKEN = { secret = "mcp:files:TOKEN" } }   # kept in the keychain
```

## Yours

They are in Absinthe's data folder: `%APPDATA%\com.seoloon.absinthe` on Windows,
`~/Library/Application Support/com.seoloon.absinthe` on macOS.

| File | Holds |
|---|---|
| `keybindings.json` | the shortcuts you changed: `{"save": "Ctrl+Shift+S", "problems": ""}` (empty: disabled) |
| `languages.toml` | languages and language servers you add or change |
| `agents.toml` | agents you add or change |
| `mcp.toml` | your MCP servers, in the format above |
| `agent-rules.toml` | what agents may do in every project |

### Adding a language server

```toml
[[language]]
id = "lua"
extensions = ["lua"]

[[server]]
id = "lua-ls"
command = "lua-language-server"
languages = ["lua"]
root_markers = [".luarc.json", ".git"]
```

Using the `id` of a built-in entry replaces it, and `enabled = false` turns it off. New languages apply at the next start.

### Adding an agent

Any agent that speaks the [Agent Client Protocol](https://agentclientprotocol.com) can be added:

```toml
[[agent]]
id = "my-agent"
name = "My agent"
launch = { type = "native", command = "my-agent", args = ["acp"] }
```
