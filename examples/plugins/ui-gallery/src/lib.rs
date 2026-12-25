//! Every panel element, one tab per family. Read it next to the panel.
wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use std::sync::Mutex;

use absinthe_plugin_ui::*;

struct Gallery;

/// What was sent last: the next answer is only what changed.
static PANEL: Mutex<Panel> = Mutex::new(Panel::new());
/// Rows added to the virtual list.
static ROWS: Mutex<usize> = Mutex::new(0);
/// The console's lines, to build the whole view again when asked.
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Whether « Check » was pressed, and how long the secret was then: its text is neither kept nor shown.
static CHECKED: Mutex<(bool, usize)> = Mutex::new((false, 0));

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

/// What floats, folds and mixes styles. Opening and closing stays in the IDE: only the choices come here.
fn overlays(e: &Event, extra: usize) -> Vec<Node> {
    // Given only in the answer to what opens or closes it: a view that kept it would open it again at the next gesture.
    let mut asked = dialog("asked", "Opened by the plugin", [text("The answer to your click opened this."), row([spacer(), button("done", "Done").primary()])]);
    if e.is("click", "ask") {
        asked = asked.open(true);
    } else if e.is("click", "done") {
        asked = asked.open(false);
    }
    let hits = (0..10_000 + extra).map(|i| row([text(format!("hit {i}")), badge("rs").color("accent"), button(format!("open-{i}"), "Open").ghost()]));
    vec![
        heading("Popover and menu"),
        row([
            popover("more", button("more-button", "More").icon("dots"), [select("kind", [choice("a", "First kind"), choice("b", "Second kind")]).placeholder("Kind"), input("filter").placeholder("Filter"), button("apply", "Apply").primary()]),
            menu(
                "file",
                button("file-button", "File").icon("file"),
                [
                    entry("new", "New").icon("plus"),
                    entry("wrap", "Wrap lines").checked(true),
                    entry("recent", "Recent").entries([entry("one", "one.rs"), entry("two", "two.rs")]),
                    entry("off", "Unavailable").disabled(true),
                    separator_entry(),
                    entry("delete", "Delete").icon("trash").danger(),
                ],
            ),
        ]),
        heading("Dialogs"),
        row([
            dialog("confirm", "Delete the file?", [text("This cannot be undone."), input("reason").placeholder("Why (kept while the dialog is open)")]).with_trigger(button("confirm-button", "Delete…").danger()),
            dialog("tall", "A tall one", (0..80).map(|n| text(format!("line {n}")))).with_trigger(button("tall-button", "Tall dialog")),
            button("ask", "Ask the plugin for one"),
            asked,
        ]),
        heading("Folding"),
        collapsible("net", "Network", [input("host").placeholder("Host"), input("port").placeholder("Port")]),
        heading("Rich text"),
        rich([span("3 errors").color("danger").bold().click("errors"), span(" in "), span("main.rs").mono().bg("surface"), span(", see "), span("the guide").link("https://github.com/seoloon/absintheIDE"), span(". "), span("old").strikethrough(), span(" new").italic()]).id("summary"),
        heading("Hover and focus"),
        div().id("watched").on_hover().on_focus().on_keys(["enter"]).p(12.).rounded(8.).border_1().border_color("border").child(text("Point at me, or click me")).into(),
        text(format!("Last event: {} {} {}", e.event, e.id, e.item)).muted(),
        heading("10,000 free rows"),
        row([button("more-rows", "Add 100 rows")]),
        virtual_list("hits", 28., hits),
    ]
}

/// Every way to type a value, each with its message once « Check » finds it empty.
fn fields(e: &Event) -> Vec<Node> {
    let mut checked = CHECKED.lock().unwrap();
    // The secret only comes with a click or a submit.
    if e.event == "submit" || e.event == "click" {
        checked.1 = e.value("token").chars().count();
        checked.0 |= e.is("click", "check");
    }
    let (on, secret) = *checked;
    let must = |node: Node, empty: bool| if on && empty { node.error("Required") } else { node };
    let empty = |id: &str| e.value(id).is_empty();
    let branches = || ["main", "develop", "feature/fields", "release/1.5"].map(|b| choice(b, b));
    vec![
        heading("Secret"),
        must(input("token").secret().placeholder("Token (never written by the IDE)"), secret == 0),
        text(format!("{secret} characters at the last click")).muted(),
        heading("Number, date, color"),
        must(number("port").min(1.).max(65535.).placeholder("Port (1 to 65535)"), empty("port")),
        number("ratio").step(0.1).placeholder("Ratio, by tenths"),
        must(date("since").min("2026-01-01").placeholder("Since"), empty("since")),
        must(color("accent"), empty("accent")),
        heading("Searched list and drop-down"),
        must(combobox("branch", branches()).placeholder("Branch…"), empty("branch")),
        must(select("kind2", [choice("a", "First"), choice("b", "Second")]).placeholder("Kind"), empty("kind2")),
        row([button("check", "Check").primary()]),
        heading("In a popover and a dialog"),
        row([
            popover("pop", button("pop-button", "In a popover"), [date("pop-date"), color("pop-color"), combobox("pop-branch", branches())]),
            dialog("dlg", "Fields in a dialog", [date("dlg-date"), color("dlg-color"), combobox("dlg-branch", branches()), number("dlg-port")]).with_trigger(button("dlg-button", "In a dialog")),
        ]),
        text(format!("port {} · ratio {} · since {} · accent {} · branch {}", e.value("port"), e.value("ratio"), e.value("since"), e.value("accent"), e.value("branch"))).muted(),
    ]
}

