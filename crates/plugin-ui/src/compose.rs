//! Components assembled from the elements: nothing the IDE does not already draw. A click on a part of one carries
//! the id `{id}:{part}` ([`Event::part`]). No text of their own: labels are the plugin's.

use super::*;

impl Event {
    /// The part clicked in the assembled component `id`.
    pub fn part(&self, id: &str) -> Option<&str> {
        (self.event == "click").then(|| self.id.strip_prefix(id)?.strip_prefix(':')).flatten()
    }
}

/// A framed block: a title (none when empty), its content, and buttons under it.
pub fn card(title: impl Into<String>, body: impl IntoIterator<Item = Node>, footer: impl IntoIterator<Item = Node>) -> Node {
    let title = title.into();
    let footer: Vec<Node> = footer.into_iter().collect();
    div()
        .flex_col()
        .gap(8.)
        .p(12.)
        .rounded(8.)
        .bg("surface")
        .border_1()
        .border_color("border")
        .children((!title.is_empty()).then(|| heading(title)))
        .children(body)
        .children((!footer.is_empty()).then(|| row(footer)))
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Info,
    Success,
    Warning,
    Danger,
}

/// A message set apart, with the icon and the color of its tone.
pub fn alert(tone: Tone, message: impl Into<String>) -> Node {
    let (name, color) = match tone {
        // Not the accent: it is the green of success.
        Tone::Info => ("info-circle", "muted"),
        Tone::Success => ("circle-check", "success"),
        Tone::Warning => ("alert-triangle", "warning"),
        Tone::Danger => ("circle-x", "danger"),
    };
    div()
        .flex_row()
        .items_center()
        .gap(8.)
        .p(10.)
        .rounded(8.)
        .border_1()
        .border_color(if tone == Tone::Info { "border" } else { color })
        .child(icon(name).color(color))
        .child(div().flex_1().min_w(0.).child(text(message)))
        .into()
}

/// Buttons side by side; a [`separator`] stands upright between them.
pub fn toolbar(items: impl IntoIterator<Item = Node>) -> Node {
    let items = items.into_iter().map(|n| match n {
        Node::Separator => div().w(1.).h(18.).bg("border").into(),
        n => n,
    });
    div().flex_row().flex_wrap().items_center().gap(4.).children(items).into()
}

/// [`collapsible`] sections one above the other, each framed. Any number of them may be open.
pub fn accordion(sections: impl IntoIterator<Item = Node>) -> Node {
    let framed = sections.into_iter().map(|s| div().px(8.).py(2.).rounded(8.).border_1().border_color("border").child(s).into());
    div().flex_col().gap(4.).children(framed).into()
}

/// The way to where one is, each level a button.
pub fn breadcrumb(id: &str, levels: impl IntoIterator<Item = Choice>) -> Node {
    let mut items = Vec::new();
    for level in levels {
        if !items.is_empty() {
            items.push(icon("chevron-right").color("muted"));
        }
        items.push(button(format!("{id}:{}", level.id), level.label).ghost());
    }
    row(items)
}

/// `‹ page / pages ›`, pages counted from 1; its parts are `prev` and `next`.
pub fn pagination(id: &str, page: usize, pages: usize) -> Node {
    let pages = pages.max(1);
    let page = page.clamp(1, pages);
    let arrow = |part: &str, name: &str, off: bool| button(format!("{id}:{part}"), "").icon(name).ghost().disabled(off);
    row([arrow("prev", "chevron-left", page == 1), text(format!("{page} / {pages}")), arrow("next", "chevron-right", page == pages)])
}

/// The numbered steps of a task, the `current` one standing out; each is a button.
pub fn steps(id: &str, steps: impl IntoIterator<Item = Choice>, current: &str) -> Node {
    let mut items: Vec<Node> = Vec::new();
    for (i, step) in steps.into_iter().enumerate() {
        if i > 0 {
            items.push(div().w(16.).h(1.).bg("border").into());
        }
        let b = button(format!("{id}:{}", step.id), format!("{}. {}", i + 1, step.label));
        items.push(if step.id == current { b.primary() } else { b.ghost() });
    }
    row(items)
}

