//! The branch menu of the title row and the status bar: local and remote branches (`feat/…` in
//! submenus), each with Basculer, Fusionner, Rebaser, Renommer, Supprimer; « Nouvelle branche… ». Writes go through
//! `run_op` (`useRunOp`): confirmed first when they lose something, their failure in a dialog.
use absinthe_git::refs::Branch;
use absinthe_git::write::GitOp;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::Workbench;
use crate::ui::dialog::{self, Answer, Confirm, Prompt};
use crate::ui::menu::Entry;

/// `branchTree`: `feat/a`, `feat/b` → a « feat/ » submenu holding `a` and `b`, at every depth, in the order given.
fn tree(list: &[&Branch], prefix: &str, leaf: &dyn Fn(&Branch, &str) -> Entry) -> Vec<Entry> {
    let mut seen = Vec::<String>::new();
    let mut out = Vec::new();
    for b in list {
        let rest = &b.name[prefix.len()..];
        match rest.find('/') {
            None => out.push(leaf(b, rest)),
            Some(slash) => {
                let path = format!("{prefix}{}", &rest[..=slash]);
                if seen.contains(&path) {
                    continue;
                }
                seen.push(path.clone());
                let inner: Vec<&Branch> = list.iter().copied().filter(|x| x.name.starts_with(&path)).collect();
                out.push(Entry::submenu(rest[..=slash].to_string(), Some(IconName::Folder), tree(&inner, &path, leaf)));
            }
        }
    }
    out
}

/// The confirmation's title and button (`wording`), for the operations of this menu.
fn wording(op: &GitOp) -> (String, String) {
    match op {
        GitOp::DeleteBranch { name, .. } => (tr!("confirmLoss.delete_branch", name = name.as_str()), tr!("confirmLoss.delete").into()),
        GitOp::Checkout { target, .. } => {
            let shown = if target.len() == 40 && target.chars().all(|c| c.is_ascii_hexdigit()) { &target[..7] } else { target.as_str() };
            (tr!("confirmLoss.switch_to", value = shown), tr!("confirmLoss.switch").into())
        }
        GitOp::Discard { paths } => match paths.as_slice() {
            [one] => (tr!("confirmLoss.discard_changes_to", value = one.as_str()), tr!("confirmLoss.discard").into()),
            _ => (tr!("confirmLoss.discard_changes").into(), tr!("confirmLoss.discard").into()),
        },
        GitOp::StashDrop { index } => (tr!("confirmLoss.drop_stash", index = *index), tr!("confirmLoss.drop").into()),
        GitOp::WorktreeRemove { .. } => (tr!("confirmLoss.remove_this_worktree").into(), tr!("confirmLoss.remove").into()),
        GitOp::RemoveRemote { name } => (tr!("confirmLoss.remove_remote", name = name.as_str()), tr!("confirmLoss.remove").into()),
        GitOp::Push { .. } => (tr!("confirmLoss.push_with_force_with_lease").into(), tr!("confirmLoss.push").into()),
        _ => (tr!("confirmLoss.continue").into(), tr!("confirmLoss.continue_2").into()),
    }
}

impl Workbench {
    /// `useRunOp`: what `op` loses, asked; then the write, and Git's status read again.
    pub(super) fn run_op(&self, op: GitOp, window: &mut Window, cx: &mut Context<Self>) {
        self.run_op_then(op, window, cx, |_, _, _, _| {});
    }

