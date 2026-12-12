//! cscl-ui `Menu`: one engine for right-click menus and « ⋯ » dropdowns. Icons, section labels, checkboxes, disabled and
//! danger items, one level of submenus (opened on hover after a grace delay), the shortcut as a keycap; ↑/↓ move, → opens a
//! submenu, ← and Escape close it, Enter runs. Closes on Escape, a click outside, or once an item ran.
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;
use crate::ui::{icon, kbd};

actions!(menu, [Up, Down, Confirm, Cancel, OpenSub, CloseSub]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", Up, Some("AbMenu")),
        KeyBinding::new("down", Down, Some("AbMenu")),
        KeyBinding::new("enter", Confirm, Some("AbMenu")),
        KeyBinding::new("escape", Cancel, Some("AbMenu")),
        KeyBinding::new("right", OpenSub, Some("AbMenu")),
        KeyBinding::new("left", CloseSub, Some("AbMenu")),
    ]);
}

pub type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// One row of a menu (`MenuEntry` of cscl-ui).
#[derive(Clone)]
pub enum Entry {
    Item { icon: Option<IconName>, svg: Option<&'static str>, label: SharedString, shortcut: Option<SharedString>, disabled: bool, danger: bool, run: Action },
    Check { label: SharedString, checked: bool, disabled: bool, run: Action },
    Label(SharedString),
    Separator,
    Submenu { icon: Option<IconName>, label: SharedString, items: Vec<Entry> },
}

impl Entry {
    pub fn item(label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Entry::Item { icon: None, svg: None, label: label.into(), shortcut: None, disabled: false, danger: false, run: Rc::new(run) }
    }

    pub fn check(label: impl Into<SharedString>, checked: bool, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Entry::Check { label: label.into(), checked, disabled: false, run: Rc::new(run) }
    }

    pub fn label(text: impl Into<SharedString>) -> Self {
        Entry::Label(text.into())
    }

    pub fn submenu(label: impl Into<SharedString>, icon: Option<IconName>, items: Vec<Entry>) -> Self {
        Entry::Submenu { icon, label: label.into(), items }
    }

    pub fn icon(mut self, name: IconName) -> Self {
        if let Entry::Item { icon, .. } = &mut self {
            *icon = Some(name);
        }
        self
    }

    /// An icon of the app's own (`brand/…`), for a Lucide icon the bundled set lacks.
    pub fn svg(mut self, path: &'static str) -> Self {
        if let Entry::Item { svg, .. } = &mut self {
            *svg = Some(path);
        }
        self
    }

    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        if let Entry::Item { shortcut, .. } = &mut self {
            *shortcut = Some(keys.into());
        }
        self
    }

    pub fn disabled(mut self, yes: bool) -> Self {
        match &mut self {
            Entry::Item { disabled, .. } | Entry::Check { disabled, .. } => *disabled = yes,
            _ => {}
        }
        self
    }

    pub fn danger(mut self) -> Self {
        if let Entry::Item { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }

    fn enabled(&self) -> bool {
        match self {
            Entry::Item { disabled, .. } | Entry::Check { disabled, .. } => !disabled,
            Entry::Submenu { .. } => true,
            _ => false,
        }
    }
}

/// How long an open submenu survives the pointer leaving it (a diagonal move toward it crosses a sibling).
const SUBMENU_GRACE: Duration = Duration::from_millis(300);

pub struct Menu {
    items: Vec<Entry>,
    focus: FocusHandle,
    /// The row the keyboard is on (none until ↑/↓: the menu takes the focus, not its first item).
    selected: Option<usize>,
    /// The open submenu, and the row the keyboard is on inside it.
    open: Option<usize>,
    sub_selected: Option<usize>,
    /// A submenu change waiting out the grace delay.
    pending: Option<Task<()>>,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Menu {
    pub fn new(items: Vec<Entry>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { items, focus, selected: None, open: None, sub_selected: None, pending: None }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn run(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let run = match entry {
            Entry::Item { run, disabled: false, .. } | Entry::Check { run, disabled: false, .. } => run.clone(),
            _ => return,
        };
        self.dismiss(cx);
        run(window, cx);
    }

    /// The list the keyboard moves in: the open submenu's when the keyboard entered it.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let (list, at) = match (self.open, self.sub_selected) {
            (Some(i), Some(_)) => match &self.items[i] {
                Entry::Submenu { items, .. } => (items.clone(), &mut self.sub_selected),
                _ => return,
            },
            _ => (self.items.clone(), &mut self.selected),
        };
        let enabled: Vec<usize> = list.iter().enumerate().filter(|(_, e)| e.enabled()).map(|(i, _)| i).collect();
        if enabled.is_empty() {
            return;
        }
        let pos = at.and_then(|a| enabled.iter().position(|i| *i == a));
        let next = match (pos, down) {
            (None, true) => 0,
            (None, false) => enabled.len() - 1,
            (Some(p), true) => (p + 1) % enabled.len(),
            (Some(p), false) => (p + enabled.len() - 1) % enabled.len(),
        };
        *at = Some(enabled[next]);
        cx.notify();
    }

