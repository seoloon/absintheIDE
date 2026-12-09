//! « Remotes… » (`RemotesDialog.tsx`): each remote with its URLs (never a password), Fetch, Renommer, Changer l'URL,
//! Supprimer (confirmed, naming what is forgotten); « Ajouter un remote ».
use absinthe_git::refs::Remote;
use absinthe_git::write::GitOp;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::history_panel::forge_name;
use super::Workbench;
use crate::ui::dialog::{self, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, modal, Variant};

pub fn open(wb: WeakEntity<Workbench>, window: &mut Window, cx: &mut App) {
    let Some(w) = wb.upgrade() else { return };
    let view = cx.new(|cx| {
        // Read again when a write ends (an added, renamed or removed remote).
        cx.observe(&w, |d: &mut Remotes, w, cx| {
            let done = w.read(cx).git_done;
            if done != d.done {
                d.done = done;
                d.load(cx);
            }
        })
        .detach();
        let mut d = Remotes { wb: wb.clone(), remotes: None, error: None, done: w.read(cx).git_done };
        d.load(cx);
        d
    });
    modal::open(view.into(), 560. + 32., 16., window, cx);
}

struct Remotes {
    wb: WeakEntity<Workbench>,
    remotes: Option<Vec<Remote>>,
    error: Option<String>,
    done: usize,
}

