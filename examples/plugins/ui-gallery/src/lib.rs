//! Every panel element, one tab per family. Read it next to the panel.
wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use std::sync::Mutex;

use absinthe_plugin_ui::*;

struct Gallery;

/// What was sent last: the next answer is only what changed.
static PANEL: Mutex<Panel> = Mutex::new(Panel::new());
/// The console's lines, to build the whole view again when asked.
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn components(e: &Event) -> Vec<Node> {
    vec![
        heading("Fields"),
        row([input("name").placeholder("Single line, Enter submits"), button("hello", "Hello").primary()]),
        input("note").lines(3).on_change().placeholder("Several lines, followed as you type"),
        text(format!("{} characters", e.value("note").chars().count())).muted(),
        heading("Choices"),
        row([checkbox("check", "Checkbox"), switch("switch", "Switch")]),
        radio("radio", [choice("a", "Radio A"), choice("b", "Radio B")]),
        select("select", [choice("1", "First"), choice("2", "Second")]).placeholder("Drop-down"),
        slider("slider", 0., 100.).step(5.),
        progress(e.value("slider").parse().unwrap_or(0.)),
        heading("Buttons"),
        row([
            button("primary", "Primary").primary(),
            button("plain", "Plain").icon("star"),
            button("ghost", "Ghost").ghost(),
            button("danger", "Danger").danger(),
            button("off", "Disabled").disabled(true),
            button("icon", "").icon("trash").tooltip("An icon button"),
        ]),
        row([badge("badge"), badge("warning").color("warning"), icon("check").color("success"), spacer(), text("pushed right").muted()]),
    ]
}

fn data() -> Vec<Node> {
    vec![
        heading("List"),
        list("list", [item("1", "One").detail("right-click me").menu(["Rename", "Delete"]).icon("star"), item("2", "Two")]),
        heading("Tree"),
        tree("tree", [TreeItem { id: "src".into(), label: "src".into(), icon: Some("folder".into()), open: true, children: vec![TreeItem { id: "lib".into(), label: "lib.rs".into(), ..Default::default() }] }]),
        heading("Table"),
        table("table", ["Name", "Size"], [TableRow { id: "a".into(), cells: vec!["alpha".into(), "12".into()] }, TableRow { id: "b".into(), cells: vec!["beta".into(), "7".into()] }]),
        heading("Text"),
        markdown("**Markdown** with `code` and\n\n- a list\n- another line"),
        code("fn main() {\n    println!(\"colored\");\n}").language("rust"),
    ]
}

/// A console and a large table: only the rows in sight are drawn, only what changes is sent.
fn large(clicks: u32) -> Vec<Node> {
    let lines = LINES.lock().unwrap();
    let rows = (0..2500).map(|i| TableRow { id: i.to_string(), cells: vec![format!("row {i}"), "a".into(), "b".into(), "c".into()] });
    vec![
        heading("Console"),
        row([button("add", "Add 1,000 lines").primary(), button("count", format!("Clicked {clicks} times"))]),
        log("console", lines.iter().map(String::as_str)),
        heading("2,500 rows"),
        table("large", ["Name", "A", "B", "C"], rows),
    ]
}

/// Free layout: boxes styled as in GPUI, and a canvas.
fn free(e: &Event, clicks: u32) -> Vec<Node> {
    let card = |id: &str, label: &str| {
        div().id(id).p(10.).rounded(8.).bg("surface").border_1().border_color("border").flex_1().items_center().hover(|s| s.bg("hover")).child(text(label))
    };
    vec![
        heading("Boxes"),
        div().flex_row().gap(8.).child(card("count", &format!("Clicked {clicks} times")).on_click()).child(card("drag", "Drag me").draggable("the card")).into(),
        div()
            .id("target")
            .on_drop()
            .on_keys(["enter", "secondary-k"])
            .context_menu(["An entry"])
            .p(16.)
            .rounded(8.)
            .border_1()
            .border_color("accent")
            .items_center()
            .child(text("Drop here, right-click, or click then press Enter"))
            .into(),
        div().grid_cols(3).gap(4.).children((1..=6).map(|n| div().h(28.).rounded(6.).bg("surface").items_center().justify_center().child(text(n.to_string())).into())).into(),
        heading("Canvas (draw on it)"),
        canvas(
            "canvas",
            260.,
            90.,
            [
                Shape::Rect { x: 0., y: 0., w: 260., h: 90., color: "surface".into(), radius: 8. },
                Shape::Path { points: vec![(10., 70.), (60., 30.), (110., 55.), (170., 15.), (250., 45.)], color: "accent".into(), width: Some(2.), closed: false },
                Shape::Circle { x: e.x.max(8.), y: e.y.max(8.), r: 6., color: "warning".into() },
                Shape::Text { x: 10., y: 6., text: "a canvas".into(), color: "muted".into(), size: None },
            ],
        )
        .pointer(),
        split("split", [column([text("Left"), text("Drag the handle").muted()]), column([text("Right")])]).sizes([120.]),
        text(format!("Last event: {} {} {} {}", e.event, e.id, e.item, e.key)).muted(),
    ]
}

impl Guest for Gallery {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, _args: String) -> Result<String, String> {
        Err(format!("unknown command {id}"))
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, message: String) -> Option<String> {
        use absinthe::plugin::host;
        let e = Event::parse(&message)?;
        let mut clicks: u32 = host::storage_get("clicks").and_then(|c| c.parse().ok()).unwrap_or(0);
        if e.is("click", "count") {
            clicks += 1;
            let _ = host::storage_set("clicks", Some(&clicks.to_string()));
        }
        let mut panel = PANEL.lock().unwrap();
        if e.is("click", "add") {
            let mut lines = LINES.lock().unwrap();
            let from = lines.last().and_then(|l| l.split(' ').nth(1)?.parse().ok()).map_or(0, |n: u32| n + 1);
            let added: Vec<String> = (from..from + 1000).map(|n| format!("line {n} of the console")).collect();
            lines.extend_from_slice(&added);
            let over = lines.len().saturating_sub(10_000);
            lines.drain(..over);
            return Some(panel.append("console", added));
        }
        let body = match e.value("tab") {
            "large" => large(clicks),
            "data" => data(),
            "free" => free(&e, clicks),
            _ => components(&e),
        };
        let tabs = tabs("tab", [choice("components", "Components"), choice("data", "Data"), choice("free", "Free layout"), choice("large", "Large")]);
        Some(panel.answer(view([tabs].into_iter().chain(body)), &e))
    }
}

export!(Gallery);