    fn hover(&mut self, ix: usize, cx: &mut Context<Self>) {
        let submenu = matches!(self.items[ix], Entry::Submenu { .. });
        let target = submenu.then_some(ix);
        if self.open == target {
            self.pending = None;
            return;
        }
        if self.open.is_none() {
            self.open = target;
            self.sub_selected = None;
            cx.notify();
            return;
        }
        self.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SUBMENU_GRACE).await;
            this.update(cx, |this, cx| {
                this.open = target;
                this.sub_selected = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn rows(&self, items: &[Entry], selected: Option<usize>, sub: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let has_check = items.iter().any(|e| matches!(e, Entry::Check { .. }));
        items
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                let row = |id: ElementId, disabled: bool, danger: bool, on: bool| {
                    let (hover, danger_bg) = (theme.list_hover, theme.danger.opacity(0.1));
                    h_flex()
                        .id(id)
                        .w_full()
                        .items_center()
                        .gap_2()
                        .rounded(px(8.))
                        .px_3()
                        .py(px(6.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(if danger { theme.danger } else { theme.foreground })
                        .when(disabled, |s| s.opacity(0.5))
                        .when(on && !disabled, |s| s.bg(hover))
                        .when(!disabled, |s| s.hover(move |s| s.bg(if danger { danger_bg } else { hover })))
                };
                match entry {
                    Entry::Separator => div().my_1().h(px(1.)).bg(theme.border).into_any_element(),
                    Entry::Label(text) => div().px_3().pb_1().pt(px(6.)).text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(text.clone()).into_any_element(),
                    Entry::Item { icon: i, svg: path, label, shortcut, disabled, danger, .. } => {
                        let entry = entry.clone();
                        row(ElementId::NamedInteger(if sub { "sub".into() } else { "item".into() }, ix as u64), *disabled, *danger, selected == Some(ix))
                            .when(has_check, |s| s.child(div().w_3().flex_shrink_0()))
                            .when_some(*i, |s, i| s.child(icon(i, 14.).flex_shrink_0().text_color(if *danger { theme.danger } else { theme.muted_foreground })))
                            .when_some(*path, |s, p| s.child(svg().path(p).size(px(14.)).flex_shrink_0().text_color(if *danger { theme.danger } else { theme.muted_foreground })))
                            .child(div().min_w_0().truncate().when(shortcut.is_some(), |s| s.flex_1()).child(label.clone()))
                            .when_some(shortcut.clone(), |s, k| s.child(div().ml_4().flex_shrink_0().child(kbd(k, cx))))
                            .when(!sub, |s| s.on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.hover(ix, cx) })))
                            .on_click(cx.listener(move |this, _, window, cx| this.run(&entry, window, cx)))
                            .into_any_element()
                    }
                    Entry::Check { label, checked, disabled, .. } => {
                        let entry = entry.clone();
                        row(ElementId::NamedInteger(if sub { "sub".into() } else { "item".into() }, ix as u64), *disabled, false, selected == Some(ix))
                            .child(div().w_3().flex_shrink_0().text_color(theme.primary).when(*checked, |s| s.child(icon(IconName::Check, 12.))))
                            .child(div().min_w_0().truncate().child(label.clone()))
                            .when(!sub, |s| s.on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.hover(ix, cx) })))
                            .on_click(cx.listener(move |this, _, window, cx| this.run(&entry, window, cx)))
                            .into_any_element()
                    }
                    Entry::Submenu { icon: i, label, items } => {
                        let open = self.open == Some(ix);
                        let panel = open.then(|| {
                            let rows = self.rows(items, self.sub_selected, true, window, cx);
                            Self::panel(cx).absolute().top(px(-5.)).left_full().ml_1().min_w(px(180.)).children(rows)
                        });
                        div()
                            .relative()
                            .child(
                                row(ElementId::NamedInteger("submenu".into(), ix as u64), false, false, open || selected == Some(ix))
                                    .when(has_check, |s| s.child(div().w_3().flex_shrink_0()))
                                    .when_some(*i, |s, i| s.child(icon(i, 14.).flex_shrink_0().text_color(theme.muted_foreground)))
                                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                                    .child(icon(IconName::ChevronRight, 12.).flex_shrink_0().text_color(theme.muted_foreground))
                                    .on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.hover(ix, cx) }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pending = None;
                                        this.open = Some(ix);
                                        cx.notify();
                                    })),
                            )
                            .children(panel)
                            .into_any_element()
                    }
                }
            })
            .collect()
    }

    /// The menu's box: `rounded-lg border border-border bg-surface p-1 shadow-float`.
    fn panel(cx: &App) -> Div {
        let theme = cx.theme();
        v_flex()
            .occlude()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .p_1()
            .shadow(style::tokens(cx).shadow_float())
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.items.clone();
        let rows = self.rows(&items, self.selected, false, window, cx);
        Self::panel(cx)
            .id("menu")
            .key_context("AbMenu")
            .track_focus(&self.focus)
            .min_w(px(200.))
            .max_w(px(320.))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &Cancel, _, cx| {
                if this.sub_selected.is_some() {
                    this.sub_selected = None;
                    this.open = None;
                    cx.notify();
                } else {
                    this.dismiss(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseSub, _, cx| {
                this.sub_selected = None;
                this.open = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenSub, _, cx| {
                if let Some(i) = this.selected.filter(|i| matches!(this.items[*i], Entry::Submenu { .. })) {
                    this.open = Some(i);
                    this.sub_selected = None;
                    this.step(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                let entry = match (this.open, this.sub_selected, this.selected) {
                    (Some(i), Some(j), _) => match &this.items[i] {
                        Entry::Submenu { items, .. } => items.get(j).cloned(),
                        _ => None,
                    },
                    (_, _, Some(i)) => this.items.get(i).cloned(),
                    _ => None,
                };
                match entry {
                    Some(Entry::Submenu { .. }) => {
                        this.open = this.selected;
                        this.step(true, cx);
                    }
                    Some(e) => this.run(&e, window, cx),
                    None => {}
                }
            }))
            .children(rows)
    }
}

/// The open menu (one at a time, as in the Tauri app), drawn by the window it was opened in.
#[derive(Default)]
struct Layer(Option<Shown>);

struct Shown {
    window: AnyWindowHandle,
    at: Point<Pixels>,
    end: bool,
    menu: Entity<Menu>,
    /// What had the focus: it takes it back, unless the item run moved it.
    back: Option<FocusHandle>,
    /// Its size, known after its first frame (drawn hidden), as `Menu.js` measures it in a layout effect.
    size: Rc<std::cell::Cell<Option<Size<Pixels>>>>,
    _dismiss: Subscription,
}

impl Global for Layer {}

const EDGE: f32 = 8.;
/// `Menu.js` measures the menu while `animate-menu-in` starts it at `scale(0.92)` and places it by that size, so a tall
/// menu near the bottom overflows by 8 %; placed here by its full size, it stays inside the window.
const MEASURED: f32 = 1.;

/// Opens `items` with its top-left corner at `at` (its top-right with `end`, `align="end"`).
pub fn show(items: Vec<Entry>, at: Point<Pixels>, end: bool, window: &mut Window, cx: &mut App) {
    // A menu opened from a menu gives the focus back to what had it before both.
    let open = cx.default_global::<Layer>().0.take().and_then(|shown| shown.back);
    let back = open.or_else(|| window.focused(cx));
    let menu = cx.new(|cx| Menu::new(items, window, cx));
    let dismiss = cx.subscribe(&menu, |_, _: &DismissEvent, cx| close(cx));
    cx.default_global::<Layer>().0 = Some(Shown { window: window.window_handle(), at, end, menu, back, size: Default::default(), _dismiss: dismiss });
    cx.refresh_windows();
}

pub fn close(cx: &mut App) {
    // After the event that closes it, whose window is being updated.
    cx.defer(|cx| {
        let Some(shown) = cx.default_global::<Layer>().0.take() else { return };
        shown
            .window
            .update(cx, |_, window, cx| {
                if let Some(back) = shown.back.filter(|_| shown.menu.read(cx).focus.is_focused(window)) {
                    window.focus(&back, cx);
                }
            })
            .ok();
        cx.refresh_windows();
    });
}

/// `DropdownMenu`: `trigger` opens `items` 4 px under it, aligned on its right edge with `end`.
pub fn dropdown(trigger: Stateful<Div>, end: bool, items: impl Fn(&mut Window, &mut App) -> Vec<Entry> + 'static) -> Div {
    let rect = Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    // A flex item like the trigger itself (`DropdownMenu` renders no box of its own), so a long name can shrink.
    div()
        .flex()
        .min_w_0()
        .on_children_prepainted({
            let rect = rect.clone();
            move |b, _, _| {
                if let Some(b) = b.first() {
                    rect.set(*b)
                }
            }
        })
        .child(trigger.on_click(move |_, window, cx| {
            cx.stop_propagation();
            let r = rect.get();
            show(items(window, cx), point(if end { r.right() } else { r.left() }, r.bottom() + px(4.)), end, window, cx);
        }))
}

/// `useContextMenu`: a right click on `target` opens `items` at the pointer.
pub fn context<E: InteractiveElement>(target: E, items: impl Fn(&mut Window, &mut App) -> Vec<Entry> + 'static) -> E {
    target.on_mouse_down(MouseButton::Right, move |e, window, cx| {
        cx.stop_propagation();
        show(items(window, cx), e.position, false, window, cx);
    })
}

/// The open menu, if it belongs to this window: a click-catching backdrop (`fixed inset-0`) and the menu, above everything.
/// Put it last in the window's root, which must be `relative`.
pub fn overlay(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let shown = cx.try_global::<Layer>()?.0.as_ref().filter(|s| s.window == window.window_handle())?;
    let viewport = window.viewport_size();
    let size = shown.size.clone();
    // `Menu.js`: aligned on `at`, kept 8 px inside the window, above the point when it would overflow below.
    let place = |s: Size<Pixels>| {
        let (w, h) = (s.width * MEASURED, s.height * MEASURED);
        let room = viewport.height - px(2. * EDGE);
        let height = h.min(room);
        let left = if shown.end { shown.at.x - w } else { shown.at.x };
        let left = left.min(viewport.width - w - px(EDGE)).max(px(EDGE));
        let mut top = shown.at.y;
        if top + height > viewport.height - px(EDGE) {
            top = if shown.at.y - height >= px(EDGE) { shown.at.y - height } else { (viewport.height - height - px(EDGE)).max(px(EDGE)) };
        }
        point(left, top)
    };
    let measured = size.get();
    let menu = div()
        .absolute()
        .when_some(measured, |d, s| {
            let p = place(s);
            d.left(p.x).top(p.y)
        })
        .when(measured.is_none(), |d| d.invisible())
        .on_children_prepainted(move |b, window, _| {
            if let Some(b) = b.first() {
                if size.get() != Some(b.size) {
                    size.set(Some(b.size));
                    window.refresh();
                }
            }
        })
        .child(crate::ui::entrance(div().relative().child(shown.menu.clone()), ElementId::NamedInteger("menu-in".into(), shown.menu.entity_id().as_u64()), 140, -4.));
    let backdrop = div()
        .id("menu-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| close(cx))
        .on_mouse_down(MouseButton::Right, |_, _, cx| close(cx))
        .child(menu);
    // Above the modals (19) and dialogs (20): a menu opens from them too (a select, a field's suggestions).
    Some(deferred(backdrop).with_priority(30))
}
