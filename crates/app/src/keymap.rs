//! The default shortcuts of the Tauri app (`ui/src/workbench/keymap.ts` `BINDINGS`): their names and how they are
//! written (« Ctrl+Maj+P »), for tooltips, menus and the palette.
use absinthe_i18n::tr;

pub const MAC: bool = cfg!(target_os = "macos");

/// Shortcuts on the real Ctrl of macOS too, not Cmd (`ctrl` of `keymap.ts`): Cmd+Space is Spotlight, Cmd+Tab the app switcher.
const REAL_CTRL: &[&str] = &["nextTab", "prevTab", "newTerminal", "completion", "signature", "terminalSuggest", "debugRun", "stopTask"];

/// One binding: its id, its name, its key as written, and its modifiers (`ctrl`: Ctrl, or the « mod » key off macOS).
pub struct Binding {
    pub id: &'static str,
    label: fn() -> String,
    key: Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
}

/// How the key is written: itself, a translated word, or the character of a physical key on the user's layout.
#[derive(Clone, Copy)]
enum Key {
    Text(&'static str),
    Word(fn() -> String),
    /// A physical key (its scan code) whose character follows the layout (« ` » on QWERTY is « ² » on AZERTY).
    Physical(u32, &'static str),
}

macro_rules! b {
    ($id:literal, $label:literal, $key:expr, $ctrl:expr, $shift:expr, $alt:expr) => {
        Binding { id: $id, label: || tr!($label).to_string(), key: $key, ctrl: $ctrl, shift: $shift, alt: $alt }
    };
}

use Key::{Physical, Text, Word};

const ENTER: Key = Word(|| tr!("keymap.enter").to_string());
const SPACE: Key = Word(|| tr!("keymap.space").to_string());

pub const BINDINGS: &[Binding] = &[
    b!("save", "keymap.save", Text("S"), true, false, false),
    b!("find", "keymap.find_replace_in_file", Text("F"), true, false, false),
    b!("closeTab", "keymap.close_tab", Text("W"), true, false, false),
    b!("nextTab", "keymap.next_tab", Text("Tab"), true, false, false),
    b!("prevTab", "keymap.previous_tab", Text("Tab"), true, true, false),
    b!("newTerminal", "keymap.new_terminal", Physical(0x29, "`"), true, false, false),
    b!("newWindow", "keymap.new_window", Text("N"), true, true, false),
    b!("openProject", "keymap.open_a_folder", Text("O"), true, false, false),
    b!("preview", "keymap.markdown_slint_preview", Text("V"), true, true, false),
    b!("settings", "keymap.settings", Text(","), true, false, false),
    b!("help", "keymap.help", Text("F1"), false, false, false),
    b!("pluginsPanel", "keymap.settings_plugins", Text("X"), true, true, false),
    b!("problems", "keymap.problems", Text("M"), true, true, false),
    b!("cargoBuild", "keymap.build_with_cargo", Text("F9"), true, false, false),
    b!("gitPanel", "keymap.git_panel", Text("G"), true, true, false),
    b!("gitHistory", "keymap.git_history", Text("H"), true, true, false),
    b!("searchPanel", "keymap.search_in_project", Text("F"), true, true, false),
    b!("depsPanel", "keymap.dependencies_panel", Text("J"), true, true, false),
    b!("dbPanel", "keymap.databases_panel", Text("D"), true, true, false),
    b!("dockerPanel", "keymap.docker_panel", Text("O"), true, true, false),
    b!("palette", "keymap.search_or_run_a_command", Text("K"), true, false, false),
    b!("quickOpen", "keymap.go_to_file", Text("P"), true, false, false),
    b!("commands", "keymap.show_all_commands", Text("P"), true, true, false),
    b!("goToLine", "keymap.go_to_line", Text("G"), true, false, false),
    b!("searchCase", "keymap.match_case_search", Text("C"), false, false, true),
    b!("searchWord", "keymap.whole_word_search", Text("W"), false, false, true),
    b!("searchRegex", "keymap.regular_expression_search", Text("R"), false, false, true),
    b!("commit", "keymap.commit", ENTER, true, false, false),
    b!("nextChange", "keymap.next_hunk_diff", Text("F7"), false, false, false),
    b!("prevChange", "keymap.previous_hunk_diff", Text("F7"), false, true, false),
    b!("completion", "keymap.completion_suggestions", SPACE, true, false, false),
    b!("signature", "keymap.function_signature", SPACE, true, true, false),
    b!("definition", "keymap.go_to_definition", Text("F12"), false, false, false),
    b!("references", "keymap.find_references", Text("F12"), false, true, false),
    b!("format", "keymap.format_document", Text("F"), false, true, true),
    b!("rename", "keymap.rename_symbol", Text("F2"), false, false, false),
    b!("quickFix", "keymap.show_fixes", ENTER, false, false, true),
    b!("terminalSuggest", "keymap.show_suggestions_terminal", SPACE, true, false, false),
    b!("sqlRun", "keymap.run_statement_sql", ENTER, true, false, false),
    b!("sqlRunAll", "keymap.run_the_whole_script_sql", ENTER, true, true, false),
    b!("debugStart", "keymap.debug_continue", Text("F5"), false, false, false),
    b!("debugRun", "keymap.run_without_debugging", Text("F5"), true, false, false),
    b!("debugStop", "keymap.stop_debugging", Text("F5"), false, true, false),
    b!("debugPause", "keymap.pause", Text("F6"), false, false, false),
    b!("stepOver", "keymap.step_over", Text("F10"), false, false, false),
    b!("stepInto", "keymap.step_into", Text("F11"), false, false, false),
    b!("stepOut", "keymap.step_out", Text("F11"), false, true, false),
    b!("toggleBreakpoint", "keymap.breakpoint_add_remove", Text("F9"), false, false, false),
    b!("runTask", "keymap.run_the_chosen_task", Text("F10"), false, true, false),
    b!("stopTask", "keymap.stop_the_task_debugging_or", Text("F2"), true, false, false),
    b!("agentsDashboard", "keymap.agents_panel", Text("A"), true, true, false),
    b!("askAgent", "keymap.ask_the_agent", Text("K"), true, true, false),
    b!("cut", "keymap.cut", Text("X"), true, false, false),
    b!("copy", "keymap.copy", Text("C"), true, false, false),
    b!("paste", "keymap.paste", Text("V"), true, false, false),
    b!("selectAll", "keymap.select_all", Text("A"), true, false, false),
    b!("toggleComment", "keymap.comment_line", Physical(0x35, "/"), true, false, false),
];

/// The user's `keybindings.json` as read last: each id it names, its keys (`None`: disabled), the entries it could
/// not use, and whether the file itself could not be read (then never written over: its entries would be lost).
#[derive(Default)]
struct User {
    keys: Vec<(String, Option<crate::plugins::Combo>)>,
    errors: Vec<String>,
    unreadable: bool,
}

static USER: std::sync::RwLock<User> = std::sync::RwLock::new(User { keys: Vec::new(), errors: Vec::new(), unreadable: false });

/// Reads the user's file into the bindings in use (`effectiveBindings`); a plugin's entry (`plugin.…`) is left to them.
pub fn read_user(data: &std::path::Path) {
    let mut user = User::default();
    let map = match std::fs::read(data.join(absinthe_core::settings::KEYBINDINGS)) {
        Err(_) => serde_json::Map::new(),
        Ok(b) => match crate::plugins::parse_keybindings(&b) {
            Ok(m) => m,
            Err(e) => {
                user.errors.push(format!("{}: {e}", absinthe_core::settings::KEYBINDINGS));
                user.unreadable = true;
                serde_json::Map::new()
            }
        },
    };
    for (id, v) in map {
        if id.starts_with("plugin.") {
            continue;
        }
        if binding(&id).is_none() {
            user.errors.push(absinthe_i18n::tr!("keybindings.no_command_with_this_name", id = id.as_str()).to_string());
            continue;
        }
        match v.as_str().map(str::trim) {
            Some("") => user.keys.push((id, None)),
            Some(text) => match crate::plugins::parse_combo(text) {
                Ok(c) => user.keys.push((id, Some(c))),
                Err(e) => user.errors.push(format!("{}{id}{} : {e}", absinthe_i18n::tr!("quote.open"), absinthe_i18n::tr!("quote.close"))),
            },
            None => user.errors.push(absinthe_i18n::tr!("keybindings.write_the_combination_in_quotes", id = id.as_str()).to_string()),
        }
    }
    *USER.write().unwrap() = user;
}

/// Whether `keybindings.json` could not be read (not JSON): it is then left as it is.
pub fn user_unreadable() -> bool {
    USER.read().unwrap().unreadable
}

/// Whether `c` is the default keys of `id` (the file then needs no entry for it).
pub fn is_default(id: &str, c: &crate::plugins::Combo) -> bool {
    binding(id).is_some_and(|b| default_keystroke(b) == c.keystroke())
}

/// Each shortcut with the title of another whose keys it shares where both can be pressed (`conflicts`): window
/// shortcuts come before everything; the editor and a terminal never have the focus together.
// shortcut: CodeMirror's own keys (`EDITOR_KEYS`) are not checked: the GPUI editor's keys are gpui-component's; list
// them when its keymap is ported.
pub fn conflicts() -> Vec<(&'static str, String)> {
    let all: Vec<(&'static str, String, &'static str)> = BINDINGS.iter().map(|b| (b.id, label(b.id), scope(b.id))).filter(|(_, l, _)| !l.is_empty()).collect();
    let mut out = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            if a.1 == b.1 && (a.2 == b.2 || a.2 == "window" || b.2 == "window") {
                out.push((a.0, title(b.0)));
                out.push((b.0, title(a.0)));
            }
        }
    }
    out
}

