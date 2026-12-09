//! « Pull request » (`PullRequestCard.tsx`, bottom of « Historique »): the current branch's pull request read by the
//! user's `gh`, its state and checks; « Créer une pull request » (`CreatePrDialog.tsx`); without gh « Ouvrir dans le
//! navigateur » and « Installer GitHub CLI »; gh not logged in: « Se connecter ».
use absinthe_git::forge::{PrLookup, PullRequest, GH_INSTALL, GH_LOGIN};
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Workbench;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, modal, switch, Side, Tipped as _, Variant};

/// What `git_pr` answered: the lookup (`None`: gh is not installed), the remote's web page, the default base.
pub type PrInfo = (Option<PrLookup>, Option<String>, String);

/// « 2 vérifications passées », « 1 vérification échouée · 3 en cours ».
fn checks_text(pr: &PullRequest) -> String {
    let c = pr.checks;
    let plural = |n: u32, one: SharedString, many: SharedString| format!("{n} {}", if n > 1 { many } else { one });
    let mut parts = Vec::new();
    if c.failed > 0 {
        parts.push(plural(c.failed, tr!("history.check_failed").into(), tr!("history.checks_failed").into()));
    }
    if c.passed > 0 {
        parts.push(plural(c.passed, tr!("history.check_passed").into(), tr!("history.checks_passed").into()));
    }
    if c.pending > 0 {
        parts.push(tr!("rs.app.history.pending", n = c.pending).to_string());
    }
    if parts.is_empty() { tr!("history.no_check").to_string() } else { parts.join(" · ") }
}

/// « BROUILLON #12 », « OUVERTE #12 », « FUSIONNÉE #12 », « FERMÉE #12 ».
fn pr_badge(pr: &PullRequest) -> String {
    let state = match pr.state.as_str() {
        "MERGED" => tr!("history.merged"),
        "CLOSED" => tr!("history.closed"),
        _ if pr.draft => tr!("history.draft"),
        _ => tr!("history.open"),
    };
    format!("{} #{}", state.to_uppercase(), pr.number)
}

/// The exact command « Créer une pull request » runs (the description goes to its input).
fn create_command(title: &str, base: &str, draft: bool) -> String {
    let q = |s: &str| {
        if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_./:@+-".contains(c)) {
            s.to_string()
        } else {
            format!("\"{}\"", s.chars().flat_map(|c| if "\"\\$`".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>())
        }
    };
    format!("gh pr create --title {} --body-file - --base {}{}", q(title.trim()), q(base.trim()), if draft { " --draft" } else { "" })
}

/// `https://github.com/o/r` → `github.com/o/r`.
fn repo_label(web: &str) -> String {
    web.split_once("://").map_or(web, |(_, r)| r).to_string()
}

impl Workbench {
    /// Typed in a visible terminal, after the user read it (« Installer GitHub CLI », « Se connecter »).
    pub(super) fn gh_in_terminal(&mut self, title: String, command: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let c = Confirm { title, body: Some(format!("{}\n\n{command}", tr!("pullRequestCard.this_command_is_typed_in"))), confirm_label: tr!("pullRequestCard.open_terminal").into(), primary: true, ..Default::default() };
        let asked = dialog::confirm(c, window, cx);
        cx.spawn_in(window, async move |w, cx| {
            if let Ok(Answer::Yes) = asked.await {
                w.update_in(cx, |w, window, cx| {
                    let root = w.project.root.clone();
                    w.typed_terminal(&root, command.to_string(), window, cx)
                })
                .ok();
            }
        })
        .detach();
    }
}

/// The card's state, kept by the history panel: read when it shows, on another branch, after a push.
#[derive(Default)]
pub struct PrCard {
    pub info: Option<PrInfo>,
    pub loading: bool,
    /// The branch and the commits ahead it was read for.
    pub read_for: Option<(Option<String>, u32)>,
}

