//! Absinthe's « Routes » panel as an extension: the pages of the project's Next.js apps, by URL.

wit_bindgen::generate!({ world: "plugin-v2", path: "../../../crates/plugins/wit" });

use std::path::Path;

use absinthe::plugin::host;
use absinthe_plugin_ui::{button, div, entry, icon, rich, separator_entry, span, view, Event, MenuEntry, Node, Style, Styled};

#[path = "../../../../crates/project/src/next_routes.rs"]
mod next_routes;

/// The project's folder, as the plugin sees it (`fs:project:read`).
const ROOT: &str = "/project";
const PANEL: &str = "routes";

struct Words {
    refresh: &'static str,
    open: &'static str,
    copy_url: &'static str,
    copy_path: &'static str,
    copy_relative: &'static str,
    copy_all: &'static str,
    reveal_ide: &'static str,
    reveal_system: &'static str,
    no_app: &'static str,
    no_page: &'static str,
}

const EN: Words = Words { refresh: "Refresh", open: "Open", copy_url: "Copy URL", copy_path: "Copy path", copy_relative: "Copy relative path", copy_all: "Copy all URLs", reveal_ide: "Reveal in the IDE explorer", reveal_system: "Reveal in the file manager", no_app: "No Next.js application in this project.", no_page: "No page (app/**/page.tsx or pages/**)." };
const FR: Words = Words { refresh: "Actualiser", open: "Ouvrir", copy_url: "Copier l’URL", copy_path: "Copier le chemin", copy_relative: "Copier le chemin relatif", copy_all: "Copier toutes les URL", reveal_ide: "Afficher dans l’explorateur de l’IDE", reveal_system: "Afficher dans le gestionnaire de fichiers", no_app: "Aucune application Next.js dans ce projet.", no_page: "Aucune page (app/**/page.tsx ou pages/**)." };

fn words(locale: &str) -> &'static Words {
    if locale == "fr" { &FR } else { &EN }
}

/// `path` from `base`, `/`-separated; empty for `base` itself.
fn relative(path: &str, base: &str) -> String {
    path.strip_prefix(base).map_or_else(|| path.to_string(), |r| r.trim_start_matches('/').replace('\\', "/"))
}

fn menu_entry(id: &str, label: &str, icon: &str) -> MenuEntry {
    entry(id, label).icon(icon)
}

fn panel_menu(words: &Words, empty: bool) -> Vec<MenuEntry> {
    vec![menu_entry("refresh", words.refresh, "refresh"), menu_entry("copy-all", words.copy_all, "copy").disabled(empty)]
}

fn file_icon(file: &str) -> Node {
    let (name, color) = match file.rsplit_once('.').map(|(_, e)| e) {
        Some("tsx") => ("file-type-tsx", "accent"),
        Some("ts") => ("file-type-ts", "accent"),
        Some("jsx") => ("file-type-jsx", "warning"),
        Some("js") => ("file-type-js", "warning"),
        _ => ("markdown", "muted"),
    };
    icon(name).color(color)
}

fn note(text: &str) -> Node {
    div().px(8.).py(4.).text_size(12.5).text_color("muted").child(rich([span(text)])).into()
}

