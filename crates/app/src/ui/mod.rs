//! The primitives of the interface (the design system's: cscl-ui), drawn with GPUI: same sizes, radii,
//! colors and states, so a screen ported from a TSX file reads one for one.
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;

pub mod dialog;
pub mod log_view;
pub mod menu;
pub mod modal;
pub mod picker;

/// A Lucide icon at `size` px (stroke 1.75).
pub fn icon(name: IconName, size: f32) -> Icon {
    Icon::new(name).size(px(size))
}

/// A keycap (`Kbd`): 20 px high, 5 px inside, mono 11 px, a 2 px bottom border.
pub fn kbd(key: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .h_5()
        .min_w_5()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_b_2()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .px(px(5.))
        .font_family("JetBrains Mono")
        .text_size(px(11.))
        .line_height(px(11.))
        .text_color(theme.muted_foreground)
        .child(key.into())
}

/// A shortcut's label as keycaps, 3 px apart (`Keys`): « Ctrl+K » → `Ctrl` `K`.
pub fn keys(label: &str, cx: &App) -> Div {
    h_flex().flex_shrink_0().gap(px(3.)).children(crate::keymap::caps(crate::keymap::MAC, label).into_iter().map(|k| kbd(k, cx)))
}

/// Where a tooltip goes from its trigger (`side`, 6 px away, flipped when there is no room).
#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Top,
    Bottom,
    Right,
}

type TipContent = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The tooltip, placed beside its trigger (GPUI puts one at the mouse): its size is measured on the first
/// frame, drawn hidden, then it is placed.
struct PlacedTip {
    trigger: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    side: Side,
    size: std::rc::Rc<std::cell::Cell<Option<Size<Pixels>>>>,
    content: TipContent,
}

impl Render for PlacedTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const GAP: f32 = 6.;
        const MARGIN: f32 = 4.;
        let theme = cx.theme();
        let (trigger, measured) = (self.trigger.get(), self.size.get());
        let size_cell = self.size.clone();
        let view = cx.entity().downgrade();
        // `rounded-md border bg-surface-raised px-2 py-1 text-xs shadow-float`, one line.
        let body = h_flex()
            .whitespace_nowrap()
            .font_family(theme.font_family.clone())
            .bg(style::tokens(cx).surface_raised)
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(px(6.))
            .shadow(style::tokens(cx).shadow_float())
            .px_2()
            .py_1()
            .text_xs()
            .line_height(px(16.))
            .child((self.content)(window, cx))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if size_cell.get() != Some(bounds.size) {
                            size_cell.set(Some(bounds.size));
                            view.update(cx, |_, cx| cx.notify()).ok();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        let Some(size) = measured else {
            return anchored().position(point(px(-10000.), px(-10000.))).child(body.invisible().into_any_element());
        };
        let view_size = window.viewport_size();
        let (w, h, t) = (size.width, size.height, trigger);
        let (mut x, mut y);
        match self.side {
            Side::Right => {
                x = if t.right() + px(GAP) + w > view_size.width - px(MARGIN) { t.left() - px(GAP) - w } else { t.right() + px(GAP) };
                y = t.top() + t.size.height / 2. - h / 2.;
            }
            side => {
                x = t.left() + t.size.width / 2. - w / 2.;
                let above = t.top() - px(GAP) - h;
                let below = t.bottom() + px(GAP);
                y = if side == Side::Top {
                    if above < px(MARGIN) { below } else { above }
                } else if below + h > view_size.height - px(MARGIN) {
                    above
                } else {
                    below
                };
            }
        }
        let clamp = |v: Pixels, max: Pixels| v.min(max.max(px(MARGIN))).max(px(MARGIN));
        x = clamp(x, view_size.width - w - px(MARGIN));
        y = clamp(y, view_size.height - h - px(MARGIN));
        // A short fade, so a tooltip does not blink onto the screen.
        anchored().position(point(x, y)).child(body.with_animation("tip-in", Animation::new(std::time::Duration::from_millis(120)).with_easing(quart), |el, d| el.opacity(d)).into_any_element())
    }
}

/// A tooltip beside the element: `tip` (a label and its shortcut, muted) or `tip_with` (any content).
pub trait Tipped: StatefulInteractiveElement + ParentElement + Styled + Sized {
    fn tip(self, side: Side, label: impl Into<SharedString>, shortcut: Option<impl Into<SharedString>>) -> Self {
        let label: SharedString = label.into();
        let shortcut: Option<SharedString> = shortcut.map(Into::into);
        self.tip_with(side, move |_, cx| {
            h_flex()
                .gap_2()
                .child(label.clone())
                .when_some(shortcut.clone(), |s, k| s.child(div().text_color(cx.theme().muted_foreground).child(k)))
                .into_any_element()
        })
    }

