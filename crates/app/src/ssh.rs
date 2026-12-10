//! SSH in the windows: « Hôtes SSH » (`SshHostsDialog.tsx`), the connection's questions (`SshPrompts.tsx`) and the
//! status bar's host (`SshStatusItem.tsx`).
use std::collections::HashMap;
use std::sync::Arc;

use absinthe_i18n::{tr, trn};
use absinthe_remote::connection::{Answer, Prompt};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::{HostState, Shell, SshAsk, SshInspect};
use crate::ui::{button, dialog, icon, modal, Variant};

/// Each window's way to ask its connections' questions (`SshPrompts` of `App.tsx`).
#[derive(Default)]
struct Asking(HashMap<AnyWindowHandle, UnboundedSender<SshAsk>>);

impl Global for Asking {}

/// Where the connections made from this window ask their questions: each one in its own card, as it comes. The
/// window gone, they are refused.
pub fn prompts(window: &mut Window, cx: &mut App) -> UnboundedSender<SshAsk> {
    let handle = window.window_handle();
    if let Some(tx) = cx.default_global::<Asking>().0.get(&handle).filter(|t| !t.is_closed()) {
        return tx.clone();
    }
    let (tx, mut rx) = unbounded::<SshAsk>();
    cx.default_global::<Asking>().0.insert(handle, tx.clone());
    window
        .spawn(cx, async move |cx| {
            while let Some(ask) = rx.next().await {
                if cx.update(|window, cx| SshPrompt::open(ask, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    tx
}

fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

fn spinner(id: impl Into<ElementId>) -> impl IntoElement {
    icon(IconName::LoaderCircle, 14.).with_animation(id, Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))
}

/// A question of a connection (`SshPrompts`): the host key to trust, or a passphrase or password. Nothing typed is
/// kept: the answer goes to the connection once; closing the card refuses.
pub struct SshPrompt {
    ask: Option<SshAsk>,
    secret: Option<Entity<InputState>>,
}

impl SshPrompt {
    fn open(ask: SshAsk, window: &mut Window, cx: &mut App) {
        let secret = !matches!(ask.prompt, Prompt::HostKey { .. });
        let view = cx.new(|cx| {
            let secret = secret.then(|| {
                let input = cx.new(|cx| InputState::new(window, cx).masked(true));
                cx.subscribe_in(&input, window, |this: &mut Self, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.submit(window, cx);
                    }
                })
                .detach();
                input
            });
            SshPrompt { ask: Some(ask), secret }
        });
        let input = view.read(cx).secret.clone();
        modal::open(view.into(), 480. + 32., 16., window, cx);
        if let Some(i) = input {
            i.update(cx, |i, cx| i.focus(window, cx));
        }
    }

    fn reply(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = self.ask.take() {
            ask.answer(answer);
        }
        if let Some(i) = &self.secret {
            i.update(cx, |i, cx| i.set_value("", window, cx));
        }
        modal::close(window, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = &self.secret else { return };
        let secret = i.read(cx).value().to_string();
        self.reply(Answer::Secret(secret), window, cx);
    }
}

impl Render for SshPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(ask) = &self.ask else { return div() };
        let alias = ask.alias.as_str();
        let refuse = cx.listener(|this, _, window, cx| this.reply(Answer::No, window, cx));
        match &ask.prompt {
            Prompt::HostKey { host, fingerprint, key_type } => v_flex()
                .p_6()
                .gap_3()
                .child(title(tr!("sshPrompts.trust", alias = alias)))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.5))
                        .child(StyledText::new(format!("{} {host} {} {key_type} {}", tr!("sshPrompts.the_authenticity_of"), tr!("sshPrompts.is_not_established_compare_this"), tr!("sshPrompts.with_your_server_s_before"))).with_highlights([{
                            let start = tr!("sshPrompts.the_authenticity_of").len() + 1;
                            (start..start + host.len(), HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() })
                        }])),
                )
                .child(div().rounded(px(8.)).border_1().border_color(theme.border).bg(crate::style::tokens(cx).surface_raised).p_2().font_family("JetBrains Mono").text_size(px(11.5)).line_height(px(17.)).child(fingerprint.clone()))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(button("ssh-refuse", tr!("sshPrompts.refuse"), Variant::Secondary, false, cx).on_click(refuse))
                        .child(button("ssh-trust", tr!("sshPrompts.trust_and_continue"), Variant::Primary, false, cx).on_click(cx.listener(|this, _, window, cx| this.reply(Answer::Yes, window, cx)))),
                ),
            p => {
                let label = match p {
                    Prompt::Password { user, host } => tr!("sshPrompts.password_of", user = user.as_str(), host = host.as_str()),
                    Prompt::Passphrase { key } => tr!("sshPrompts.passphrase_of", key = key.as_str()),
                    Prompt::HostKey { .. } => String::new(),
                };
                v_flex()
                    .p_6()
                    .gap_3()
                    .child(title(tr!("sshPrompts.connecting_to", alias = alias)))
                    .children(self.secret.as_ref().map(|i| v_flex().gap(px(6.)).child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).child(label)).child(dialog::field(i, window, cx))))
                    .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(tr!("sshPrompts.it_is_not_saved_it")))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(button("ssh-cancel", tr!("sshPrompts.cancel"), Variant::Secondary, false, cx).on_click(refuse))
                            .child(button("ssh-ok", tr!("sshPrompts.ok"), Variant::Primary, false, cx).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))),
                    )
            }
        }
    }
}