/// The panel: `project` is its folder's name, for an app at its root.
fn render(apps: &[next_routes::App], words: &Words, project: &str) -> String {
    let empty = apps.iter().all(|a| a.routes.is_empty());
    let mut items: Vec<Node> = Vec::new();
    if apps.is_empty() {
        items.push(note(words.no_app));
    }
    for app in apps {
        let dir = app.dir.to_string_lossy();
        if apps.len() > 1 || dir != ROOT {
            let name = Some(relative(&dir, ROOT)).filter(|r| !r.is_empty()).unwrap_or_else(|| project.to_string());
            items.push(div().h(26.).flex_row().items_center().px(8.).text_size(12.5).font_semibold().child(rich([span(name)])).into());
        }
        if app.routes.is_empty() {
            items.push(note(words.no_page));
        }
        for r in &app.routes {
            // The id says which file the row, and its menu, are about.
            let mut row = div().id(format!("route:{}", relative(&r.file, ROOT))).h(26.).flex_row().flex_none().items_center().gap(6.).px(8.).rounded(6.).cursor_pointer().hover(|s| s.bg("hover")).on_click().tooltip(relative(&r.file, ROOT));
            let mut context = vec![
                menu_entry("open", words.open, "file-text"),
                separator_entry(),
                menu_entry(&format!("copy-url:{}", r.url), words.copy_url, "copy"),
                menu_entry("copy-path", words.copy_path, "copy"),
                menu_entry("copy-relative", words.copy_relative, "copy"),
                separator_entry(),
                menu_entry("reveal-ide", words.reveal_ide, "list-tree"),
                menu_entry("reveal-system", words.reveal_system, "folder-open"),
                separator_entry(),
            ];
            context.extend(panel_menu(words, empty));
            row = row
                .context(context)
                .child(file_icon(&r.file))
                .child(div().flex_none().font_mono().text_size(12.).child(rich([span(r.url.clone()).mono()])))
                .child(div().flex_1().min_w(0.).truncate().text_size(11.5).text_color("muted").child(rich([span(relative(&r.file, &dir))])));
            items.push(row.into());
        }
    }
    // The empty space has the panel's own menu.
    let body: Node = div().id("panel").flex_col().flex_1().px(8.).context(panel_menu(words, empty)).children(items).into();
    let mut view = view([body]).header([button("refresh", "").icon("refresh").ghost().tooltip(words.refresh)]);
    view.style = Some(Style::default().p(0.).gap(0.));
    view.to_json()
}

fn scan() -> Vec<next_routes::App> {
    next_routes::scan(Path::new(ROOT))
}

/// What a click or a menu entry asks for, about the row `id`.
fn act(event: &Event, apps: &[next_routes::App]) {
    let file = event.id.strip_prefix("route:");
    let report = |r: Result<(), host::Error>| {
        if let Err(e) = r {
            host::notify(&format!("{e:?}"));
        }
    };
    let entry = if event.event == "click" && file.is_some() { "open" } else { event.item.as_str() };
    let copy = |text: &str| report(host::clipboard_write(text));
    match (entry, file) {
        ("open", Some(f)) => report(host::open_file(f, 0, 0)),
        ("copy-path", Some(f)) => match host::project_root() {
            Ok(root) => copy(&Path::new(&root).join(f).display().to_string()),
            Err(e) => report(Err(e)),
        },
        ("copy-relative", Some(f)) => copy(f),
        ("reveal-ide", Some(f)) => report(host::reveal(f, false)),
        ("reveal-system", Some(f)) => report(host::reveal(f, true)),
        ("copy-all", _) => copy(&apps.iter().flat_map(|a| a.routes.iter().map(|r| r.url.as_str())).collect::<Vec<_>>().join("\n")),
        (e, _) => {
            if let Some(url) = e.strip_prefix("copy-url:") {
                copy(url);
            }
        }
    }
}

/// The language and project the panel was last drawn for: a reload has no event to say them.
const SHOWN: &str = "shown";

struct Routes;

impl Guest for Routes {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, _args: String) -> Result<String, String> {
        Err(format!("unknown command {id}"))
    }

    fn on_event(kind: String, _path: String) {
        // Only once the panel was opened, and when the changes stop for 300 ms.
        if kind == "files-changed" && host::storage_get(SHOWN).is_some() {
            host::set_timer(1, 300, false);
        }
    }

    fn on_panel_message(_panel: String, message: String) -> Option<String> {
        let event = Event::parse(&message)?;
        let (locale, project) = (event.context.locale.clone(), event.context.project.clone());
        let _ = host::storage_set(SHOWN, Some(&format!("{locale}\n{project}")));
        let apps = scan();
        match event.event.as_str() {
            "click" if event.id == "refresh" => {}
            "menu" if event.item == "refresh" => {}
            "click" | "menu" => {
                act(&event, &apps);
                return None;
            }
            "open" => {}
            _ => return None,
        }
        Some(render(&apps, words(&locale), &project))
    }

    fn on_timer(_id: u32) {
        let Some(shown) = host::storage_get(SHOWN) else { return };
        let (locale, project) = shown.split_once('\n').unwrap_or((shown.as_str(), ""));
        host::post_to_panel(PANEL, &render(&scan(), words(locale), project));
    }

    fn on_process_output(_id: u32, _stderr: bool, _data: Vec<u8>) {}
    fn on_process_exit(_id: u32, _code: Option<i32>) {}
    fn on_socket_data(_id: u32, _data: Vec<u8>) {}
    fn on_socket_closed(_id: u32) {}
}

export!(Routes);
