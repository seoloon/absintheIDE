# Git

Absinthe runs the `git` of your computer: your settings, your credentials and your hooks apply. It needs version 2.40 or
newer. Another one can be chosen in *Settings › General › Git path*.

## Changes

The Git panel (`Ctrl+Shift+G`) lists conflicts, staged files, modified files and untracked files. Stage a file with one
click, or open its diff to choose more finely. Write the message and press `Ctrl+Enter` to commit. *Amend* changes the
last commit, and *Write the message with an agent* asks one of your agents for a draft.

*Discard changes* and *Move to trash* always ask first.

## The diff

Open a diff from the Git panel, the history or a file's menu (*Compare with…*). Side by side or unified, `F7` goes to the
next hunk and `Shift+F7` to the previous one. Each hunk can be staged, unstaged or discarded on its own. When one side is
your file, you can edit it right there in the side by side view. Side by side, long stretches of unchanged lines are
folded on both sides, three lines kept around each hunk; click *⋯ N unchanged lines* to show them.

A file can be compared with the last commit, a branch, a commit, the clipboard or another file.

## Branches, remotes, stashes, worktrees

Click the branch in the title bar or the status bar to switch, create, rename, delete, merge or rebase. The Git panel's
menu has the rest: remotes, stashes and worktrees (another branch checked out in its own folder, opened in its own
window).

Pull and push are in the status bar and the Git panel. When a push is refused because the remote has commits you lack,
Absinthe offers to pull first. Pushing over remote commits has to be allowed in the settings, uses `--force-with-lease`
and tells you how many commits it would replace.

## Conflicts

During a merge, a rebase or a cherry-pick, a banner shows where you are, with *Continue*, *Skip* and *Abort*. Open each
file listed under *Conflicts*: each conflict is tinted, your side and theirs, and above it *Keep ours*, *Keep theirs* and
*Keep both* replace the whole conflict with that text. This is an ordinary edit: it is saved like anything you type, and
`Ctrl+Z` undoes it. You can also edit the lines between the `<<<<<<<` and `>>>>>>>` marks by hand. Then click the ✓ on the file's line under
*Conflicts* (*Mark as resolved*): a file with unsaved changes is saved first.

## History

`Ctrl+Shift+H` shows the graph of commits. Filter by subject, author or hash. Right-click a commit to create a branch
there, cherry-pick it, revert it, check it out, reset to it, or compare it with your files. *File history*, in a file's
menu, follows one file through its renames.

## Pull requests

With [GitHub CLI](https://cli.github.com) installed and signed in, the Git panel shows the pull request of the current
branch and the state of its checks, and can create one.
