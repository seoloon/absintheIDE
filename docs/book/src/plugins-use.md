# Using plugins

Open *Réglages › Plugins* (`Ctrl+Maj+X`, `Cmd+Shift+X` on macOS).

## Installing

- a `.absplugin` file;
- a folder, while developing one;
- a Git repository (its highest `vX.Y.Z` tag);
- a catalogue: add a **signed index** (address and public key) in *Parcourir et mettre à jour*.

Absinthe lists what each plugin asks to do, dependencies included; nothing is installed or updated unless you accept.
Only plugins from a signed index have a verified origin, and a publisher name alone proves nothing.

## Managing

- **Permissions** can be withdrawn one by one.
- **Disable** a plugin everywhere or only in the current project, **uninstall** it (its data goes too) or go back to
  the **previous version**.
- A plugin that crashed or ran too long is stopped; *Réactiver* starts it again.
- A version withdrawn by its index is turned off, with the reason shown.
- Themes of plugins are chosen at the bottom of the same page. New languages apply after a restart.
- A plugin's shortcuts are listed under it; move or disable them in `keybindings.json`.

## What the permissions mean

A plugin's own code runs in a sandbox. A permission to **run a program** is not a sandbox: that program can do
anything you can. The same is true of a language server a plugin declares.
