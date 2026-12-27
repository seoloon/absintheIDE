# Settings and updates

`Ctrl+,` opens the settings. Changes apply at once; there is nothing to save.

| Tab | What it holds |
|---|---|
| General | language, theme (a plugin theme chosen in *Plugins* wins over it), interface size, editor, terminal, language server memory, Git, Discord, export and import, log level |
| Shortcuts | every shortcut, with its conflicts |
| Modules | the language and debug servers that ship with Absinthe, their versions and updates |
| Plugins | see *Using plugins* |
| Agents | the agents installed on your computer |
| MCP | the MCP servers: the tools given to the agents |
| Security | the folders you trust |
| Updates | the version, the channel and the automatic check |

## Shortcuts

Click a shortcut and press the keys you want. On Windows, `Ctrl+Alt` is refused: it is `AltGr`, which types characters on
many keyboards. Shortcuts written with a character follow your keyboard's layout, so they work on AZERTY, QWERTY and
QWERTZ.

## Language server memory

*Language server memory* (General) is one budget for every language server and what it starts (`cargo check`
included), from 0.5 to 16 GB, or *None*. Absinthe measures them every 3 seconds and holds the budget step by step: past
85 %, a server with no file open for a minute stops instead of after 10 minutes; past the budget, `cargo check` runs on
one core (still on save, so its errors stay), until memory falls back under 85 %. If that is not enough, the memory in the status bar turns
orange and its menu offers to restart the biggest server or to raise the budget. Absinthe never restarts a server by
itself to hold the budget, so completion and errors stay.

*Stop the servers of background projects* (General; 10 minutes by default, or *Never*) stops the language servers of a
project whose window you have left for that long. They start again when you come back to it. The project you used last
keeps its servers, even while another program is in front.

## Discord

*Show my activity on Discord* (General, off by default) shows the name of the project and the language of the file as
your Discord activity. File names are never sent. Discord's desktop app has to be running.

## Modules

*Update* installs the latest version of a server in your data folder and uses it instead of the shipped one; *Revert to the
shipped version* undoes it. After an update of Absinthe, a module that has become older than the shipped one is replaced.

## Export and import

Export what you tick (settings, shortcuts, languages, agents, MCP servers, project layouts, the list of plugins) to one
file, and import the parts you choose on another computer. A file holding what looks like a secret written in clear is
left out. An import never installs plugins: it shows you the list. The last import can be undone.

## Updates

Absinthe looks for a new version of itself and of your plugins once a day. A new version of the IDE shows in the status
bar; plugin updates show as a notification whose *Update…* button opens the list. Nothing is downloaded or installed
without your click, now or *At next start*. Updates are signed: a package that does not carry the publisher's signature
is refused.

The **Beta** channel also receives trial versions. Going back to *Stable* does not reinstall an older version; you get the
next stable one.

## When something goes wrong

- *Output › Absinthe* shows the IDE's log as it is written. *Output* also has one entry for each language server and for
  Git.
- *Open the logs folder*, in the palette, shows the files.
- *Create a diagnostic bundle* makes a zip with your system, the version, the logs and the last crash report. Known secret
  formats and your user name are masked, and you can read everything before saving it. Absinthe never sends it.
