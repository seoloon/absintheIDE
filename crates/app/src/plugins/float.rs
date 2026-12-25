//! What floats over a panel: popovers (the menus' surface) and dialogs (the modal's), drawn by the panel so they go
//! with it. Opening and closing is the IDE's own business; the plugin hears of it only with `change`.
use gpui_kit::base::FocusTrapElement as _;
use super::draw::reachable;
use std::collections::BTreeMap;

use absinthe_i18n::tr;
use absinthe_plugins::view::Node;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::draw::{disabled, element_key, found};
use super::panel::PluginPanel;
use crate::ui::{icon, menu, modal};

fn is_open(shown: &BTreeMap<String, String>, id: &str) -> bool {
    shown.get(id).is_some_and(|v| v == "true")
}

/// Where the first open dialog is (`dialog`), or popover.
fn first_open(items: &[Node], shown: &BTreeMap<String, String>, dialog: bool) -> Option<Vec<usize>> {
    items.iter().enumerate().find_map(|(i, n)| match n {
        Node::Dialog { id, .. } if dialog && is_open(shown, id) => Some(vec![i]),
        Node::Popover { id, .. } if !dialog && is_open(shown, id) => Some(vec![i]),
        n => first_open(n.items(), shown, dialog).map(|rest| std::iter::once(i).chain(rest).collect()),
    })
}

