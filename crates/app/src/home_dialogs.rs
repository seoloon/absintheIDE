//! The home's dialogs: « Cloner un dépôt » (`CloneDialog.tsx`) and « Se connecter en SSH » (`SshDialog.tsx`).
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use absinthe_i18n::tr;
use futures::channel::mpsc;
use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio_util::sync::CancellationToken;

use crate::shell::Shell;
use crate::ui::{button, dialog, icon, modal, Variant};

/// The form's width (`w-[520px] p-6`) inside the Modal's 16 px.
///
/// The Tauri app's `w-[520px]` loses to the Modal's `max-w-sm` (384 px): a layout mistake, so the width asked for here.
const WIDTH: f32 = 520. + 32.;

/// A `TextField` with its label: 14 px medium, 6 px above the 36 px field; mono text.
fn labelled(label: &'static str, input: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    v_flex().gap(px(6.)).child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).child(label)).child(dialog::field(input, window, cx).font_family("JetBrains Mono"))
}

fn title(text: &'static str) -> Div {
    div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

fn spinner(id: &'static str) -> impl IntoElement {
    icon(IconName::LoaderCircle, 14.).with_animation(id, Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))
}

/// The error under the fields: 12 px, danger, wrapped.
fn error(text: &Option<String>, cx: &App) -> Option<Div> {
    text.as_ref().map(|e| div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().danger).child(e.clone()))
}

pub struct CloneDialog {
    shell: Arc<Shell>,
    url: Entity<InputState>,
    parent: Entity<InputState>,
    line: String,
    /// The clone under way: cancelled by « Annuler le clonage ».
    busy: Option<CancellationToken>,
    error: Option<String>,
    done: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
}


impl CloneDialog {
    /// `done` gets the new folder, the dialog closed.
    pub fn open(shell: Arc<Shell>, done: impl Fn(PathBuf, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let url = cx.new(|cx| InputState::new(window, cx).placeholder("https://github.com/…"));
            let parent = cx.new(|cx| InputState::new(window, cx));
            cx.observe(&url, |_, _, cx| cx.notify()).detach();
            cx.observe(&parent, |_, _, cx| cx.notify()).detach();
            CloneDialog { shell, url, parent, line: String::new(), busy: None, error: None, done: Rc::new(done) }
        });
        let url = view.read(cx).url.clone();
        modal::open(view.into(), WIDTH, 16., window, cx);
        // `autoFocus`: the address.
        url.update(cx, |i, cx| i.focus(window, cx));
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| this.parent.update(cx, |i, cx| i.set_value(path.display().to_string(), window, cx))).ok();
        })
        .detach();
    }

    fn ready(&self, cx: &App) -> bool {
        self.busy.is_none() && !self.url.read(cx).value().trim().is_empty() && !self.parent.read(cx).value().is_empty()
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let (url, parent) = (self.url.read(cx).value().trim().to_string(), PathBuf::from(self.parent.read(cx).value().to_string()));
        let token = CancellationToken::new();
        self.busy = Some(token.clone());
        self.error = None;
        self.line.clear();
        let (tx, mut rx) = mpsc::unbounded::<String>();
        let tx = Mutex::new(tx);
        let cloning = self.shell.spawn(async move { absinthe_git::clone::clone(&url, &parent, None, &token, &move |line| drop(tx.lock().unwrap().unbounded_send(line))).await });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(line) = rx.next().await {
                if this.update(cx, |this, cx| {
                    this.line = line;
                    cx.notify();
                })
                .is_err()
                {
                    return;
                }
            }
            let out = cloning.await.unwrap_or_else(|| Err(tr!("cloneDialog.cancel").into()));
            this.update_in(cx, |this, window, cx| match out {
                Ok(path) => {
                    modal::close(window, cx);
                    (this.done)(path, window, cx);
                }
                Err(e) => {
                    this.error = Some(e);
                    this.busy = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// « Annuler »: closes; « Annuler le clonage »: stops git, which removes the half-cloned folder.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.busy {
            Some(token) => token.cancel(),
            None => modal::close(window, cx),
        }
    }
}

impl Render for CloneDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let ready = self.ready(cx);
        let muted = cx.theme().muted_foreground;
        v_flex()
            .p_6()
            .gap_3()
            .child(title(tr!("cloneDialog.clone_a_repository")))
            .child(labelled(tr!("cloneDialog.repository_address"), &self.url, window, cx))
            .child(
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(labelled(tr!("cloneDialog.into_the_folder"), &self.parent, window, cx).flex_1())
                    .child(button("clone-browse", tr!("cloneDialog.browse"), Variant::Secondary, false, cx).child(icon(IconName::FolderOpen, 14.)).flex_row_reverse().when(busy, |b| b.opacity(0.5)).when(!busy, |b| b.on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))))),
            )
            .when(busy, |s| s.child(div().truncate().font_family("JetBrains Mono").text_size(px(11.5)).line_height(px(17.25)).text_color(muted).child(if self.line.is_empty() { tr!("cloneDialog.connecting").to_string() } else { self.line.clone() })))
            .children(error(&self.error, cx))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(button("clone-cancel", if busy { tr!("cloneDialog.cancel_clone") } else { tr!("cloneDialog.cancel") }, Variant::Secondary, false, cx).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))))
                    .child(
                        button("clone-go", tr!("cloneDialog.clone"), Variant::Primary, false, cx)
                            .when(busy, |b| b.child(spinner("clone-spin")).flex_row_reverse())
                            .when(!ready, |b| b.opacity(0.5))
                            .when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))),
                    ),
            )
    }
}