    /// `run_op`, then `then` with whether the write went through (`waitOp`).
    pub(super) fn run_op_then(&self, op: GitOp, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static) {
        let loss = self.project.git_loss(op.clone());
        cx.spawn_in(window, async move |this, cx| {
            let loss = match loss.await {
                Ok(loss) => loss,
                Err(e) => {
                    this.update_in(cx, |_, window, cx| dialog::fail(e, window, cx)).ok();
                    return;
                }
            };
            if let Some(loss) = loss {
                let (title, confirm_label) = wording(&op);
                let shown = loss.files.iter().take(12).cloned().collect::<Vec<_>>();
                // The files in a mono, scrolling list.
                let mut code = shown.join("\n");
                if loss.files.len() > shown.len() {
                    code.push_str(&format!("\n{} {} {}", tr!("confirmLoss.and"), loss.files.len() - shown.len(), tr!("confirmLoss.more")));
                }
                let body = Some(loss.description.clone());
                let Ok(asked) = this.update_in(cx, |_, window, cx| dialog::confirm(Confirm { title, body, code: Some(code), confirm_label, ..Default::default() }, window, cx)) else { return };
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
            }
            let shown = op.clone();
            let Ok(running) = this.update(cx, |w, cx| {
                w.git_running += 1;
                w.git_failure = None;
                cx.notify();
                w.project.git_apply(op, w.git_cancel.child_token())
            }) else {
                return;
            };
            let done = running.await;
            this.update_in(cx, |w, window, cx| {
                w.git_running -= 1;
                w.git_done += 1;
                let ok = done.is_ok();
                match done {
                    Err(absinthe_git::errors::GitError::Cancelled) | Ok(_) => {}
                    Err(e) => {
                        let title = match &shown {
                            GitOp::Push { .. } => tr!("rs.app.inbox.git_push_failed"),
                            GitOp::Pull { .. } => tr!("rs.app.inbox.git_pull_failed"),
                            _ => tr!("rs.app.inbox.git_failed"),
                        };
                        let level = if matches!(e, absinthe_git::errors::GitError::Diverged | absinthe_git::errors::GitError::NoUpstream | absinthe_git::errors::GitError::Conflict { .. }) { super::inbox::Level::Warning } else { super::inbox::Level::Error };
                        w.notify(level, title, super::git_panel::failure_text(&e), window, cx);
                        w.git_failure = Some((shown, e));
                        // Said in the Git panel's banner: shown if it is not.
                        w.show_git(window, cx);
                    }
                }
                w.read_git(cx);
                cx.notify();
                then(w, ok, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// « Réessayer dans un terminal »: the same command, typed in a new terminal at the repository's root; the user
    /// answers git there.
    pub(super) fn retry_in_terminal(&mut self, op: GitOp, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.project.git_command_line(op);
        let root = self.git_root.clone().unwrap_or_else(|| self.project.root.clone());
        cx.spawn_in(window, async move |this, cx| {
            let line = line.await;
            this.update_in(cx, |w, window, cx| match line {
                Ok(line) => {
                    w.git_failure = None;
                    w.typed_terminal(&root, line, window, cx);
                }
                Err(e) => dialog::fail(e, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Asks a name (`dialogs.prompt`), then runs the operation it makes.
    fn ask(&self, prompt: Prompt, op: impl Fn(String) -> Option<GitOp> + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let answer = dialog::prompt(prompt, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = answer.await else { return };
            if let Some(op) = op(name) {
                this.update_in(cx, |w, window, cx| w.run_op(op, window, cx)).ok();
            }
        })
        .detach();
    }

    pub(super) fn branch_items(&self, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let current = self.git.as_ref().and_then(|g| g.branch.clone());
        let locals: Vec<&Branch> = self.branches.iter().filter(|b| b.remote.is_none()).collect();
        let remotes: Vec<&Branch> = self.branches.iter().filter(|b| b.remote.is_some()).collect();
        let run = |op: GitOp| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |w, cx| w.run_op(op.clone(), window, cx)).ok();
            }
        };
        let joins = |name: &str| -> Vec<Entry> {
            match &current {
                Some(c) if c != name => vec![
                    Entry::item(tr!("branchPicker.merge_into", current = c.as_str()), run(GitOp::Merge { from: name.to_string() })).icon(IconName::GitMerge),
                    Entry::item(tr!("branchPicker.rebase_onto", current = c.as_str(), name = name), run(GitOp::Rebase { onto: name.to_string() })).icon(IconName::GitGraph),
                ],
                _ => Vec::new(),
            }
        };
        // « Comparer avec la copie de travail »: the files that differ, the one chosen in a diff.
        let compare = |name: &str| {
            let (this, name) = (this.clone(), name.to_string());
            Entry::item(tr!("branchPicker.compare_with_the_working_tree"), move |window, cx| {
                let name = name.clone();
                drop(this.update(cx, |w, cx| {
                    let title = tr!("branchPicker.working_tree", name = name.as_str()).to_string();
                    let (root, rev) = (w.git_root.clone().unwrap_or_default(), name.clone());
                    let load = w.project.git_changed_from(name);
                    w.compare_files(title, load, move |path| (super::diff_panel::DiffSide::rev(&rev, path), super::diff_panel::DiffSide::Worktree { path: root.join(path) }), window, cx);
                }))
            })
            .icon(IconName::GitCompareArrows)
        };

        let create = {
            let (this, current) = (this.clone(), current.clone());
            move |window: &mut Window, cx: &mut App| {
                let body = match &current {
                    Some(c) => tr!("branchPicker.from", current = c.as_str()),
                    None => tr!("branchPicker.from_head").to_string(),
                };
                let prompt = Prompt {
                    title: tr!("branchPicker.new_branch").into(),
                    body: Some(body),
                    label: Some(tr!("branchPicker.name").into()),
                    confirm_label: tr!("branchPicker.create_and_switch").into(),
                    ..Default::default()
                };
                this.update(cx, |w, cx| w.ask(prompt, |name| Some(GitOp::Checkout { target: "HEAD".into(), create: Some(name) }), window, cx)).ok();
            }
        };
        let mut items = vec![
            Entry::item(tr!("branchPicker.new_branch_2"), create).icon(IconName::GitBranchPlus),
            Entry::Separator,
            Entry::label(if self.branches.is_empty() { tr!("branchPicker.loading_branches") } else { tr!("branchPicker.local_branches") }),
        ];
        let local_leaf = |b: &Branch, name: &str| {
            let mut sub = Vec::new();
            if !b.head {
                sub.push(Entry::item(tr!("branchPicker.switch"), run(GitOp::Checkout { target: b.name.clone(), create: None })).icon(IconName::ArrowRightLeft));
            }
            sub.extend(joins(&b.name));
            if !b.head {
                sub.push(compare(&b.name));
            }
            sub.push(Entry::Separator);
            let (this, from) = (this.clone(), b.name.clone());
            sub.push(
                Entry::item(tr!("branchPicker.rename_3"), move |window, cx| {
                    let prompt = Prompt {
                        title: tr!("branchPicker.rename", from = from.as_str()),
                        label: Some(tr!("branchPicker.new_name").into()),
                        initial: from.clone(),
                        confirm_label: tr!("branchPicker.rename_2").into(),
                        ..Default::default()
                    };
                    let from = from.clone();
                    this.update(cx, |w, cx| w.ask(prompt, move |to| (to != from).then(|| GitOp::RenameBranch { from: from.clone(), to }), window, cx)).ok();
                })
                .icon(IconName::Pencil),
            );
            if !b.head {
                sub.push(Entry::item(tr!("branchPicker.delete"), run(GitOp::DeleteBranch { name: b.name.clone(), force: true })).svg("brand/trash-2.svg").danger());
            }
            let label = if b.head { tr!("branchPicker.current_name", name = name) } else { name.to_string() };
            Entry::submenu(label, Some(IconName::GitBranch), sub)
        };
        items.extend(tree(&locals, "", &local_leaf));
        if !remotes.is_empty() {
            items.push(Entry::label(tr!("branchPicker.remote_branches")));
        }
        let remote_leaf = |b: &Branch, name: &str| {
            let remote = b.remote.clone().unwrap_or_default();
            let local = b.name[remote.len() + 1..].to_string();
            let exists = locals.iter().any(|l| l.name == local);
            let (label, op) = if exists {
                (tr!("branchPicker.switch_to", local = local.as_str()), GitOp::Checkout { target: local.clone(), create: None })
            } else {
                (tr!("branchPicker.switch_new_branch", local = local.as_str()), GitOp::Checkout { target: b.name.clone(), create: Some(local.clone()) })
            };
            let mut sub = vec![Entry::item(label, run(op)).icon(IconName::ArrowRightLeft)];
            sub.extend(joins(&b.name));
            sub.push(compare(&b.name));
            sub.push(Entry::Separator);
            let (this, full) = (this.clone(), b.name.clone());
            let (r, l) = (remote.clone(), local.clone());
            sub.push(
                Entry::item(tr!("branchPicker.delete_on_2", remote = remote.as_str()), move |window, cx| {
                    let asked = dialog::confirm(
                        Confirm {
                            title: tr!("branchPicker.delete_on", name = full.as_str(), remote = r.as_str()),
                            body: Some(tr!("branchPicker.the_branch_is_deleted_from").into()),
                            confirm_label: tr!("branchPicker.delete").into(),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    let (this, op) = (this.clone(), GitOp::DeleteRemoteBranch { remote: r.clone(), name: l.clone() });
                    window
                        .spawn(cx, async move |cx| {
                            if asked.await == Ok(Answer::Yes) {
                                this.update_in(cx, |w, window, cx| w.run_op(op, window, cx)).ok();
                            }
                        })
                        .detach();
                })
                .svg("brand/trash-2.svg")
                .danger(),
            );
            Entry::submenu(name.to_string(), Some(IconName::Cloud), sub)
        };
        items.extend(tree(&remotes, "", &remote_leaf));
        items
    }
}
