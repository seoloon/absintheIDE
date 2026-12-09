//! `usePicker` (`ui/src/git/compare.tsx`) on cscl-ui's `CommandPalette`: a list to choose from (files of a commit,
//! branches), filtered as one types; `free` makes an entry of what is typed (a commit hash). Answers the chosen key,
//! `None` when dismissed.
use futures::channel::oneshot;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use absinthe_i18n::tr;

use crate::ui::{icon, kbd, modal};

actions!(picker, [Up, Down, Run, Close]);

pub fn bind_keys(cx: &mut App) {
    // On the field itself: they win over its own.
    for ctx in ["AbPicker > Input", "AbPicker"] {
        cx.bind_keys([KeyBinding::new("up", Up, Some(ctx)), KeyBinding::new("down", Down, Some(ctx)), KeyBinding::new("enter", Run, Some(ctx)), KeyBinding::new("escape", Close, Some(ctx))]);
    }
}

#[derive(Clone)]
pub struct PickItem {
    pub key: String,
    pub label: String,
    pub hint: Option<String>,
}

impl PickItem {
    pub fn new(key: impl Into<String>, label: impl Into<String>, hint: Option<String>) -> Self {
        Self { key: key.into(), label: label.into(), hint }
    }
}

type Free = fn(&str) -> Option<PickItem>;

struct Picker {
    title: String,
    items: Vec<PickItem>,
    free: Option<Free>,
    input: Entity<InputState>,
    active: usize,
    answer: Option<oneshot::Sender<Option<String>>>,
    scroll: ScrollHandle,
    _input: Subscription,
}

/// Shows the picker in this window: `title` over the list, `placeholder` in the field.
pub fn pick(title: String, placeholder: String, items: Vec<PickItem>, free: Option<Free>, window: &mut Window, cx: &mut App) -> oneshot::Receiver<Option<String>> {
    let (tx, rx) = oneshot::channel();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe(&input, |this: &mut Picker, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        });
        Picker { title, items, free, input, active: 0, answer: Some(tx), scroll: ScrollHandle::new(), _input: sub }
    });
    modal::open_top(view.into(), 576., window, cx);
    rx
}

impl Picker {
    /// The groups shown: what is typed (`free`), then the items matching it (300 at most).
    fn groups(&self, cx: &App) -> Vec<(String, Vec<PickItem>)> {
        let q = self.input.read(cx).value().trim().to_string();
        let query = q.to_lowercase();
        let mut out = Vec::new();
        if let Some(typed) = self.free.filter(|_| !q.is_empty()).and_then(|f| f(&q)) {
            out.push((tr!("compare.typed_revision").to_string(), vec![typed]));
        }
        let items: Vec<PickItem> = self.items.iter().filter(|i| i.label.to_lowercase().contains(&query)).take(300).cloned().collect();
        out.push((self.title.clone(), items));
        out.retain(|(_, items)| !items.is_empty());
        out
    }

    fn flat(&self, cx: &App) -> Vec<PickItem> {
        self.groups(cx).into_iter().flat_map(|(_, items)| items).collect()
    }

    fn finish(&mut self, key: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        modal::close(window, cx);
        // The modal closes before the chosen item runs (`CommandPalette`).
        if let Some(tx) = self.answer.take() {
            cx.defer(move |_| drop(tx.send(key)));
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.flat(cx).len().max(1) as isize;
        self.active = ((self.active.min(n as usize - 1) as isize + by).rem_euclid(n)) as usize;
        // The list's children are each group's title, then its rows.
        let (mut seen, mut child) = (0, 0);
        for (_, items) in self.groups(cx) {
            child += 1;
            if self.active < seen + items.len() {
                child += self.active - seen;
                break;
            }
            seen += items.len();
            child += items.len();
        }
        self.scroll.scroll_to_item(child);
        cx.notify();
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        // Closed by the backdrop: dismissed.
        if let Some(tx) = self.answer.take() {
            let _ = tx.send(None);
        }
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (muted, fg, hover) = (theme.muted_foreground, theme.foreground, theme.list_hover);
        let groups = self.groups(cx);
        let n: usize = groups.iter().map(|g| g.1.len()).sum();
        let current = self.active.min(n.saturating_sub(1));
        let mut index = 0usize;
        let list = groups.into_iter().flat_map(|(title, items)| {
            std::iter::once(div().px_3().pb_1().pt_2().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(title).into_any_element())
                .chain(items.into_iter().map(|item| {
                    let i = index;
                    index += 1;
                    let key = item.key.clone();
                    h_flex()
                        .id(("picker-row", i))
                        .w_full()
                        .items_center()
                        .gap_3()
                        .rounded(px(8.))
                        .px_3()
                        .py_2()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(fg)
                        .when(i == current, |s| s.bg(hover))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.active != i {
                                this.active = i;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| this.finish(Some(key.clone()), window, cx)))
                        .child(div().w_4().flex_shrink_0())
                        .child(div().flex_1().min_w_0().truncate().child(item.label))
                        .children(item.hint.map(|h| div().flex_shrink_0().text_size(px(12.)).text_color(muted).child(h)))
                        .into_any_element()
                }))
                .collect::<Vec<_>>()
        });
        v_flex()
            .key_context("AbPicker")
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Run, window, cx| {
                let key = this.flat(cx).get(this.active).map(|i| i.key.clone());
                if key.is_some() {
                    this.finish(key, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Close, window, cx| this.finish(None, window, cx)))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .px_4()
                    .child(icon(IconName::Search, 16.).flex_shrink_0().text_color(muted))
                    .child(div().h_12().flex().items_center().flex_1().min_w_0().child(Input::new(&self.input).appearance(false).px_0().text_size(px(16.))))
                    .child(kbd(tr!("compare.esc"), cx)),
            )
            .child(
                v_flex()
                    .id("picker-list")
                    .track_scroll(&self.scroll)
                    .max_h(px(448.))
                    .overflow_y_scroll()
                    .p_1()
                    .when(n == 0, |s| s.child(div().px_3().py_6().text_center().text_size(px(12.)).text_color(muted).child(tr!("compare.no_result"))))
                    .children(list),
            )
    }
}
