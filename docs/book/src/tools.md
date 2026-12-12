# Dependencies, Docker, databases, SSH

## Dependencies

`Ctrl+Shift+J` lists what the project uses, for Cargo, npm, pnpm, yarn, bun and uv. *Check for updates* asks the package
registries for newer versions and known security problems; nothing is asked before you click. Adding, updating or removing
a package types the command in a terminal, after showing it to you.

## Docker

`Ctrl+Shift+O` shows the containers, images, volumes and networks, and the Compose files of the project. Follow logs, open
a terminal in a container, open its port in your browser, start or stop a Compose project. The first time you start a
Compose file on this computer, you are shown what it contains.

Docker itself must be installed. The panel can open the installer's command in a terminal for you.

## Databases

`Ctrl+Shift+D` connects to PostgreSQL, MySQL, MariaDB, SQLite and Redis. Absinthe proposes the connections it finds in your
project's `.env` and Compose files. Passwords are kept in your system's keychain.

- Browse the tables, look at their structure, copy their definition.
- The **SQL console** runs the statement under the cursor (`Ctrl+Enter`) or the whole script (`Ctrl+Shift+Enter`).
  Results can be sorted, copied and exported to a file.
- The **Redis console** takes commands; keys are in the browser beside it.
- A connection marked *Production* asks before every write. A *Read only* connection refuses them, on the server too.
- *Create a test database* starts a temporary one in Docker and can write its address to your `.env.local`. It is deleted
  when the project closes, unless you make it persistent.

## Projects over SSH

*Connect over SSH*, on the home screen, opens a folder of another computer. Hosts come from your `~/.ssh/config`. The
first time, you are asked to compare the server's fingerprint. Files, search, Git, terminals and language servers then
work on the remote computer.

The status bar shows the connection. Click it to see the hosts, their listening ports and processes, and to forward a port
to your computer. Databases can also go through a connected host.
