# Getting started

Absinthe is a desktop IDE for Windows and macOS, published by Seoloon. It is a native application: it has no browser
inside and needs nothing else to run.

## Installing

Take the installer from the *Releases* page of the project on GitHub and run it. Absinthe is not signed by Microsoft or
Apple yet, so your system warns you the first time:

- **Windows**: SmartScreen may stop the installer. Choose *More info*, then *Run anyway*. It installs for your account
  only and asks for no administrator rights.
- **macOS**: drag Absinthe to *Applications*. Gatekeeper may block the first launch: right-click the app, then *Open*.

Git is used for everything about repositories. If it is missing, the Git panel offers to install it.

## Your first project

1. On the home screen, choose *Open a folder*, *Clone a repository* or *Connect over SSH* (see *The home screen*
   below).
2. If you have never opened this folder, Absinthe opens it in **restricted mode**: nothing from the project runs. Read
   it, then choose *Trust* in the banner when you are ready.
3. Press `Ctrl+K` (`⌘K` on macOS) and type what you want: a file, a command, a script, another project.

`F1` opens this guide, even without a network.

## The home screen

Without a project, Absinthe shows all your recent projects, a column per folder, sorted by name. A line only shows what
is unusual: a branch other than `main`, agent work to review, changed files, commits to push or pull. The panel above
describes the highlighted project (the last opened one at first): its stack, its Git state, its scripts and the commits
of the last four weeks; *Next up* lists what waits for you. A project you have not trusted shows its branch only.

- **Click** a project to open it. `Shift`+click or `Ctrl+Enter` opens it in a new window; right-click for the rest.
- The field at the top finds a project by name, folder, branch or technology. It also takes a Git URL to clone, a path
  to open or `ssh host` to connect.
- The arrows move the highlight, `Enter` opens it, `Escape` clears, `Delete` (field empty) takes it off the list.
- `Ctrl`+click several projects to move them to a folder or take them off the list. You can also drag a line onto
  another column. The folders on disk are never touched.

## Restricted mode

Opening a folder can be enough to run its code: language servers load its settings, build scripts run, Git calls its
hooks. A project you have not trusted therefore opens without language servers that run project code, Git, tasks,
debugging, dependencies or agents. You can still read, search and edit it.

*Trust* allows this project. *Trust the parent folder* allows every project in it. The list of trusted folders is in
*Settings › Security*, where you can take them back.

## Language and theme

The interface is in English and French, light and dark: *Settings › General*. On Windows, *Interface size* enlarges or
shrinks the whole IDE, from half to twice its size.
