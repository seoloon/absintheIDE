# Runner

Runs a program you choose, in the background, from your project's folder.

- **Runner: run a program…** asks you for the program. Choosing it is what lets Runner start it: no other permission.
- Its output goes to the plugin's log; you are told when it ends.
- **Runner: stop** ends it. It also ends when you close the project.

You can take a chosen program back on Runner's page, in Settings.

- **Runner: connect to a local port…** connects to port 30120, 8080 or 3000 of this computer and logs what comes; you are
  told when the connection closes. This is what the `network:localhost` permission is for: refuse it on Runner's page
  and the command says so.
