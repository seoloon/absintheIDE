# The window

## Finding your way

- The **title bar** holds the project, the branch, the search box, the run button and the layout switch. You can drag the
  window by any empty part of it.
- The **bar on the left** opens the panels: Explorer, Search, Git, Dependencies, Databases, Docker, Run and
  debug, a new terminal, Agents, the extensions' own panels and the settings.
  - **Arrange it**: hold `Shift` and drag an icon onto another one.
  - **Choose what it shows**: right-click it, or run *Customize the tool bar* from the palette. *Original order* puts
    everything back.
  - **Separators**: right-click an icon to add a separator below it; right-click a separator to remove it.
  - When the window is too short for every icon, the bar scrolls; the settings stay at the bottom.
- The **status bar** shows the branch with the commits to push and pull, the state of the language servers, the problems,
  the memory used and, when there is one, the update ready to install. Its **bell** keeps the last notifications, with
  the number you have not read.
- The **memory** figure counts Absinthe, all its windows included, and every program it started. Its tooltip splits it by
  kind of program and, when some belong to a project, by project.

Once every tab of the middle is closed, it shows the main shortcuts; click one to run it. Git's `.git` folder is not
listed in the explorer.

## The palette

`Ctrl+K` searches everything at once. Its first character narrows it:

| Type | To find |
|---|---|
| nothing | files, commands, scripts and projects |
| `>` | commands only (`Ctrl+Shift+P`) |
| `@` | symbols of the project (functions, types…), else those of the file in view; a click opens it there |
| `:` | a line of the current file (`Ctrl+G`) |

`Ctrl+P` opens it on files. Right-click a result for what else you can do with it: open to the side, open in a new
window, copy its path, open a terminal in its folder.

Every command of the IDE is in the palette, with its shortcut beside it.

## Arranging panels

Every panel is a tab, and nothing is locked in place:

- drag a tab to another group, or to the edge of one to split it;
- drag a tab out of the window: it goes to a new one, or to the window of the project you drop it on;
- right-click it and choose *Detach to a new window*, or *Send to window…* when another one is open;
- *Maximize panel* hides the others, *Restore panel* brings them back.

Each project keeps its layout. *Reset layout*, in the palette, goes back to the default one. The **Code** and **Agents**
layouts, in the title bar, switch between your editors and the agents' conversations; each comes back as you left it
(choose the current one again for its default). A layout holds the tool panels, their sides and sizes, never your files
or terminals. From the same menu, save your own, delete it, or export it to a file that someone else can import.

## Windows

`Ctrl+Shift+N` opens another window on the same project: what you type in one shows in the other at once. When you open
a different project (from the home screen, the palette or the project's menu in the title bar), you choose between this
window and a new one. Closing a window with a file that could not be saved or a running command asks first.