/// Fields under their labels, and the button that sends them at the bottom right.
pub fn form<'a>(fields: impl IntoIterator<Item = (&'a str, Node)>, submit: Node) -> Node {
    let fields = fields.into_iter().map(|(label, field)| div().flex_col().gap(4.).child(text(label).muted()).child(field).into());
    div().flex_col().gap(12.).children(fields).child(row([spacer(), submit])).into()
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn buttons(n: &Node, found: &mut Vec<(String, String, bool, bool)>) {
        if let Node::Button { id, label, disabled, primary, .. } = n {
            found.push((id.clone(), label.clone(), *disabled, *primary));
        }
        n.items().iter().for_each(|n| buttons(n, found));
    }

    fn of(n: &Node) -> Vec<(String, String, bool, bool)> {
        let mut found = Vec::new();
        buttons(n, &mut found);
        found
    }

    fn texts(n: &Node) -> Vec<String> {
        let own = match n {
            Node::Text { text, .. } | Node::Heading { text } => vec![text.clone()],
            _ => Vec::new(),
        };
        own.into_iter().chain(n.items().iter().flat_map(texts)).collect()
    }

    #[test]
    fn a_page_stays_within_its_pages() {
        let shown = |page, pages| {
            let n = pagination("p", page, pages);
            let b = of(&n);
            assert_eq!((b[0].0.as_str(), b[1].0.as_str()), ("p:prev", "p:next"));
            (texts(&n).concat(), b[0].2, b[1].2)
        };
        assert_eq!(shown(2, 3), ("2 / 3".to_string(), false, false));
        assert_eq!(shown(0, 3), ("1 / 3".to_string(), true, false));
        assert_eq!(shown(9, 3), ("3 / 3".to_string(), false, true));
        assert_eq!(shown(1, 0), ("1 / 1".to_string(), true, true));
    }

    #[test]
    fn a_part_is_told_from_a_click() {
        let click = |id: &str| Event { event: "click".into(), id: id.into(), ..Default::default() };
        assert_eq!(click("crumbs:src").part("crumbs"), Some("src"));
        assert_eq!(click("crumbs2:src").part("crumbs"), None);
        assert_eq!(click("crumbs").part("crumbs"), None);
        assert_eq!(Event { event: "change".into(), ..click("crumbs:src") }.part("crumbs"), None);
    }

    #[test]
    fn levels_and_steps_are_buttons() {
        let levels = || [choice("a", "Project"), choice("b", "src")];
        assert_eq!(of(&breadcrumb("c", levels())).iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["c:a", "c:b"]);
        let at = of(&steps("s", levels(), "b"));
        assert_eq!(at, [("s:a".into(), "1. Project".into(), false, false), ("s:b".into(), "2. src".into(), false, true)]);
        assert!(of(&steps("s", levels(), "gone")).iter().all(|b| !b.3));
        assert!(of(&breadcrumb("c", [])).is_empty() && of(&steps("s", [], "")).is_empty());
    }

    #[test]
    fn a_card_and_a_form_hold_what_they_are_given() {
        let c = card("Title", [text("body")], [button("ok", "OK")]);
        assert_eq!(texts(&c), ["Title", "body"]);
        assert_eq!(of(&c)[0].0, "ok");
        assert_eq!(texts(&card("", [text("body")], [])), ["body"]);
        let f = form([("Host", input("host")), ("Port", number("port"))], button("save", "Save"));
        assert_eq!(texts(&f), ["Host", "Port"]);
        assert_eq!(of(&f)[0].0, "save");
        assert_eq!(texts(&alert(Tone::Danger, "Broken")), ["Broken"]);
    }
}