/// The card under the history: `branch` the current one, `head_subject` the new pull request's title.
pub fn card(card: &PrCard, branch: Option<String>, head_subject: String, wb: WeakEntity<Workbench>, reload: impl Fn(&mut Window, &mut App) + Clone + 'static, cx: &App) -> Div {
    let theme = cx.theme();
    let t = style::tokens(cx);
    let (muted, fg, hover) = (theme.muted_foreground, theme.foreground, theme.list_hover);
    let web = card.info.as_ref().and_then(|i| i.1.clone());
    let base = card.info.as_ref().map_or("main".to_string(), |i| i.2.clone());
    let found = match card.info.as_ref().and_then(|i| i.0.as_ref()) {
        Some(PrLookup::Found { pr }) => Some(pr.clone()),
        _ => None,
    };
    let repo = web.as_deref().map(repo_label);
    let prefix = repo.as_ref().map_or(String::new(), |r| format!("{r} · "));
    // GitHub's page for the branch (`git push` prints it): compare and create, or « View pull request ».
    let browse_url = web.as_ref().map(|w| match &branch {
        Some(b) if w.starts_with("https://github.com/") => format!("{w}/pull/new/{b}"),
        _ => w.clone(),
    });
    let open_url = found.as_ref().map(|p| p.url.clone()).filter(|u| u.starts_with("https://"));
    let create = {
        let (wb, branch, subject, base) = (wb.clone(), branch.clone(), head_subject.clone(), base.clone());
        let reload = reload.clone();
        move |window: &mut Window, cx: &mut App| {
            if let Some(branch) = branch.clone() {
                CreatePr::open(wb.clone(), branch, subject.clone(), base.clone(), reload.clone(), window, cx);
            }
        }
    };
    let browse = {
        let url = browse_url.clone();
        move |_: &mut Window, cx: &mut App| {
            if let Some(u) = &url {
                cx.open_url(u)
            }
        }
    };
    let in_terminal = |title: SharedString, command: &'static str| {
        let wb = wb.clone();
        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.gh_in_terminal(title.to_string(), command, window, cx)))
    };
    type Act = (SharedString, Box<dyn Fn(&mut Window, &mut App)>);
    let mut actions: Vec<Act> = Vec::new();
    let line: Option<AnyElement> = if branch.is_none() {
        Some(div().child(tr!("pullRequestCard.detached_head_no_pull_request")).into_any_element())
    } else if card.info.is_none() {
        card.loading.then(|| div().child(tr!("pullRequestCard.looking_for_the_pull_request")).into_any_element())
    } else {
        match card.info.as_ref().and_then(|i| i.0.as_ref()) {
            None => {
                if web.is_some() {
                    actions.push((tr!("pullRequestCard.open_in_browser").into(), Box::new(browse.clone())));
                }
                actions.push((tr!("pullRequestCard.install_github_cli").into(), Box::new(in_terminal(tr!("pullRequestCard.install_github_cli_2").into(), GH_INSTALL))));
                Some(div().child(tr!("pullRequestCard.github_cli_gh_is_not", value = prefix.as_str())).into_any_element())
            }
            Some(PrLookup::LoggedOut) => {
                actions.push((tr!("pullRequestCard.sign_in").into(), Box::new(in_terminal(tr!("pullRequestCard.sign_in_to_github_with").into(), GH_LOGIN))));
                if web.is_some() {
                    actions.push((tr!("pullRequestCard.open_in_browser").into(), Box::new(browse.clone())));
                }
                Some(div().child(tr!("pullRequestCard.gh_is_not_signed_in", value = prefix.as_str())).into_any_element())
            }
            Some(PrLookup::NoPullRequest) => {
                actions.push((tr!("pullRequestCard.create_a_pull_request").into(), Box::new(create.clone())));
                Some(div().child(tr!("pullRequestCard.no_pull_request_for", value = prefix.as_str(), branch = branch.as_deref().unwrap_or_default())).into_any_element())
            }
            Some(PrLookup::Failed { message }) => {
                actions.push((tr!("pullRequestCard.retry").into(), Box::new(reload.clone())));
                if web.is_some() {
                    actions.push((tr!("pullRequestCard.open_in_browser").into(), Box::new(browse.clone())));
                }
                Some(div().id("pr-failed").text_color(theme.danger).child(message.lines().next().unwrap_or_default().to_string()).tip(Side::Top, message.clone(), None::<&str>).into_any_element())
            }
            Some(PrLookup::Found { pr }) => {
                let place = repo.clone().unwrap_or_else(|| repo_label(&pr.url).rsplit_once("/pull/").map_or(pr.url.clone(), |(r, _)| r.to_string()));
                Some(div().child(format!("{place} · {}", checks_text(pr))).into_any_element())
            }
        }
    };
    let menu_items = {
        let (found_n, has_web, has_branch, gh) = (found.as_ref().map(|p| p.number), web.is_some() || open_url.is_some(), branch.is_some(), card.info.as_ref().is_some_and(|i| i.0.is_some()));
        let open_or_browse = {
            let (open_url, browse_url) = (open_url.clone(), browse_url.clone());
            move |_: &mut Window, cx: &mut App| {
                if let Some(u) = open_url.as_ref().or(browse_url.as_ref()) {
                    cx.open_url(u)
                }
            }
        };
        let (create, reload) = (create.clone(), reload.clone());
        move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            let items = vec![
                Entry::item(found_n.map_or_else(|| tr!("pullRequestCard.open_in_browser").into(), |n| SharedString::from(tr!("pullRequestCard.open", number = n).to_string())), open_or_browse.clone()).icon(IconName::ExternalLink).disabled(!has_web),
                Entry::item(tr!("pullRequestCard.create_a_pull_request_2"), create.clone()).icon(IconName::GitPullRequestCreate).disabled(!has_branch || found_n.is_some() || !gh),
                Entry::Separator,
                Entry::item(tr!("pullRequestCard.refresh"), reload.clone()).icon(IconName::RefreshCw).disabled(!has_branch),
            ];
            menu::show(items, e.position, false, window, cx);
        }
    };
    v_flex()
        .flex_shrink_0()
        .gap_2()
        .border_t_1()
        .border_color(theme.border)
        .px(px(14.))
        .py_3()
        .text_size(px(12.))
        .on_mouse_down(MouseButton::Right, menu_items)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(icon(IconName::GitBranch, 14.).flex_shrink_0().text_color(muted))
                .child(div().flex_1().text_color(fg).child("Pull request"))
                .children(found.as_ref().map(|pr| {
                    let url = open_url.clone();
                    div()
                        .id("pr-badge")
                        .flex()
                        .h(px(18.))
                        .flex_shrink_0()
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.primary.opacity(0.45))
                        .bg(t.accent_muted)
                        .px(px(6.))
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.primary)
                        .child(pr_badge(pr))
                        .tip(Side::Top, tr!("pullRequestCard.open_in_the_browser", number = pr.number), None::<&str>)
                        .on_click(move |_, _, cx| {
                            if let Some(u) = &url {
                                cx.open_url(u)
                            }
                        })
                })),
        )
        .children(line.map(|l| div().text_color(muted).child(l)))
        .when(!actions.is_empty(), |s| {
            s.child(h_flex().flex_wrap().gap_1().mx(px(-6.)).children(actions.into_iter().enumerate().map(|(i, (label, run))| {
                div().id(("pr-action", i)).rounded(px(8.)).px(px(6.)).py(px(2.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(fg).hover(move |s| s.bg(hover)).child(label).on_click(move |_, window, cx| run(window, cx))
            })))
        })
}

/// `CreatePrDialog`: title, description, base branch, draft; the exact `gh pr create` command shown before it runs.
struct CreatePr {
    wb: WeakEntity<Workbench>,
    branch: String,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    base: Entity<InputState>,
    draft: bool,
    busy: bool,
    error: Option<String>,
    done: Box<dyn Fn(&mut Window, &mut App)>,
}

impl CreatePr {
    fn open(wb: WeakEntity<Workbench>, branch: String, title: String, base: String, done: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let title = cx.new(|cx| InputState::new(window, cx).default_value(title));
            let body = cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 6));
            let base = cx.new(|cx| InputState::new(window, cx).default_value(base));
            for e in [&title, &base] {
                cx.observe(e, |_, _, cx| cx.notify()).detach();
            }
            CreatePr { wb, branch, title, body, base, draft: true, busy: false, error: None, done: Box::new(done) }
        });
        let title = view.read(cx).title.clone();
        modal::open(view.into(), 520. + 32., 16., window, cx);
        title.update(cx, |i, cx| i.focus(window, cx));
    }

    fn ready(&self, cx: &App) -> bool {
        !self.busy && !self.title.read(cx).value().trim().is_empty() && !self.base.read(cx).value().trim().is_empty()
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let Some(w) = self.wb.upgrade() else { return };
        let (title, body, base) = (self.title.read(cx).value().to_string(), self.body.read(cx).value().to_string(), self.base.read(cx).value().to_string());
        let creating = w.read(cx).project.git_pr_create(title, body, base, self.draft);
        self.busy = true;
        self.error = None;
        cx.spawn_in(window, async move |this, cx| {
            let result = creating.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(_) => {
                    modal::close(window, cx);
                    (this.done)(window, cx);
                }
                Err(e) => {
                    this.error = Some(e);
                    this.busy = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for CreatePr {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let ready = self.ready(cx);
        let label = |text: SharedString| div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).child(text);
        let command = create_command(&self.title.read(cx).value(), &self.base.read(cx).value(), self.draft);
        let body_focused = self.body.read(cx).focus_handle(cx).contains_focused(window, cx);
        v_flex()
            .p_6()
            .gap_3()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(tr!("createPrDialog.create_a_pull_request")))
            .child(
                h_flex()
                    .flex_wrap()
                    .text_size(px(12.5))
                    .text_color(muted)
                    .child(format!("{} ", tr!("createPrDialog.from")))
                    .child(div().font_family("JetBrains Mono").child(self.branch.clone()))
                    .child(tr!("createPrDialog.through_github_cli_gh_and")),
            )
            .child(v_flex().gap(px(6.)).child(label(tr!("createPrDialog.title").into())).child(dialog::field(&self.title, window, cx)))
            .child(
                v_flex().gap(px(6.)).child(label("Description".into())).child(
                    div()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if body_focused { theme.primary } else { theme.border })
                        .bg(t.surface_raised)
                        .px_3()
                        .py_2()
                        .text_size(px(14.))
                        .child(Textarea::new(&self.body).appearance(false)),
                ),
            )
            .child(
                h_flex()
                    .items_end()
                    .gap_4()
                    .child(v_flex().flex_1().gap(px(6.)).child(label(tr!("createPrDialog.base_branch").into())).child(dialog::field(&self.base, window, cx).font_family("JetBrains Mono")))
                    .child(
                        h_flex()
                            .h_9()
                            .items_center()
                            .gap_2()
                            .text_size(px(12.5))
                            .child(switch("pr-draft", self.draft, cx).on_click(cx.listener(|this, _, _, cx| {
                                this.draft = !this.draft;
                                cx.notify();
                            })))
                            .child(div().id("pr-draft-label").child(tr!("createPrDialog.draft")).on_click(cx.listener(|this, _, _, cx| {
                                this.draft = !this.draft;
                                cx.notify();
                            }))),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_size(px(12.)).text_color(muted).child(tr!("createPrDialog.command_run_the_description_goes")))
                    .child(div().rounded(px(8.)).bg(t.surface_raised).px_2().py_1().font_family("JetBrains Mono").text_size(px(12.)).child(command)),
            )
            .children(self.error.clone().map(|e| div().text_size(px(12.)).text_color(theme.danger).child(e)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(button("pr-cancel", tr!("createPrDialog.cancel"), Variant::Secondary, false, cx).when(!self.busy, |b| b.on_click(|_, window, cx| modal::close(window, cx))))
                    .child(
                        button("pr-create", tr!("createPrDialog.create_pull_request"), Variant::Primary, false, cx)
                            .when(self.busy, |b| b.child(icon(IconName::LoaderCircle, 14.).with_animation("pr-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))).flex_row_reverse())
                            .when(!ready, |b| b.opacity(0.5))
                            .when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::create_command;

    #[test]
    fn the_command_quotes_what_it_must() {
        assert_eq!(create_command("Fix", "main", true), "gh pr create --title Fix --body-file - --base main --draft");
        assert_eq!(create_command("Fix the $HOME \"bug\"", "main", false), "gh pr create --title \"Fix the \\$HOME \\\"bug\\\"\" --body-file - --base main");
    }
}