/// `keybindings.json` changed: read again, every binding made again, every window drawn with the new keys.
pub fn reload(data: &std::path::Path, cx: &mut gpui_kit::App) {
    read_user(data);
    cx.clear_key_bindings();
    crate::bind_all(cx);
    cx.refresh_windows();
}

/// Reloads the shortcuts when `keybindings.json` is saved (« Ouvrir keybindings.json » edits it outside).
// shortcut: its date is read every second rather than watched; use the core's watcher if this file ever gets more readers.
pub fn watch(data: std::path::PathBuf, cx: &mut gpui_kit::App) {
    let file = data.join(absinthe_core::settings::KEYBINDINGS);
    let date = move || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let mut last = date();
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
        let now = date();
        if now != last {
            last = now;
            cx.update(|cx| reload(&data, cx));
        }
    })
    .detach();
}

/// The entries of `keybindings.json` that could not be used.
pub fn user_errors() -> Vec<String> {
    USER.read().unwrap().errors.clone()
}

/// Whether `keybindings.json` sets `id`.
pub fn is_user(id: &str) -> bool {
    USER.read().unwrap().keys.iter().any(|(i, _)| i == id)
}

/// The user's keys of `id`: none when the file leaves it, `Some(None)` when it disables it.
fn user_combo(id: &str) -> Option<Option<crate::plugins::Combo>> {
    USER.read().unwrap().keys.iter().find(|(i, _)| i == id).map(|(_, c)| c.clone())
}

