# Using plugins

Open *Settings › Plugins* (`Ctrl+Shift+X`, `Cmd+Shift+X` on macOS).

A theme (a package that brings colours and nothing else) has its own page, *Settings › Themes*; everything else is
here. Both pages have two tabs, *Installed* and *Browse and update*, each with a search and cards: click one to open
its page.

*Update all* installs every waiting update after a single question, with the new permissions they ask for.

## Installing

In *Browse and update*, press *Install* on a catalogue's plugin. Under *Add*, on *Installed*:

- a `.absplugin` file;
- a folder, while developing one;
- a Git repository (its highest `vX.Y.Z` tag);

The **official catalogue** of Seoloon is there from the start. Another catalogue is a **signed index** (address and
public key), added under *Index sources* at the bottom of *Browse and update*.

Absinthe lists what each plugin asks to do, dependencies included, with a box for each permission: untick what you
refuse and the plugin is installed without it. An update only asks about permissions it has not asked for before; a
refusal is remembered. An update is only offered by the index the plugin was installed from: one installed from a
file, a folder or git gets none. Nothing is installed or updated unless you press *Install*, *Update* or *Update all*. Only plugins from a signed index have a verified origin, and a publisher name alone proves nothing.

A plugin that brings a language or snippets applies at the next start: a notification offers to *Restart*. A plugin may
also need programs you install yourself (`uv`, `go`…): when you open a project, Absinthe tells you which are missing.

When updates are waiting, a notification offers *Update…*, which opens *Browse and update*.

## Panels

A plugin's panel opens from the palette (*Open panel …*), in a tab you can move, split or detach like any other. It
works with the keyboard: `Tab` moves through its fields and buttons, `Enter` or `Space` presses one, `Escape` closes a
dialog or a popover, and the arrows move through a menu.

## Managing

- **Permissions** can be withdrawn one by one, and those you refused granted later (*Grant*).
- A plugin may ask you to **pick a program** (a game server, a tool): the file you choose is one it may start from then
  on. It is listed with its permissions; *Remove* takes it back. A file inside the project or a command interpreter
  is not enough: those need full access.
- **Settings**: a plugin that has some shows them on its page, under its permissions. They apply at once.
- **Disable** a plugin everywhere or only in the current project, **uninstall** it (its data goes too) or go back to
  the **previous version**.
- A plugin that crashed or ran too long is stopped; *Re-enable* starts it again.
- A version withdrawn by its index is turned off, with the reason shown.
- The theme in use is chosen at the top of *Settings › Themes*. New languages, with their colours, icons, indentation
  and snippets, apply at the next start.
- A plugin's shortcuts are listed under it; move or disable them in `keybindings.json` (`"plugin.<command>"`).

## What the permissions mean

A plugin's own code runs in a sandbox. A permission to **run a program** is not a sandbox: that program can do
anything you can. The same is true of a language server a plugin declares.

**Full access**, shown in red, lets a plugin do anything an installed program can: run any program, reach any host,
change any file of the project, including `.git`. It is never ticked for you and asks you to confirm. In a project
you have not trusted, it runs nothing either.

**Programs on this computer** (`network:localhost`) lets a plugin talk to servers running here: a game server, a
database, a development server. Some local programs can do anything you can when asked (a Docker daemon, a debugger), so
grant it to plugins you trust with them.

**The editor** (`editor`) lets a plugin open files of the project in front of you, and know which file you are in and what
you selected. **Problems** (`diagnostics`) and **the status bar** (`status-bar`) let it show things there; they go when the
plugin stops, and the tooltip of a status bar item names its plugin.

**Git** (`git`) lets it run any Git command in the project: commit, push with your accounts, delete branches. Git can also run
other programs, so this is close to running a program. **The terminals it opens** (`terminal`) lets it type in them, never in
yours; what it types runs as if you had typed it. Neither works in a project you have not trusted.

**Tools** (`tools`) lets a plugin download the programs it declares (a language server, a debugger) and run them. Such a
program is not sandboxed: it can do anything you can. Absinthe asks before each download, with its size and where it
comes from; only a click accepts. The progress of the download shows at the bottom right of the window. *Settings › Modules* lists them, to reinstall or uninstall. Turning the plugin off
(everywhere or in one project), or withdrawing its trust, stops what it runs. A program shipped inside
the plugin's package is run without being asked for.

**Your personal folder** (`fs:home:*`) and **all your disks** (`fs:any:*`) let a plugin's own code read, or change,
files outside the project. Changing them includes the Git settings of the projects found there, which can make Git run
commands: grant writing as you would to an installed program.