/// « Se connecter en SSH »: a host of `~/.ssh/config` (or `user@host`), then the folder on it. The host key, the
/// passphrase and the password are asked in their own card (`ssh::prompts`), never kept.
pub struct SshDialog {
    shell: Arc<Shell>,
    hosts: Vec<String>,
    alias: Entity<InputState>,
    path: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    done: Rc<dyn Fn(String, &mut Window, &mut App)>,
}

impl SshDialog {
    /// `done` gets the `ssh://alias/path` address to open, the host connected and the dialog closed.
    pub fn open(shell: Arc<Shell>, done: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let alias = cx.new(|cx| InputState::new(window, cx).placeholder("vps"));
            let path = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("sshDialog.path_example")));
            cx.observe(&alias, |_, _, cx| cx.notify()).detach();
            cx.observe(&path, |_, _, cx| cx.notify()).detach();
            SshDialog { hosts: shell.ssh_hosts(), shell, alias, path, busy: false, error: None, done: Rc::new(done) }
        });
        let alias = view.read(cx).alias.clone();
        modal::open(view.into(), WIDTH, 16., window, cx);
        alias.update(cx, |i, cx| i.focus(window, cx));
    }

    fn ready(&self, cx: &App) -> bool {
        !self.busy && !self.alias.read(cx).value().trim().is_empty() && !self.path.read(cx).value().trim().is_empty()
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let alias = self.alias.read(cx).value().trim().to_string();
        let path = self.path.read(cx).value().trim().to_string();
        let uri = format!("ssh://{alias}{}{path}", if path.starts_with('/') { "" } else { "/" });
        (self.busy, self.error) = (true, None);
        let connecting = self.shell.ssh_connect(alias, crate::ssh::prompts(window, cx));
        cx.spawn_in(window, async move |this, cx| {
            let out = connecting.await;
            this.update_in(cx, |this, window, cx| match out {
                Ok(()) => {
                    modal::close(window, cx);
                    (this.done)(uri, window, cx);
                }
                Err(e) => {
                    (this.busy, this.error) = (false, Some(e));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// A project on an SSH host (`ssh://alias/path`): its host connected first (its questions come as cards), then the
/// folder checked there and opened (`Home.tsx`'s `open`); `closing` (the home window) closes once it is.
pub fn connect_remote(shell: Arc<Shell>, uri: String, closing: Option<AnyWindowHandle>, window: &mut Window, cx: &mut App) {
    let Some(alias) = crate::shell::ssh_alias(&uri) else { return };
    let connecting = shell.ssh_connect(alias.clone(), crate::ssh::prompts(window, cx));
    window
        .spawn(cx, async move |cx| {
            let (title, body) = match connecting.await {
                Err(e) => (tr!("home.cannot_connect_to", alias = alias.as_str()), e),
                Ok(()) => match shell.remote_root(uri).await {
                    Ok(root) => return drop(cx.update(|_, cx| crate::windows::open_then_close(&shell, root, closing, cx))),
                    Err(e) => (tr!("home.cannot_open_the_project").to_string(), e),
                },
            };
            cx.update(|window, cx| drop(dialog::confirm(dialog::Confirm { title: title.into(), body: Some(body), confirm_label: tr!("home.close").into(), primary: true, ..Default::default() }, window, cx))).ok();
        })
        .detach();
}

impl Render for SshDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.ready(cx);
        let muted = cx.theme().muted_foreground;
        // The `<datalist>` of `~/.ssh/config`'s hosts: Chromium's arrow at the field's right.
        let hosts = self.hosts.clone();
        let target = self.alias.downgrade();
        let suggestions = (!hosts.is_empty()).then(|| {
            crate::ui::menu::dropdown(div().id("ssh-hosts-list").flex().items_center().justify_center().size_6().rounded(px(6.)).text_color(muted).child(icon(IconName::ChevronDown, 14.)), true, move |_, _| {
                hosts
                    .iter()
                    .map(|h| {
                        let (h, target) = (h.clone(), target.clone());
                        crate::ui::menu::Entry::item(h.clone(), move |window, cx| drop(target.update(cx, |i, cx| i.set_value(h.clone(), window, cx))))
                    })
                    .collect()
            })
            .flex_shrink_0()
            .mr(px(-6.))
        });
        let host = v_flex()
            .gap(px(6.))
            .child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).child(tr!("sshDialog.host")))
            .child(dialog::field(&self.alias, window, cx).font_family("JetBrains Mono").children(suggestions));
        v_flex()
            .p_6()
            .gap_3()
            .child(title(tr!("sshDialog.connect_over_ssh")))
            .child(host)
            .child(labelled(tr!("sshDialog.folder_on_the_host_absolute"), &self.path, window, cx))
            .children(error(&self.error, cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .pt_1()
                    .child(button("ssh-hosts", tr!("sshDialog.manage_hosts"), Variant::Secondary, false, cx).on_click(cx.listener(|this, _, window, cx| crate::ssh::SshHostsDialog::open(this.shell.clone(), window, cx))))
                    .child(div().flex_1())
                    .child(button("ssh-cancel", tr!("sshDialog.cancel"), Variant::Secondary, false, cx).on_click(|_, window, cx| modal::close(window, cx)))
                    .child(
                        button("ssh-go", tr!("sshDialog.connect"), Variant::Primary, false, cx)
                            .when(self.busy, |b| b.child(spinner("ssh-spin")).flex_row_reverse())
                            .when(!ready, |b| b.opacity(0.5))
                            .when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))),
                    ),
            )
    }
}
