//! The default shortcuts of the Tauri app (`ui/src/workbench/keymap.ts` `BINDINGS`): their names and how they are
//! written (« Ctrl+Maj+P »), for tooltips, menus and the palette.
use absinthe_i18n::tr;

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

/// Its keys (`comboKeys`): « Ctrl », « Maj », « Alt », then the key.
pub fn keys(id: &str) -> Vec<String> {
    let Some(b) = binding(id) else { return Vec::new() };
    let mut out = Vec::new();
    if b.ctrl {
        out.push("Ctrl".to_string());
    }
    if b.shift {
        out.push(tr!("keys.shift").to_string());
    }
    if b.alt {
        out.push("Alt".to_string());
    }
    out.push(match b.key {
        Text(t) => t.to_string(),
        Word(w) => w(),
        Physical(scan, fallback) => layout_char(scan).unwrap_or_else(|| fallback.to_string()),
    });
    out
}

/// « Ctrl+Maj+P » (`comboLabel`).
pub fn label(id: &str) -> String {
    keys(id).join("+")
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
    }
}