impl Remotes {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.wb.upgrade() else { return };
        let reading = w.read(cx).project.git_remotes();
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |d, cx| {
                match read {
                    Ok(r) => d.remotes = Some(r),
                    Err(e) => d.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn run(wb: &WeakEntity<Workbench>, op: GitOp, window: &mut Window, cx: &mut App) {
    drop(wb.update(cx, |w, cx| w.run_op(op, window, cx)));
}

/// Asks one value, then runs what it makes.
fn ask(wb: WeakEntity<Workbench>, prompt: Prompt, op: impl FnOnce(String) -> Option<GitOp> + 'static, window: &mut Window, cx: &mut App) {
    let answer = dialog::prompt(prompt, window, cx);
    window
        .spawn(cx, async move |cx| {
            let Ok(Some(value)) = answer.await else { return };
            if let Some(op) = op(value) {
                cx.update(|window, cx| run(&wb, op, window, cx)).ok();
            }
        })
        .detach();
}

fn add(wb: WeakEntity<Workbench>, first: bool, window: &mut Window, cx: &mut App) {
    let p = Prompt { title: tr!("remotesDialog.add_a_remote").into(), label: Some(tr!("remotesDialog.name").into()), initial: if first { "origin".into() } else { String::new() }, confirm_label: tr!("remotesDialog.next").into(), ..Default::default() };
    let answer = dialog::prompt(p, window, cx);
    window
        .spawn(cx, async move |cx| {
            let Ok(Some(name)) = answer.await else { return };
            cx.update(|window, cx| {
                let p = Prompt { title: tr!("remotesDialog.url_of", name = name.as_str()).into(), label: Some("URL".into()), confirm_label: tr!("remotesDialog.add").into(), ..Default::default() };
                ask(wb, p, move |url| Some(GitOp::AddRemote { name, url }), window, cx);
            })
            .ok();
        })
        .detach();
}

fn rename(wb: WeakEntity<Workbench>, name: String, window: &mut Window, cx: &mut App) {
    let p = Prompt { title: tr!("remotesDialog.rename_remote", name = name.as_str()).into(), label: Some(tr!("remotesDialog.new_name").into()), initial: name.clone(), confirm_label: tr!("remotesDialog.rename").into(), ..Default::default() };
    ask(wb, p, move |to| (to != name).then_some(GitOp::RenameRemote { from: name, to }), window, cx);
}

fn set_url(wb: WeakEntity<Workbench>, name: String, fetch_url: &str, window: &mut Window, cx: &mut App) {
    // The URL shown has no credentials (`•••@`): never written back as a user name, nor the old one carried over.
    let shown = fetch_url.replace("://•••@", "://");
    let p = Prompt { title: tr!("remotesDialog.url_of_2", name = name.as_str()).into(), label: Some("URL".into()), initial: shown.clone(), confirm_label: tr!("remotesDialog.change_url").into(), ..Default::default() };
    ask(wb, p, move |url| (url != shown).then_some(GitOp::SetRemoteUrl { name, url }), window, cx);
}

impl Render for Remotes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (muted, hover) = (theme.muted_foreground, theme.list_hover);
        let running = self.wb.upgrade().is_some_and(|w| w.read(cx).git_running > 0);
        let action = &|id: (&'static str, usize), label: SharedString, danger: bool, disabled: bool, on: Box<dyn Fn(&mut Window, &mut App)>| {
            let (danger_c, fg) = (theme.danger, theme.foreground);
            div()
                .id(id)
                .whitespace_nowrap()
                .rounded(px(6.))
                .px(px(6.))
                .py(px(2.))
                .text_size(px(12.))
                .text_color(muted)
                .when(disabled, |s| s.opacity(0.5))
                .when(!disabled, |s| s.hover(move |s| s.bg(hover).text_color(if danger { danger_c } else { fg })).on_click(move |_, window, cx| on(window, cx)))
                .child(label)
        };
        let rows = self.remotes.iter().flatten().enumerate().map(|(i, r)| {
            let wb = self.wb.clone();
            let menu_for = {
                let (wb, r) = (wb.clone(), r.clone());
                move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    let items = vec![
                        Entry::item("Fetch", {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            move |window, cx| run(&wb, GitOp::Fetch { remote: Some(name.clone()), prune: false }, window, cx)
                        })
                        .icon(IconName::Download)
                        .disabled(running),
                        Entry::item(tr!("remotesDialog.rename_2"), {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            move |window, cx| rename(wb.clone(), name.clone(), window, cx)
                        })
                        .icon(IconName::Pencil),
                        Entry::item(tr!("remotesDialog.change_url_2"), {
                            let (wb, name, url) = (wb.clone(), r.name.clone(), r.fetch_url.clone());
                            move |window, cx| set_url(wb.clone(), name.clone(), &url, window, cx)
                        })
                        .icon(IconName::Link),
                        Entry::item(tr!("remotesDialog.copy_url"), {
                            let url = r.fetch_url.clone();
                            move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                        })
                        .icon(IconName::Copy),
                        Entry::item(tr!("remotesDialog.open_on", value = r.web.as_deref().map_or("GitHub".to_string(), forge_name).as_str()), {
                            let web = r.web.clone();
                            move |_, cx| {
                                if let Some(w) = &web {
                                    cx.open_url(w)
                                }
                            }
                        })
                        .icon(IconName::ExternalLink)
                        .disabled(r.web.is_none()),
                        Entry::Separator,
                        Entry::item(tr!("remotesDialog.delete"), {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            move |window, cx| run(&wb, GitOp::RemoveRemote { name: name.clone() }, window, cx)
                        })
                        .svg("brand/trash-2.svg")
                        .danger(),
                    ];
                    menu::show(items, e.position, false, window, cx);
                    cx.stop_propagation();
                }
            };
            let url = |text: String| div().font_family("JetBrains Mono").text_size(px(11.5)).text_color(muted).child(text);
            v_flex()
                .gap_1()
                .py(px(10.))
                .when(i > 0, |s| s.border_t_1().border_color(theme.border))
                .on_mouse_down(MouseButton::Right, menu_for)
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x_2()
                        .gap_y_1()
                        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(r.name.clone()))
                        .child(div().flex_1())
                        .child(action(("remote-fetch", i), "Fetch".into(), false, running, {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            Box::new(move |window, cx| run(&wb, GitOp::Fetch { remote: Some(name.clone()), prune: false }, window, cx))
                        }))
                        .child(action(("remote-rename", i), tr!("remotesDialog.rename_2").into(), false, false, {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            Box::new(move |window, cx| rename(wb.clone(), name.clone(), window, cx))
                        }))
                        .child(action(("remote-url", i), tr!("remotesDialog.change_url_2").into(), false, false, {
                            let (wb, name, u) = (wb.clone(), r.name.clone(), r.fetch_url.clone());
                            Box::new(move |window, cx| set_url(wb.clone(), name.clone(), &u, window, cx))
                        }))
                        .child(action(("remote-remove", i), tr!("remotesDialog.delete").into(), true, false, {
                            let (wb, name) = (wb.clone(), r.name.clone());
                            Box::new(move |window, cx| run(&wb, GitOp::RemoveRemote { name: name.clone() }, window, cx))
                        })),
                )
                .child(url(r.fetch_url.clone()))
                .when(!r.push_url.is_empty() && r.push_url != r.fetch_url, |s| s.child(url(format!("{} {}", tr!("remotesDialog.push"), r.push_url))))
        });
        let first = self.remotes.as_ref().is_none_or(|r| r.is_empty());
        let wb = self.wb.clone();
        v_flex()
            .max_h(window.viewport_size().height * 0.8)
            .p_6()
            .gap_3()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child("Remotes"))
            .child(
                v_flex()
                    .id("remotes-list")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .children(self.error.clone().map(|e| div().text_size(px(12.)).text_color(theme.danger).child(e)))
                    .when(self.remotes.as_ref().is_some_and(|r| r.is_empty()), |s| s.child(div().text_size(px(12.5)).text_color(muted).child(tr!("remotesDialog.no_remote"))))
                    .children(rows),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(button("remotes-add", tr!("remotesDialog.add_a_remote_2"), Variant::Secondary, false, cx).on_click(move |_, window, cx| add(wb.clone(), first, window, cx)))
                    .child(button("remotes-close", tr!("remotesDialog.close"), Variant::Secondary, false, cx).on_click(|_, window, cx| modal::close(window, cx))),
            )
    }
}

