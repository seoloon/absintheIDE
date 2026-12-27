# Privacy

Absinthe has no telemetry, no account, and sends no crash report.

On its own it makes one kind of request: the **update check**, once a day, to GitHub, for the IDE and for the official
plugin catalogue, and to the plugin indexes you added. You can turn it off in *Settings › Updates*. If you set *Look for new remote commits* for Git, it also fetches your repositories.

If you turn on *Show my activity on Discord*, Absinthe gives the name of your project and the language of your file to
the Discord app on your computer, which shows them to others.

Everything else on the network follows from something you use: installing a module or an agent, Git remotes, the check of
the *Dependencies* panel, AI agents and their providers, Docker, databases, SSH, and the plugins you gave a network
permission to. Language servers and agents are separate programs, with their own behaviour.

Passwords, MCP secrets and the secrets of plugins are kept in your system's keychain. The address of a test database you
create can be written to a `.env` file, if you say so.

Your settings, the history of agents and the logs stay in Absinthe's data folder. Delete it to erase them.