    fn tip_with(self, side: Side, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        let trigger = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let content: TipContent = std::rc::Rc::new(content);
        let measure = trigger.clone();
        // The trigger's bounds, as it is drawn (an absolute child the size of it); an `absolute()` trigger stays one.
        let mut this = self;
        if this.style().position.is_none() {
            this = this.relative();
        }
        this.child(canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .tooltip(move |_, cx| {
                let (trigger, content) = (trigger.clone(), content.clone());
                cx.new(|_| PlacedTip { trigger, side, size: Default::default(), content }).into()
            })
    }
}

impl Tipped for Stateful<Div> {}

/// `IconButton` ghost: `size` px square, 8 px radius, the icon muted, the hover tint.
pub fn icon_button(id: impl Into<ElementId>, name: IconName, size: f32, icon_size: f32, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover = theme.list_hover;
    let fg = theme.foreground;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .text_color(theme.muted_foreground)
        .hover(move |s| s.bg(hover).text_color(fg))
        .child(icon(name, icon_size))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
    Destructive,
}

/// `Button`: `sm` is 32 px high, 12 px inside, 12 px text; `md` 36 px, 16 px inside, 14 px text. Medium weight, 8 px radius.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant, small: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let t = style::tokens(cx);
    let base = h_flex()
        .id(id)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap_2()
        .whitespace_nowrap()
        .rounded(px(8.))
        .font_weight(FontWeight::MEDIUM)
        .map(|s| if small { s.h_8().px_3().text_size(px(12.)) } else { s.h_9().px_4().text_size(px(14.)) })
        ;
    let label: SharedString = label.into();
    // An empty label would still take its gap beside an icon added after.
    let base = if label.is_empty() { base } else { base.child(label) };
    let (hover_bg, fg) = (theme.list_hover, theme.foreground);
    match variant {
        Variant::Primary => {
            let (bg, hover) = (theme.primary, theme.primary_hover);
            base.bg(bg).text_color(theme.title_bar).hover(move |s| s.bg(hover))
        }
        Variant::Secondary => base.border_1().border_color(theme.border).bg(t.surface_raised).text_color(fg).hover(move |s| s.bg(hover_bg)),
        Variant::Ghost => base.text_color(theme.muted_foreground).hover(move |s| s.bg(hover_bg).text_color(fg)),
        Variant::Destructive => {
            let d = theme.danger;
            base.border_1().border_color(d.opacity(0.4)).bg(d.opacity(0.1)).text_color(d).hover(move |s| s.bg(d.opacity(0.2)))
        }
    }
}

/// The thin rule between groups of a bar (20 × 1 px vertical, or `len` × 1 px).
pub fn rule_h(len: f32, cx: &App) -> Div {
    div().flex_shrink_0().h(px(1.)).w(px(len)).bg(cx.theme().border)
}

pub fn rule_v(len: f32, cx: &App) -> Div {
    div().flex_shrink_0().w(px(1.)).h(px(len)).bg(cx.theme().border)
}

/// A count on an icon (activity bar): 14 px high pill, 9 px semibold text on `color`, top right.
pub fn badge_dot(n: usize, color: Hsla, cx: &App) -> Div {
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    h_flex()
        .absolute()
        .top(px(3.))
        .right(px(3.))
        .h(px(14.))
        .min_w(px(14.))
        .px(px(3.))
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color)
        .text_size(px(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().title_bar)
        .child(text)
}

/// `--ease-in-out-quart` (cscl-ui `motion.css`): the one curve of the interface's motion.
pub fn quart(t: f32) -> f32 {
    if t < 0.5 { 8. * t.powi(4) } else { 1. - (-2. * t + 2.).powi(4) / 2. }
}

/// `modal-in` / `menu-in`: `el` fades in and comes `rise` px into place (down when negative) over `ms`, once per `id`.
// shortcut: no `scale(0.96)` of the keyframes (GPUI scales no div), the fade and the move only.
pub fn entrance<E: Styled + IntoElement + 'static>(el: E, id: impl Into<ElementId>, ms: u64, rise: f32) -> impl IntoElement {
    el.with_animation(id, Animation::new(std::time::Duration::from_millis(ms)).with_easing(quart), move |el, d| el.opacity(d).top(px(rise * (1. - d))))
}

/// `overlay-in`: a backdrop's black, 60 %, fading in over 200 ms, once per `id`.
pub fn backdrop_in<E: Styled + IntoElement + 'static>(el: E, id: impl Into<ElementId>) -> impl IntoElement {
    el.with_animation(id, Animation::new(std::time::Duration::from_millis(200)).with_easing(quart), |el, d| el.bg(black().opacity(0.6 * d)))
}