/// The actions a shortcut runs and where (a key context), as GPUI binds them.
fn targets(id: &str) -> Vec<(Box<dyn gpui_kit::Action>, Option<&'static str>)> {
    use crate::workbench as w;
    use gpui_kit::component::input as gi;
    const WB: Option<&str> = Some("Workbench");
    const ED: Option<&str> = Some("EditorPanel");
    let one = |a: Box<dyn gpui_kit::Action>, c: Option<&'static str>| vec![(a, c)];
    match id {
        "save" => vec![(Box::new(crate::editor::Save), ED), (Box::new(crate::editor::Save), Some("DiffPanel"))],
        "find" => vec![(Box::new(gi::Search), ED), (Box::new(gi::Search), Some("DiffPanel"))],
        "closeTab" => one(Box::new(w::CloseTab), WB),
        "terminalSuggest" => one(Box::new(crate::terminal::ShowSuggestions), Some("Terminal")),
        "nextTab" => one(Box::new(w::NextTab), WB),
        "prevTab" => one(Box::new(w::PrevTab), WB),
        "newTerminal" => one(Box::new(w::NewTerminal), WB),
        "newWindow" => vec![(Box::new(w::NewWindow), WB), (Box::new(crate::home::NewWindow), Some("AbHome"))],
        "openProject" => vec![(Box::new(w::OpenFolder), WB), (Box::new(crate::home::OpenFolder), Some("AbHome"))],
        "preview" => one(Box::new(w::Preview), WB),
        "settings" => vec![(Box::new(w::ShowSettings), WB), (Box::new(crate::home::Settings), Some("AbHome"))],
        "help" => one(Box::new(crate::help::ShowHelp), None),
        "pluginsPanel" => one(Box::new(w::ShowPlugins), WB),
        "problems" => one(Box::new(w::ShowProblems), WB),
        "cargoBuild" => one(Box::new(w::CargoBuild), WB),
        "gitPanel" => one(Box::new(w::ShowGit), WB),
        "gitHistory" => one(Box::new(w::ShowHistory), WB),
        "searchPanel" => one(Box::new(w::ShowSearch), WB),
        "depsPanel" => one(Box::new(w::ShowDeps), WB),
        "dbPanel" => one(Box::new(w::ShowDb), WB),
        "dockerPanel" => one(Box::new(w::ShowDocker), WB),
        "palette" => one(Box::new(w::CommandPalette), WB),
        "quickOpen" => one(Box::new(w::QuickOpen), WB),
        "commands" => one(Box::new(w::ShowCommands), WB),
        "goToLine" => one(Box::new(w::GoToLine), WB),
        "searchCase" => one(Box::new(crate::search_panel::SearchCase), Some("SearchFields")),
        "searchWord" => one(Box::new(crate::search_panel::SearchWord), Some("SearchFields")),
        "searchRegex" => one(Box::new(crate::search_panel::SearchRegex), Some("SearchFields")),
        "nextChange" => one(Box::new(w::diff_panel::NextChange), Some("DiffPanel")),
        "prevChange" => one(Box::new(w::diff_panel::PrevChange), Some("DiffPanel")),
        "completion" => one(Box::new(gi::ShowCompletions), ED),
        "signature" => one(Box::new(crate::editor::SignatureHelp), ED),
        "definition" => one(Box::new(gi::GoToDefinition), ED),
        "references" => one(Box::new(crate::editor::FindReferences), ED),
        "format" => one(Box::new(crate::editor::FormatDocument), ED),
        "rename" => one(Box::new(crate::editor::RenameSymbol), ED),
        "quickFix" => one(Box::new(gi::ToggleCodeActions), ED),
        "sqlRunAll" => one(Box::new(crate::db::RunAll), Some("SqlConsole")),
        "debugStart" => one(Box::new(w::DebugStart), WB),
        "debugRun" => one(Box::new(w::DebugRun), WB),
        "debugStop" => one(Box::new(w::DebugStop), WB),
        "debugPause" => one(Box::new(w::DebugPause), WB),
        "stepOver" => one(Box::new(w::StepOver), WB),
        "stepInto" => one(Box::new(w::StepInto), WB),
        "stepOut" => one(Box::new(w::StepOut), WB),
        "toggleBreakpoint" => one(Box::new(crate::editor::ToggleBreakpoint), ED),
        "runTask" => one(Box::new(w::RunTask), WB),
        "stopTask" => one(Box::new(w::StopTask), WB),
        "agentsDashboard" => one(Box::new(w::ShowAgents), WB),
        "askAgent" => one(Box::new(w::AskAgent), WB),
        "toggleComment" => one(Box::new(crate::editor::ToggleComment), ED),
        // shortcut: the editor's own keys (cut, copy, paste, select all, Ctrl+Entrée of the commit message and of a SQL
        // statement, the terminal's suggestions) stay where gpui-component and the panels bind them: the file does not
        // move them yet.
        _ => Vec::new(),
    }
}