/// « Hôtes SSH »: the hosts of `~/.ssh/config` and their state; connect, disconnect, reconnect; a connected host's
/// listening ports (forwarded here on demand) and busiest processes.
pub struct SshHostsDialog {
    shell: Arc<Shell>,
    names: Vec<String>,
    live: Vec<HostState>,
    busy: Option<String>,
    /// The host whose ports and processes show, and what was read of it.
    details: Option<String>,
    info: Option<SshInspect>,
    _changes: Task<()>,
}

impl SshHostsDialog {
    pub fn open(shell: Arc<Shell>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let mut changed = shell.ssh_changed();
            let changes = cx.spawn(async move |this, cx| {
                while changed.next().await.is_some() {
                    if this.update(cx, |this: &mut SshHostsDialog, cx| this.load(cx)).is_err() {
                        break;
                    }
                }
            });
            let mut this = SshHostsDialog { names: shell.ssh_hosts(), shell, live: Vec::new(), busy: None, details: None, info: None, _changes: changes };
            this.load(cx);
            this
        });
        modal::open(view.into(), 520. + 32., 16., window, cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = self.shell.ssh_status();
        cx.spawn(async move |this, cx| {
            let live = reading.await;
            this.update(cx, |this, cx| {
                this.live = live;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn connect(&mut self, alias: String, window: &mut Window, cx: &mut Context<Self>) {
        let asks = prompts(window, cx);
        let connecting = self.shell.ssh_connect(alias.clone(), asks);
        self.run(alias, async move { connecting.await }, window, cx);
    }

    fn disconnect(&mut self, alias: String, window: &mut Window, cx: &mut Context<Self>) {
        let closing = self.shell.ssh_disconnect(alias.clone());
        self.run(alias, async move {
            closing.await;
            Ok(())
        }, window, cx);
    }

    fn run(&mut self, alias: String, work: impl std::future::Future<Output = Result<(), String>> + 'static, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = Some(alias);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let out = work.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = None;
                if let Err(e) = out {
                    dialog::fail(e, window, cx);
                }
                this.load(cx);
            })
            .ok();
        })
        .detach();
    }

    fn inspect(&mut self, cx: &mut Context<Self>) {
        let Some(alias) = self.details.clone() else { return };
        let reading = self.shell.ssh_inspect(alias.clone());
        cx.spawn(async move |this, cx| {
            let out = reading.await;
            this.update(cx, |this, cx| {
                if this.details.as_deref() == Some(alias.as_str()) {
                    match out {
                        Ok(info) => this.info = Some(info),
                        Err(_) => this.details = None,
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn forward(&mut self, port: u16, stop: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alias) = self.details.clone() else { return };
        let forwarding = self.shell.ssh_forward(alias, port, stop);
        cx.spawn_in(window, async move |this, cx| {
            let out = forwarding.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(e) = out {
                    dialog::fail(e, window, cx);
                }
                this.inspect(cx);
            })
            .ok();
        })
        .detach();
    }

    fn details(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let Some(info) = &self.info else {
            return div().px_2().pb_2().text_size(px(12.)).text_color(muted).child(tr!("sshHostsDialog.reading"));
        };
        let heading = |t: &'static str| div().font_weight(FontWeight::MEDIUM).text_color(muted).child(t);
        let mut out = v_flex().gap_2().px_2().pb_2().text_size(px(12.)).child(heading(tr!("sshHostsDialog.listening_ports")));
        if info.ports.is_empty() {
            out = out.child(div().text_color(muted).child(tr!("sshHostsDialog.none_or_ss_missing_on")));
        }
        for (i, p) in info.ports.iter().enumerate() {
            let local = info.forwards.iter().find(|(r, _)| *r == p.port).map(|(_, l)| *l);
            let port = p.port;
            out = out.child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(56.)).flex_shrink_0().font_family("JetBrains Mono").child(p.port.to_string()))
                    .child(div().min_w_0().flex_1().truncate().text_color(muted).child(format!("{} · {}", p.process.as_deref().unwrap_or("—"), p.address)))
                    .children(local.map(|l| {
                        div().id(("ssh-local", i)).font_family("JetBrains Mono").text_color(theme.primary).hover(|s| s.underline()).child(format!("localhost:{l}")).on_click(move |_, _, cx| cx.open_url(&format!("http://localhost:{l}")))
                    }))
                    .child(button(("ssh-fwd", i), if local.is_some() { tr!("sshHostsDialog.stop") } else { tr!("sshHostsDialog.forward") }, Variant::Secondary, false, cx).on_click(cx.listener(move |this, _, window, cx| this.forward(port, local.is_some(), window, cx)))),
            );
        }
        out.child(div().pt_1().child(heading(tr!("sshHostsDialog.processes_most_active")))).child(
            v_flex().id("ssh-procs").max_h(px(160.)).overflow_y_scroll().font_family("JetBrains Mono").text_size(px(11.5)).children(info.processes.iter().map(|p| {
                h_flex()
                    .gap_2()
                    .child(div().w(px(48.)).flex_shrink_0().text_right().child(p.pid.to_string()))
                    .child(div().w(px(48.)).flex_shrink_0().text_right().child(format!("{:.1}%", p.cpu)))
                    .child(div().min_w_0().flex_1().truncate().child(p.command.clone()))
            })),
        )
    }
}

impl Render for SshHostsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = crate::style::tokens(cx);
        let muted = theme.muted_foreground;
        let mut all: Vec<String> = self.live.iter().map(|h| h.alias.clone()).collect();
        for n in &self.names {
            if !all.contains(n) {
                all.push(n.clone());
            }
        }
        let mut list = v_flex().id("ssh-hosts").max_h(window.viewport_size().height * 0.5).overflow_y_scroll().gap_1();
        for (i, alias) in all.iter().enumerate() {
            let h = self.live.iter().find(|x| &x.alias == alias);
            let state = h.map_or("offline", |h| h.state);
            let (dot, label) = match state {
                "connected" => (theme.primary, tr!("sshHostsDialog.connected")),
                "reconnecting" => (t.accent_2, tr!("sshHostsDialog.reconnecting")),
                _ => (muted.opacity(0.4), tr!("sshHostsDialog.not_connected")),
            };
            let mut sub = label.to_string();
            if let Some(h) = h.filter(|h| h.projects > 0) {
                sub = format!("{sub} · {}", trn!("count.project_one", "count.project_other", h.projects));
            }
            if let Some(m) = h.and_then(|h| h.message.clone()) {
                sub = format!("{sub} · {m}");
            }
            let busy = self.busy.is_some();
            let a = alias.clone();
            let main = if state == "offline" {
                button(("ssh-connect", i), tr!("sshHostsDialog.connect"), Variant::Secondary, false, cx).map(|b| if busy { b.opacity(0.5) } else { b.on_click(cx.listener(move |this, _, window, cx| this.connect(a.clone(), window, cx))) })
            } else {
                button(("ssh-disconnect", i), tr!("sshHostsDialog.disconnect"), Variant::Secondary, false, cx).map(|b| if busy { b.opacity(0.5) } else { b.on_click(cx.listener(move |this, _, window, cx| this.disconnect(a.clone(), window, cx))) })
            };
            let shown = self.details.as_deref() == Some(alias.as_str()) && state == "connected";
            let (a2, a3) = (alias.clone(), alias.clone());
            let row = h_flex()
                .id(("ssh-host", i))
                .items_center()
                .gap_3()
                .rounded(px(8.))
                .px_2()
                .py(px(6.))
                .hover(|s| s.bg(theme.list_hover))
                .child(div().size_2().flex_shrink_0().rounded_full().bg(dot))
                .child(v_flex().min_w_0().flex_1().child(div().truncate().font_family("JetBrains Mono").text_size(px(13.)).line_height(px(17.)).child(alias.clone())).child(div().truncate().text_size(px(11.5)).line_height(px(15.)).text_color(muted).child(sub)))
                .when(self.busy.as_deref() == Some(alias.as_str()), |r| r.child(div().text_color(muted).child(spinner(("ssh-spin", i)))))
                .child(main)
                .when(state == "reconnecting", |r| r.child(button(("ssh-reconnect", i), tr!("sshHostsDialog.reconnect"), Variant::Secondary, false, cx).map(|b| if busy { b.opacity(0.5) } else { b.on_click(cx.listener(move |this, _, window, cx| this.connect(a2.clone(), window, cx))) })))
                .when(state == "connected", |r| {
                    r.child(button(("ssh-details", i), if shown { tr!("sshHostsDialog.hide") } else { tr!("sshHostsDialog.ports_and_processes") }, Variant::Secondary, false, cx).on_click(cx.listener(move |this, _, _, cx| {
                        let open = this.details.as_deref() != Some(a3.as_str());
                        this.details = open.then(|| a3.clone());
                        this.info = None;
                        this.inspect(cx);
                        cx.notify();
                    })))
                });
            list = list.child(v_flex().child(row).when(shown, |s| s.child(self.details(cx))));
        }
        v_flex()
            .p_6()
            .gap_3()
            .child(title(tr!("sshHostsDialog.ssh_hosts")))
            .when(all.is_empty(), |s| s.child(div().text_size(px(13.)).line_height(px(19.5)).text_color(muted).child(tr!("sshHostsDialog.no_host_in_ssh_config"))))
            .child(list)
            .child(h_flex().justify_end().pt_1().child(button("ssh-close", tr!("sshHostsDialog.close"), Variant::Primary, false, cx).on_click(|_, window, cx| modal::close(window, cx))))
    }
}