/// The level, the page and the step last chosen: the extension's to keep, unlike what folds.
static PLACE: Mutex<(String, usize, String)> = Mutex::new((String::new(), 1, String::new()));

/// The components assembled from the elements by the SDK.
fn composed(e: &Event) -> Vec<Node> {
    let mut place = PLACE.lock().unwrap();
    let (level, page, step) = &mut *place;
    if let Some(part) = e.part("crumbs") {
        *level = part.into();
    }
    match e.part("pages") {
        Some("prev") => *page = page.saturating_sub(1).max(1),
        Some("next") => *page = (*page + 1).min(12),
        _ => {}
    }
    if let Some(part) = e.part("steps") {
        *step = part.into();
    }
    let step = if step.is_empty() { "account" } else { step.as_str() };
    vec![
        breadcrumb("crumbs", [choice("project", "Project"), choice("src", "src"), choice("main", "main.rs")]),
        toolbar([button("new", "").icon("plus").ghost().tooltip("New"), button("save", "").icon("device-floppy").ghost().tooltip("Save"), separator(), button("remove", "").icon("trash").ghost().tooltip("Remove")]),
        alert(Tone::Info, format!("Level: {} · page {page} · step {step}", if level.is_empty() { "none" } else { level.as_str() })),
        alert(Tone::Success, "Saved."),
        alert(Tone::Warning, "This message is long on purpose, to see how it wraps beside its icon in a narrow panel, over two or three lines."),
        alert(Tone::Danger, "The build failed."),
        card("A card", [text("Its content."), text("Any element.").muted()], [spacer(), button("later", "Later").ghost(), button("apply", "Apply").primary()]),
        accordion([collapsible("net", "Network", [input("host").placeholder("Host")]), collapsible("adv", "Advanced", [switch("verbose", "Verbose")])]),
        pagination("pages", *page, 12),
        steps("steps", [choice("account", "Account"), choice("options", "Options"), choice("done", "Done")], step),
        form([("Host", input("form-host")), ("Port", number("form-port").min(1.).max(65535.))], button("connect", "Connect").primary()),
    ]
}

/// Data drawn by the IDE: it follows the panel's width, the theme and the language.
fn charts() -> Vec<Node> {
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri"];
    let two = || [series("Passed", [12., 18., 9., 22.5, 17.]), series("Failed", [3., 1., 6., 0., 2.]).color("danger")];
    vec![
        heading("Lines"),
        chart(ChartKind::Line, days, two()),
        heading("Areas"),
        chart(ChartKind::Area, days, two()).height(160.),
        heading("Bars, below zero and with a label twice"),
        chart(ChartKind::Bar, ["a", "b", "a", "c"], [series("Change", [5., -3., 8., 1.5])]),
        heading("Pie and donut"),
        row([
            chart(ChartKind::Pie, ["Rust", "TypeScript", "CSS"], [series("Lines", [70., 22., 8.])]),
            chart(ChartKind::Donut, ["Rust", "TypeScript", "CSS"], [series("Lines", [70., 22., 8.])]),
        ]),
        heading("500 points"),
        chart(ChartKind::Line, (0..500).map(|i| i.to_string()), [series("Wave", (0..500).map(|i| (f64::from(i) / 20.).sin() * 100.))]),
        heading("Nothing to draw"),
        chart(ChartKind::Line, Vec::<String>::new(), [series("Empty", [])]).height(80.),
        chart(ChartKind::Pie, ["a"], [series("Zero", [0.])]).height(80.),
    ]
}

/// The IDE's editor and its comparison view, in a panel.
fn code_elements(e: &Event) -> Vec<Node> {
    const BEFORE: &str = "fn main() {\n    let name = \"world\";\n    println!(\"hello {name}\");\n}\n";
    let after = e.values.get("source").map(String::as_str).unwrap_or(BEFORE);
    let split = e.values.get("split").is_some_and(|v| v == "true");
    let mut compared = diff("changes", BEFORE, after).path("main.rs").height(220.);
    if split {
        compared = compared.split();
    }
    vec![
        heading("Editor"),
        editor("source").value(after).language("rust").on_change().height(160.),
        text(format!("{} bytes", after.len())).muted(),
        heading("What you changed"),
        switch("split", "Side by side"),
        compared,
        heading("Read only"),
        editor("locked").value("{\n  \"locked\": true\n}\n").language("json").read_only().height(120.),
        heading("From a patch"),
        patch_diff("patch", "diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n@@ -1,2 +1,2 @@\n # Notes\n-old line\n+new line\n").height(140.),
        heading("Same texts, and a broken patch"),
        diff("same", "a\n", "a\n").height(80.),
        patch_diff("broken", "not a patch").height(80.),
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
        if e.is("click", "more-rows") {
            *ROWS.lock().unwrap() += 100;
        }
        let body = match e.value("tab") {
            "charts" => charts(),
            "code" => code_elements(&e),
            "composed" => composed(&e),
            "fields" => fields(&e),
            "overlays" => overlays(&e, *ROWS.lock().unwrap()),
            "large" => large(clicks),
            "data" => data(),
            "free" => free(&e, clicks),
            _ => components(&e),
        };
        let tabs = tabs("tab", [choice("components", "Components"), choice("data", "Data"), choice("free", "Free layout"), choice("large", "Large"), choice("overlays", "Overlays"), choice("fields", "Fields"), choice("composed", "Composed"), choice("charts", "Charts"), choice("code", "Code")]);
        Some(panel.answer(view([tabs].into_iter().chain(body)), &e))
    }
}

export!(Gallery);