/// `Switch`: 44 × 24, a 20 px white knob 2 px inside, the accent when on, the hover surface when off; both slide and
/// fade over 200 ms when it changes (`transition-transform duration-200`, `transition-colors`).
pub fn switch(id: impl Into<ElementId>, on: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    div().id(id).relative().h_6().w(px(44.)).flex_shrink_0().rounded_full().child(Knob { on, off: theme.list_hover, accent: theme.primary })
}

/// A switch's inside: its track's color and its knob, moving from where they were when `on` changes (never on the
/// first frame: a panel opening does not slide its switches).
struct Knob {
    on: bool,
    off: Hsla,
    accent: Hsla,
}

/// Where a knob is going, and from where since when (0: off, 1: on).
#[derive(Clone, Copy)]
struct KnobState {
    on: bool,
    from: f32,
    since: std::time::Instant,
}

impl KnobState {
    fn at(&self) -> (f32, bool) {
        let t = (self.since.elapsed().as_secs_f32() / 0.2).min(1.);
        let to = if self.on { 1. } else { 0. };
        (self.from + (to - self.from) * quart(t), t < 1.)
    }
}

impl Element for Knob {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("knob".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let on = self.on;
        let (pos, moving) = window.with_element_state(id.unwrap(), |state: Option<KnobState>, _| {
            let mut s = state.unwrap_or(KnobState { on, from: if on { 1. } else { 0. }, since: std::time::Instant::now() - std::time::Duration::from_secs(1) });
            if s.on != on {
                s = KnobState { on, from: s.at().0, since: std::time::Instant::now() };
            }
            (s.at(), s)
        });
        if moving {
            window.request_animation_frame();
        }
        let mut inner = div()
            .absolute()
            .size_full()
            .rounded_full()
            .bg(self.off)
            .child(div().absolute().size_full().rounded_full().bg(self.accent.opacity(self.accent.a * pos)))
            .child(div().absolute().top(px(2.)).left(px(2. + 20. * pos)).size_5().rounded_full().bg(white()).shadow_sm())
            .into_any_element();
        let layout = inner.request_layout(window, cx);
        (layout, inner)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, inner: &mut AnyElement, window: &mut Window, cx: &mut App) {
        inner.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, inner: &mut AnyElement, _: &mut (), window: &mut Window, cx: &mut App) {
        inner.paint(window, cx);
    }
}

/// `Segmented`: the tray, 3 px inside, its options 4 px apart.
pub fn segmented(cx: &App) -> Div {
    let theme = cx.theme();
    h_flex().flex_wrap().gap_1().rounded(px(8.)).border_1().border_color(theme.border).bg(style::tokens(cx).surface_raised).p(px(3.))
}

/// One option of `segmented`: 24 px high, 10 px inside, 12 px medium; the chosen one on the hover surface.
pub fn segment(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (hover, fg) = (theme.list_hover, theme.foreground);
    div()
        .id(id)
        .flex()
        .h_6()
        .items_center()
        .whitespace_nowrap()
        .rounded(px(8.))
        .px(px(10.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .map(|s| if on { s.bg(hover).text_color(fg) } else { s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg)) })
        .child(label.into())
}

/// `Checkbox` of cscl-ui: an 18 px box (4 px radius, 1.5 px muted border, the text color on hover), the accent with a
/// heavy check (stroke 3) when ticked; its label 14 px, 10 px away.
pub fn checkbox(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (fg, accent) = (theme.foreground, theme.primary);
    let id: ElementId = id.into();
    let group: SharedString = format!("{id:?}").into();
    let check = svg().path("icons-3/check.svg").size(px(14.)).text_color(theme.background).when(!on, |s| s.invisible());
    h_flex()
        .id(id)
        .group(group.clone())
        .items_start()
        .gap(px(10.))
        .child(
            div()
                .mt(px(1.))
                .flex()
                .flex_none()
                .size(px(18.))
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border(px(1.5))
                .map(|s| if on { s.border_color(accent).bg(accent) } else { s.border_color(theme.muted_foreground).group_hover(group, move |s| s.border_color(fg)) })
                .child(check),
        )
        .map(|s| {
            let label = label.into();
            if label.is_empty() { s } else { s.child(div().text_size(px(14.)).line_height(px(20.)).text_color(fg).child(label)) }
        })
}

/// `InlineBanner` (warning): 8 px radius, 12 px inside, 10 px high padding, 12 px text in the second accent.
pub fn banner(message: impl Into<SharedString>, cx: &App) -> Div {
    let w = style::tokens(cx).accent_2;
    h_flex().items_center().gap(px(10.)).rounded(px(8.)).border_1().border_color(w.opacity(0.4)).bg(w.opacity(0.1)).px_3().py(px(10.)).text_size(px(12.)).line_height(px(16.)).text_color(w).child(div().flex_1().child(message.into()))
}