/// Window shortcuts a focused terminal leaves to the app (the others are the shell's).
const GLOBAL_IN_TERMINAL: &[&str] = &[
    "nextTab", "prevTab", "newTerminal", "cargoBuild", "gitPanel", "gitHistory", "searchPanel", "commands", "debugStart", "debugRun", "debugStop", "debugPause", "stepOver",
    "stepInto", "stepOut", "runTask", "stopTask", "agentsDashboard",
];

/// Shortcuts the app leaves to a focused terminal. Off macOS they use Ctrl, which shells need (Ctrl+W deletes a word,
/// Ctrl+S and Ctrl+Q flow control, Ctrl+K, Ctrl+P and Ctrl+G line editing…). One the user moved is judged by its new
/// keys: the shell's when they are Ctrl and a character alone.
fn terminal_keeps(id: &str, moved: Option<&crate::plugins::Combo>, mac: bool) -> bool {
    !mac && scope(id) == "window"
        && match moved {
            Some(c) => c.is_shell_key(),
            None => !GLOBAL_IN_TERMINAL.contains(&id),
        }
}

/// GPUI's name of a binding's default keys (« ctrl-shift-p »).
fn default_keystroke(b: &Binding) -> String {
    let key = match b.key {
        Text(t) => t.to_lowercase(),
        Word(w) if w() == tr!("keymap.space") => "space".into(),
        Word(_) => "enter".into(),
        Physical(_, fallback) => physical_key(b.id).unwrap_or_else(|| fallback.to_string()),
    };
    format!("{}{key}", prefix(modifiers(b, MAC)))
}

