# Settings, updates and troubleshooting

## Export and import

*Réglages* can export what you tick (settings, shortcuts, languages, agents, MCP servers, project layouts, the list of
plugins) to one file, and import the parts you choose on another machine. A file holding what looks like a secret
written in clear is left out of the export. Plugins are never installed by an import: the list is shown for you to
install them. The last import can be undone.

## Updates

*Réglages › Mises à jour* shows the version and the channel (stable or beta). Updates are signed; a package whose
signature does not match is refused. Nothing is installed without your click, now or *Au prochain démarrage*. The
automatic check (also for plugin updates) can be turned off. After an update, a language module you had updated that
is now older than the shipped one is replaced by it, and you are told.

## Logs and diagnostics

- *Sortie › Absinthe*: the IDE's log, live.
- Command palette, *Ouvrir le dossier des journaux*: the logs (known secret formats are masked).
- *Créer un paquet de diagnostic*: a zip you can read before sending it. Absinthe never sends it by itself.
