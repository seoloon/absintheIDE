# Runner

Runs a program you choose, in the background, from your project's folder.

- **Runner: run a program…** asks you for the program. Choosing it is what lets Runner start it: no other permission.
- Its output goes to the plugin's log; you are told when it ends.
- **Runner: stop** ends it. It also ends when you close the project.

You can take a chosen program back on Runner's page, in Settings.

- **Runner: connect to its port** connects to a port of this computer (30120, changed under *Settings* on Runner's page)
  and logs what comes. The status bar shows the port while it is connected: click it to connect again. You are told when
  the connection closes.
- A line `ERROR src/main.rs:3 message` becomes a problem of that file, and Runner offers to open the first one.

Each permission is for one of these: `network:localhost` to connect, `status-bar`, `diagnostics` and `editor` for the rest.
Refuse one on Runner's page and the others still work.