/// Ctrl, Cmd, Maj, Alt of a binding's default keys.
fn modifiers(b: &Binding, mac: bool) -> [bool; 4] {
    let cmd = b.ctrl && mac && !REAL_CTRL.contains(&b.id);
    [b.ctrl && !cmd, cmd, b.shift, b.alt]
}

/// GPUI's name of these modifiers (Ctrl, Cmd, Maj, Alt).
pub fn prefix([ctrl, cmd, shift, alt]: [bool; 4]) -> String {
    [(ctrl, "ctrl-"), (cmd, "cmd-"), (alt, "alt-"), (shift, "shift-")].into_iter().filter(|(on, _)| *on).map(|(_, p)| p).collect()
}

/// Binds every shortcut: its default keys, or the user's (`keybindings.json`), the default then taken from it.
pub fn bind(cx: &mut gpui_kit::App) {
    use gpui_kit::{KeyBinding, KeyBindingContextPredicate, NoAction};
    // Tab completes in a shell: it does not move the focus there.
    let mut out = ["tab", "shift-tab"].map(|k| KeyBinding::new(k, NoAction, Some("Terminal"))).to_vec();
    let load = |keys: &str, action: Box<dyn gpui_kit::Action>, context: Option<&str>, cx: &gpui_kit::App| {
        let predicate = context.and_then(|c| KeyBindingContextPredicate::parse(c).ok()).map(std::rc::Rc::new);
        KeyBinding::load(keys, action, predicate, false, None, cx).ok()
    };
    for b in BINDINGS {
        let targets = targets(b.id);
        if targets.is_empty() {
            continue;
        }
        let default = default_keystroke(b);
        let user = user_combo(b.id);
        let moved = user.as_ref().and_then(|c| c.as_ref());
        if terminal_keeps(b.id, moved, MAC) {
            out.extend(load(&moved.map_or(default.clone(), |c| c.keystroke()), Box::new(NoAction), Some("Terminal"), cx));
        }
        for (action, context) in targets {
            match &user {
                None => out.extend(load(&default, action, context, cx)),
                Some(c) => {
                    out.extend(load(&default, Box::new(NoAction), context, cx));
                    if let Some(c) = c {
                        out.extend(load(&c.keystroke(), action, context, cx));
                    }
                }
            }
        }
    }
    cx.bind_keys(out);
}

pub fn binding(id: &str) -> Option<&'static Binding> {
    BINDINGS.iter().find(|b| b.id == id)
}

/// Where it acts (`scope` of `keymap.ts`): `window` (the default), `editor`, `terminal` or `sql`.
pub fn scope(id: &str) -> &'static str {
    const EDITOR: &[&str] = &[
        "searchCase", "searchWord", "searchRegex", "commit", "nextChange", "prevChange", "completion", "signature", "definition", "references",
        "format", "rename", "quickFix", "toggleBreakpoint", "cut", "copy", "paste", "selectAll", "toggleComment",
    ];
    match id {
        "terminalSuggest" => "terminal",
        "sqlRun" | "sqlRunAll" => "sql",
        _ if EDITOR.contains(&id) => "editor",
        _ => "window",
    }
}

/// The shortcut's name (« Afficher toutes les commandes »).
pub fn title(id: &str) -> String {
    binding(id).map(|b| (b.label)()).unwrap_or_default()
}

/// Its keys in use (`comboLabel`): « Ctrl+Maj+P », « ⇧⌘P » on macOS; empty when disabled.
pub fn label(id: &str) -> String {
    let Some(b) = binding(id) else { return String::new() };
    if let Some(user) = user_combo(id) {
        return user.map(|c| c.label()).unwrap_or_default();
    }
    let key = match b.key {
        Text(t) => t.to_string(),
        Word(w) => w(),
        Physical(scan, fallback) => layout_char(scan).unwrap_or_else(|| fallback.to_string()),
    };
    written(MAC, modifiers(b, MAC), key)
}