impl PluginPanel {
    pub(super) fn popover(&self, node: &Node, path: &[usize], key: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let Node::Popover { id, trigger, items, change, .. } = node else { return div().into_any_element() };
        let (id, change, open) = (id.clone(), *change, is_open(&self.shown, id));
        // As drawn: the widget closes itself on the same press, before this box hears of it.
        let held = self.widget_open(cx);
        let bounds = self.canvases.get(&format!("popover:{id}")).cloned().unwrap_or_default();
        let seen = bounds.clone();
        let button = div().flex().on_children_prepainted(move |b, _, _| {
            if let Some(b) = b.first() {
                seen.set(*b);
            }
        });
        let button = button.child(self.pressable(trigger, key, cx).when(!disabled(trigger), |b| {
            b.on_click(cx.listener({
                let name = id.clone();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.toggle(&name, !open, true, change, window, cx);
                }
            }))
        }));
        let content = open.then(|| {
            let name = id.clone();
            // It may stand outside the panel: it says whose it is, as a dialog does.
            let from = div().flex_shrink_0().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(tr!("rs.app.plugins.dialog_from", name = self.name.clone()));
            // The plugin's elements scroll and are cut in their own box: none can be laid over the line above.
            let body = v_flex().id(ElementId::Name(element_key(path, Some(&format!("popover-body:{id}"))))).relative().flex_1().min_h_0().overflow_y_scroll().gap_2().children(self.nodes(items, path, false, cx));
            let surface = menu::Menu::panel(cx)
                .id(ElementId::Name(element_key(path, Some(&format!("popover:{id}")))))
                .mt_1()
                .min_w(px(220.))
                .max_w(px(420.))
                .max_h(px(480.))
                .overflow_hidden()
                .p_3()
                .gap_2()
                .child(from)
                .child(body)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener({
                    let name = name.clone();
                    move |this, e: &MouseDownEvent, window, cx| {
                        // Its button closes it itself; a menu or a drop-down opened from it is part of it.
                        if !bounds.get().contains(&e.position) && !menu::is_open(window, cx) && !held {
                            this.toggle(&name, false, true, change, window, cx);
                        }
                    }
                }))
                .key_context("AbModal")
                .on_action(cx.listener(move |this, _: &modal::Close, window, cx| this.toggle(&name, false, true, change, window, cx)))
                .when(self.floating_id() == Some(id.as_str()), |s| s.track_focus(&self.float_focus));
            // `anchored` stands at its parent's corner: in a box of its own after the button, that is under it.
            div().child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(surface)).with_priority(10))
        });
        v_flex().flex_shrink_0().items_start().child(button).children(content).into_any_element()
    }

    /// The window's dialog: the first one open in the view, under the name of the extension.
    pub(super) fn dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Deferred> {
        let path = first_open(&self.view.items, &self.shown, true)?;
        let Node::Dialog { id, title, items, change, .. } = found(&self.view.items, &path)? else { return None };
        let (id, change) = (id.clone(), *change);
        let theme = cx.theme().clone();
        let viewport = window.viewport_size();
        let (muted, fg, hover) = (theme.muted_foreground, theme.foreground, theme.list_hover);
        let close = {
            let id = id.clone();
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.toggle(&id, false, true, change, window, cx)
        };
        let (by_cross, by_key, by_backdrop) = (close.clone(), close.clone(), close);
        let held = self.widget_open(cx);
        let cross = reachable(div().id("plugin-dialog-close"), cx.theme().ring)
            .size_7()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_color(muted)
            .hover(move |s| s.bg(hover).text_color(fg))
            .child(icon(IconName::X, 15.))
            .on_click(cx.listener(move |this, _, window, cx| by_cross(this, window, cx)));
        // The plugin chooses the title, never this line.
        let from = div().text_size(px(11.)).text_color(muted).child(tr!("rs.app.plugins.dialog_from", name = self.name.clone()));
        let header = h_flex()
            .flex_shrink_0()
            .items_start()
            .gap_2()
            .child(v_flex().flex_1().min_w_0().child(from).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.clone())))
            .child(cross);
        let body = v_flex().id(ElementId::Name(element_key(&path, Some("dialog-body")))).flex_1().min_h_0().overflow_y_scroll().gap_3().children(self.nodes(items, &path, false, cx));
        let surface = modal::surface(px(520.).min(viewport.width * 0.92), cx)
            .id("plugin-dialog")
            .key_context("AbModal")
            .track_focus(&self.float_focus)
            .on_action(cx.listener(move |this, _: &modal::Close, window, cx| by_key(this, window, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .max_h(viewport.height * 0.8)
            .p_4()
            .gap_3()
            .text_size(px(13.))
            .child(header)
            .child(body)
            // Tab goes round the dialog, never to the panel behind it.
            .focus_trap("plugin-dialog", &self.float_focus);
        let backdrop = div()
            .id("plugin-dialog-backdrop")
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.6))
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                if !held {
                    by_backdrop(this, window, cx)
                }
            }))
            .child(surface);
        Some(deferred(anchored().position(point(px(0.), px(0.))).child(backdrop)).with_priority(19))
    }

    /// The dialog or popover that has the keyboard.
    fn floating_id(&self) -> Option<&str> {
        self.floating.as_ref().map(|(id, _)| id.as_str())
    }

    /// Gives the keyboard to what has just opened, and back to where it was once closed: Escape needs it.
    pub(super) fn focus_floating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let top = first_open(&self.view.items, &self.shown, true).or_else(|| first_open(&self.view.items, &self.shown, false));
        let top = top.and_then(|path| match found(&self.view.items, &path)? {
            Node::Dialog { id, .. } | Node::Popover { id, .. } => Some(id.clone()),
            _ => None,
        });
        if top.as_deref() == self.floating_id() {
            return;
        }
        let before = self.floating.take().and_then(|(_, before)| before);
        match top {
            Some(id) => {
                self.floating = Some((id, before.or_else(|| window.focused(cx))));
                window.focus(&self.float_focus, cx);
            }
            // A click elsewhere already moved it.
            None => {
                if let Some(before) = before.filter(|_| window.focused(cx).is_none() || self.float_focus.contains_focused(window, cx)) {
                    window.focus(&before, cx);
                }
            }
        }
    }

    /// The panel is hidden or gone: nothing of it stays open.
    pub(super) fn close_floating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut open = Vec::new();
        absinthe_plugins::view::walk(&self.view.items, &mut |n| {
            if let Node::Dialog { id, change, .. } | Node::Popover { id, change, .. } = n
                && is_open(&self.shown, id)
            {
                open.push((id.clone(), *change));
            }
        });
        for (id, change) in open {
            self.toggle(&id, false, true, change, window, cx);
        }
    }
}