/// These modifiers (Ctrl, Cmd, Maj, Alt) and this key as the user reads them.
pub fn written(mac: bool, [ctrl, cmd, shift, alt]: [bool; 4], key: String) -> String {
    let words = if mac { [(ctrl, "⌃"), (alt, "⌥"), (shift, "⇧"), (cmd, "⌘")] } else { [(ctrl || cmd, "Ctrl"), (shift, tr!("keys.shift")), (alt, "Alt"), (false, "")] };
    words.into_iter().filter(|(on, _)| *on).map(|(_, w)| w.to_string()).chain([key]).collect::<Vec<_>>().join(if mac { "" } else { "+" })
}

/// One keycap per key of a label (`Keys.tsx`): on macOS each symbol has its own, the key's name stays whole.
pub fn caps(mac: bool, label: &str) -> Vec<String> {
    if !mac {
        return label.split('+').map(String::from).collect();
    }
    let key = label.trim_start_matches(['⌃', '⌥', '⇧', '⌘']);
    let symbols = label[..label.len() - key.len()].chars().map(String::from);
    symbols.chain((!key.is_empty()).then(|| key.to_string())).collect()
}

/// The character the user's keyboard layout gives the key at a physical place (its scan code: `navigator.keyboard.getLayoutMap`
/// keys by `code`, the place, so AZERTY's `Backquote` is « ² »).
#[cfg(windows)]
fn layout_char(scan: u32) -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK};
    // SAFETY: pure lookups in the active layout's tables.
    let c = unsafe { MapVirtualKeyW(MapVirtualKeyW(scan, MAPVK_VSC_TO_VK), MAPVK_VK_TO_CHAR) } & 0x7fff_ffff;
    char::from_u32(c).filter(|c| !c.is_control()).map(|c| c.to_uppercase().to_string())
}

/// The key of a binding at a physical place as GPUI names it on this layout (« ² » on AZERTY), to bind it.
pub fn physical_key(id: &str) -> Option<String> {
    match binding(id)?.key {
        Physical(scan, _) => layout_char(scan).map(|c| c.to_lowercase()),
        _ => None,
    }
}

// shortcut: on macOS the QWERTY character stands for the place (« ` » is not left of 1 on an AZERTY Mac): ask the layout
// (`UCKeyTranslate`) if a user there needs « Nouveau terminal » without `keybindings.json`.
#[cfg(not(windows))]
fn layout_char(_: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn labels_join_the_modifiers_and_the_key() {
        absinthe_i18n::set_language("fr");
        assert_eq!(super::label("commands"), "Ctrl+Maj+P");
        assert_eq!(super::label("definition"), "F12");
        assert_eq!(super::label("quickFix"), "Alt+Entrée");
        assert_eq!(super::title("quickOpen"), "Aller au fichier");
        assert_eq!(super::caps(false, "Ctrl+Maj+P"), ["Ctrl", "Maj", "P"]);
        let mac = super::written(true, [false, true, true, false], "Entrée".into());
        assert_eq!(mac, "⇧⌘Entrée");
        assert_eq!(super::caps(true, &mac), ["⇧", "⌘", "Entrée"]);
    }

    #[test]
    fn a_terminal_keeps_the_shell_s_keys() {
        let keeps = |id, mac| super::terminal_keeps(id, None, mac);
        assert!(keeps("closeTab", false) && keeps("palette", false), "Ctrl+W, Ctrl+K");
        assert!(!keeps("newTerminal", false) && !keeps("terminalSuggest", false) && !keeps("closeTab", true));
    }

    #[test]
    fn every_default_is_a_keystroke_gpui_reads() {
        absinthe_i18n::set_language("fr");
        for b in super::BINDINGS {
            let k: &'static str = super::default_keystroke(b).leak();
            assert!(gpui_kit::Keystroke::parse(&k).is_ok(), "{}: {k}", b.id);
        }
        assert_eq!(super::default_keystroke(super::binding("completion").unwrap()), "ctrl-space");
        assert_eq!(super::prefix(super::modifiers(super::binding("commands").unwrap(), true)), "cmd-shift-");
        assert_eq!(super::prefix(super::modifiers(super::binding("completion").unwrap(), true)), "ctrl-");
        assert_eq!(super::default_keystroke(super::binding("quickFix").unwrap()), "alt-enter");
    }
}
