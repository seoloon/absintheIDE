//! What the windows show of the plugins: permissions as the user reads them, the plugins' shortcuts,
//! a file's language for `when = "language:<id>"`, and the plugins' panels (`panel`, drawn by `draw`).
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;

use absinthe_i18n::tr;
use absinthe_plugins::contributions::Merged;
use gpui_kit::*;

use crate::keymap;

mod chart;
mod code;
mod draw;
mod float;
mod panel;
mod zoom;
pub(crate) use draw::{markdown, open_link};
pub(crate) use panel::picture;
pub use panel::PluginPanel;

/// A permission as the user reads it before accepting (`permissionText`).
pub fn permission_text(permission: &str) -> String {
    let (kind, what) = permission.split_once(':').unwrap_or((permission, ""));
    match kind {
        "full" => tr!("permissionText.full_access").into(),
        "process" => tr!("permissionText.run_the_program_not_isolated", what = what),
        "network" if what.eq_ignore_ascii_case("localhost") => tr!("permissionText.contact_programs_on_this").into(),
        "network" => tr!("permissionText.contact_on_the_internet", what = what),
        "fs" if what == "project:write" => tr!("permissionText.modify_project_files").into(),
        "fs" if what == "home:read" => tr!("permissionText.read_your_personal_folder").into(),
        "fs" if what == "home:write" => tr!("permissionText.modify_your_personal_folder").into(),
        "fs" if what == "any:read" => tr!("permissionText.read_all_your_disks").into(),
        "fs" if what == "any:write" => tr!("permissionText.modify_all_your_disks").into(),
        "fs" => tr!("permissionText.read_project_files").into(),
        "documents" => tr!("permissionText.read_open_documents").into(),
        "secrets" => tr!("permissionText.keep_its_own_secrets_in").into(),
        "editor" => tr!("permissionText.open_files_in_the_editor").into(),
        "diagnostics" => tr!("permissionText.show_problems_in_your_files").into(),
        "status-bar" => tr!("permissionText.show_items_in_the_status_bar").into(),
        "clipboard" => tr!("permissionText.write_the_clipboard").into(),
        "git" => tr!("permissionText.run_git_not_isolated").into(),
        "terminal" => tr!("permissionText.type_in_its_terminals").into(),
        "tools" => tr!("permissionText.install_and_run_its_tools").into(),
        _ => permission.into(),
    }
}

/// A file's language for `when = "language:<id>"` (`languageId`): the extension, except where the id differs from it.
pub fn language_id(path: &Path) -> String {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let id = match ext.as_str() {
        "rs" => "rust",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "md" => "markdown",
        "py" => "python",
        "rb" => "ruby",
        "sh" => "shellscript",
        "yml" => "yaml",
        _ => return plugin_lang(path).map_or(ext, |l| l.id.clone()),
    };
    id.into()
}

static SNIPPETS: std::sync::OnceLock<Vec<absinthe_plugins::contributions::Snippet>> = std::sync::OnceLock::new();
static LANGS: std::sync::OnceLock<Vec<PluginLang>> = std::sync::OnceLock::new();

/// A language a plugin declares, as the editor uses it.
pub struct PluginLang {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    /// The editor's grammar for it (a built-in one, or the plugin's own named by `id`).
    pub mode: Option<&'static str>,
    pub comment: Option<&'static str>,
    /// (tab size, hard tabs).
    pub indent: Option<(usize, bool)>,
    /// The asset path of its file icon (`tabler/<name>.svg`, or `plugin-icons/<id>.svg`).
    pub icon: Option<&'static str>,
}

static ICON_SVGS: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();

/// The SVG of a plugin's own file icon (`plugin-icons/<id>.svg`).
pub fn plugin_icon_svg(id: &str) -> Option<&'static [u8]> {
    ICON_SVGS.get()?.get(id).map(|s| s.as_bytes())
}

/// The panels' own tool bar icons seen so far, by their content.
static PANEL_ICONS: std::sync::Mutex<BTreeMap<u64, String>> = std::sync::Mutex::new(BTreeMap::new());

/// The asset path of a panel's own icon (`panel-icons/<hash>.svg`): another content, another path.
pub fn panel_icon(svg: &str) -> String {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut h = DefaultHasher::new();
    svg.hash(&mut h);
    let key = h.finish();
    PANEL_ICONS.lock().unwrap().entry(key).or_insert_with(|| svg.to_string());
    format!("panel-icons/{key}.svg")
}

pub fn panel_icon_svg(key: &str) -> Option<Vec<u8>> {
    PANEL_ICONS.lock().unwrap().get(&key.parse().ok()?).map(|s| s.clone().into_bytes())
}

/// The file icon the plugin of `ext` (an extension, lowercase) gives.
pub fn icon_of_ext(ext: &str) -> Option<&'static str> {
    LANGS.get()?.iter().find(|l| l.extensions.iter().any(|e| e == ext))?.icon
}

/// What the active plugins give the editor, read once at start: their snippets and languages. A grammar of their own is
/// handed to the highlighter before any file is colored.
pub fn set_coloring(snippets: Vec<absinthe_plugins::contributions::Snippet>, langs: Vec<absinthe_plugins::contributions::Lang>) {
    let _ = SNIPPETS.set(snippets);
    gpui_kit::component::highlighter::register_syntax("powershell", include_str!("../assets/powershell.sublime-syntax").into());
    // Leaked once: the editor names a grammar and a comment token by `&'static str`.
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let mut svgs = HashMap::new();
    let langs = langs
        .into_iter()
        .map(|l| {
            // A Tabler icon of the IDE by name, else the plugin's own SVG; neither: the plain file icon.
            let icon = match (l.icon.filter(|n| crate::icons::tabler(n).is_some()), l.icon_svg) {
                (Some(name), _) => Some(leak(format!("tabler/{name}.svg"))),
                (None, Some(svg)) => {
                    svgs.insert(l.id.clone(), svg);
                    Some(leak(format!("plugin-icons/{}.svg", l.id)))
                }
                _ => None,
            };
            let mode = match (l.grammar, l.highlight) {
                (Some(text), _) => {
                    gpui_kit::component::highlighter::register_syntax(&l.id, text);
                    Some(leak(l.id.clone()))
                }
                (None, h) => h.map(leak),
            };
            PluginLang { name: l.name.unwrap_or_else(|| l.id.clone()), extensions: l.extensions.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect(), mode, comment: l.comment.map(leak), indent: l.tab_size.map(|n| (n, l.hard_tabs)), icon, id: l.id }
        })
        .collect();
    let _ = ICON_SVGS.set(svgs);
    let _ = LANGS.set(langs);
}

/// The plugin language of a file, from its extension.
pub fn plugin_lang(path: &Path) -> Option<&'static PluginLang> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    LANGS.get()?.iter().find(|l| l.extensions.contains(&ext))
}

/// The plugins' snippets for a language id (`language_id`).
pub fn snippets_for(language: &str) -> impl Iterator<Item = &'static absinthe_plugins::contributions::Snippet> + '_ {
    SNIPPETS.get().into_iter().flatten().filter(move |s| s.language == language)
}

/// A snippet body ready to insert: its text, and its tab stops (byte ranges of the text) in the order Tab visits them,
/// `$0` (or the end of the text) last.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    pub stops: Vec<std::ops::Range<usize>>,
}

/// `$1`, `${1:default}`, `${1|a,b|}` and `$0` of a VS Code snippet body. A second `$1` (a mirror) is plain empty text.
// shortcut: no variables (`$TM_FILENAME`) and mirrors do not follow the first one; add them if a plugin asks.
pub fn snippet_expand(body: &str) -> Expansion {
    fn walk(body: &str, out: &mut String, stops: &mut Vec<(u32, std::ops::Range<usize>)>) {
        let mut it = body.chars().peekable();
        while let Some(c) = it.next() {
            if c != '$' {
                out.push(c);
                continue;
            }
            match it.peek().copied() {
                Some(d) if d.is_ascii_digit() => {
                    let mut n = 0u32;
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        n = n.saturating_mul(10).saturating_add(d.to_digit(10).unwrap_or(0));
                    }
                    stops.push((n, out.len()..out.len()));
                }
                Some('{') => {
                    it.next();
                    let (mut inner, mut depth) = (String::new(), 1);
                    for x in it.by_ref() {
                        depth += (x == '{') as i32 - (x == '}') as i32;
                        if depth == 0 {
                            break;
                        }
                        inner.push(x);
                    }
                    let digits: String = inner.chars().take_while(char::is_ascii_digit).collect();
                    let rest = &inner[digits.len()..];
                    let start = out.len();
                    if let Some(t) = rest.strip_prefix(':') {
                        walk(t, out, stops);
                    } else if let Some(t) = rest.strip_prefix('|') {
                        out.push_str(t.trim_end_matches('|').split(',').next().unwrap_or_default());
                    }
                    if let Ok(n) = digits.parse() {
                        stops.push((n, start..out.len()));
                    }
                }
                _ => out.push('$'),
            }
        }
    }
    let (mut text, mut found) = (String::new(), Vec::new());
    walk(body, &mut text, &mut found);
    // `$0` after every other; a number once (its first place).
    found.sort_by_key(|(n, _)| (*n == 0, *n));
    found.dedup_by_key(|(n, _)| *n);
    let final_stop = found.iter().any(|(n, _)| *n == 0);
    let mut stops: Vec<_> = found.into_iter().map(|(_, r)| r).collect();
    if !final_stop {
        stops.push(text.len()..text.len());
    }
    Expansion { text, stops }
}

/// A plugin's keys (`Combo`), as GPUI names the key.
#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    /// Cmd too off macOS, where it is a key of its own.
    ctrl: bool,
    cmd: bool,
    shift: bool,
    alt: bool,
    key: String,
}

/// Named keys: GPUI's name, the English and French names (written and shown), other accepted names (`NAMED`).
const NAMED: &[&[&str]] = &[
    &["space", "Space", "Espace", " "],
    &["enter", "Enter", "Entrée", "return"],
    &["tab", "Tab", "Tab"],
    &["escape", "Esc", "Échap", "echap"],
    &["backspace", "Backspace", "Retour arrière", "retour"],
    &["delete", "Del", "Suppr"],
    &["insert", "Ins", "Inser"],
    &["home", "Home", "Début", "debut"],
    &["end", "End", "Fin"],
    &["pageup", "Page Up", "Page préc.", "pgup"],
    &["pagedown", "Page Down", "Page suiv.", "pgdn"],
    &["up", "Up", "Haut", "arrowup"],
    &["down", "Down", "Bas", "arrowdown"],
    &["left", "Left", "Gauche", "arrowleft"],
    &["right", "Right", "Droite", "arrowright"],
];

/// `"Ctrl+Maj+K"` → its keys, or why it cannot be one (`parseCombo`).
// shortcut: no physical key (`[Code]`) ; add it if a plugin needs a key that takes AltGr.
pub fn parse_combo(text: &str) -> Result<Combo, String> {
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let main = parts.pop().unwrap_or_default();
    let mut c = Combo { ctrl: false, cmd: false, shift: false, alt: false, key: String::new() };
    for p in parts {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => c.ctrl = true,
            // Ctrl and Cmd are two keys on macOS only: elsewhere Cmd is Ctrl.
            "cmd" | "command" | "mod" | "meta" | "⌘" if keymap::MAC => c.cmd = true,
            "cmd" | "command" | "mod" | "meta" | "⌘" => c.ctrl = true,
            "maj" | "shift" => c.shift = true,
            "alt" | "option" | "opt" => c.alt = true,
            _ => return Err(tr!("keybindings.unknown_modifier_key", text = text, p = p)),
        }
    }
    let lower = main.to_lowercase();
    let f = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n));
    if f.is_some() {
        c.key = lower;
    } else if let Some(n) = NAMED.iter().find(|n| n.iter().any(|x| x.to_lowercase() == lower)) {
        c.key = n[0].into();
    } else if main.chars().count() == 1 {
        c.key = lower;
    } else {
        return Err(if main.is_empty() { tr!("keybindings.the_key_is_missing", text = text) } else { tr!("keybindings.unknown_key", text = text, main = main) });
    }
    if c.ctrl && c.alt && !keymap::MAC {
        return Err(tr!("keybindings.refused", text = text, ALTGR = tr!("keybindings.ctrl_alt_is_altgr_on")));
    }
    // Alone (or with Maj), a key that types, moves the cursor or closes a dialog would be taken from every field.
    if !c.ctrl && !c.cmd && !c.alt && f.is_none() {
        return Err(tr!("keybindings.alone_or_with_shift_this", text = text));
    }
    Ok(c)
}

impl Combo {
    /// Ctrl and a character alone: a shell's own key.
    pub fn is_shell_key(&self) -> bool {
        self.ctrl && !self.shift && !self.alt && self.key.chars().count() == 1
    }

    /// The key's own name (« K », « Entrée »).
    fn key_name(&self) -> String {
        match self.key.as_str() {
            "enter" => tr!("keymap.enter").to_string(),
            "space" => tr!("keymap.space").to_string(),
            k => NAMED.iter().find(|n| n[0] == k).map_or_else(|| k.to_uppercase(), |n| n[if absinthe_i18n::language() == "fr" { 2 } else { 1 }].to_string()),
        }
    }

    /// As `keymap::label` writes the built-in ones.
    pub fn label(&self) -> String {
        keymap::written(keymap::MAC, [self.ctrl, self.cmd, self.shift, self.alt], self.key_name())
    }

    /// As `keybindings.json` writes them (`formatCombo`): words on every system.
    pub fn text(&self) -> String {
        let words = [(self.ctrl, "Ctrl"), (self.shift, tr!("keys.shift")), (self.alt, "Alt"), (self.cmd, "Cmd")];
        words.into_iter().filter(|(on, _)| *on).map(|(_, w)| w.to_string()).chain([self.key_name()]).collect::<Vec<_>>().join("+")
    }

    /// GPUI's name of these keys (« ctrl-shift-k »).
    pub fn keystroke(&self) -> String {
        format!("{}{}", keymap::prefix([self.ctrl, self.cmd, self.shift, self.alt]), self.key)
    }

    pub fn matches(&self, k: &Keystroke) -> bool {
        let m = &k.modifiers;
        let mods = if keymap::MAC { m.control == self.ctrl && m.platform == self.cmd } else { (m.control || m.platform) == self.ctrl };
        mods && m.shift == self.shift && m.alt == self.alt && k.key.eq_ignore_ascii_case(&self.key)
    }
}

/// One usable shortcut of a plugin.
pub struct Binding {
    pub plugin: String,
    pub command: String,
    pub combo: Combo,
}

/// The plugins' shortcuts that can be used (`pluginBindings`): a built-in one always wins, then the first plugin; the
/// user's `keybindings.json` (`"plugin.<command>"`) moves or disables one.
// shortcut: the editor's own keys are not checked, as in `keymap.rs`.
pub fn bindings(merged: &Merged, user: &serde_json::Map<String, serde_json::Value>) -> (Vec<Binding>, Vec<String>) {
    let builtin: Vec<(String, String)> = crate::keymap::BINDINGS.iter().map(|b| (crate::keymap::label(b.id), crate::keymap::title(b.id))).collect();
    let (mut out, mut problems) = (Vec::<Binding>::new(), Vec::new());
    for k in &merged.keybindings {
        let item = &k.item;
        let own = user.get(&format!("plugin.{}", item.command));
        if own.and_then(|o| o.as_str()) == Some("") {
            continue;
        }
        let combo = match parse_combo(own.and_then(|o| o.as_str()).unwrap_or(&item.key)) {
            Ok(c) => c,
            Err(e) => {
                problems.push(format!("{} : {e}", item.command));
                continue;
            }
        };
        let label = combo.label();
        let taken = builtin.iter().find(|(l, _)| *l == label).map(|(_, t)| t.clone()).or_else(|| out.iter().find(|b| b.combo == combo).map(|b| b.command.clone()));
        match taken {
            Some(taken) => problems.push(tr!("contributions.is_already_taken_by", command = item.command.as_str(), key = item.key.as_str(), taken = taken)),
            None => out.push(Binding { plugin: k.plugin.clone(), command: item.command.clone(), combo }),
        }
    }
    (out, problems)
}

/// The user's `keybindings.json` (none when missing or unreadable).
pub fn user_keybindings(data: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(data.join(absinthe_core::settings::KEYBINDINGS)).ok().and_then(|b| parse_keybindings(&b).ok()).unwrap_or_default()
}

/// `keybindings.json`'s text as JSON; a BOM, which Windows editors may write, is let through.
pub fn parse_keybindings(bytes: &[u8]) -> serde_json::Result<serde_json::Map<String, serde_json::Value>> {
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

#[cfg(test)]
mod tests {
    /// Writing the personal folder or every disk lets a plugin start programs at login: as much as `network:localhost`.
    #[test]
    fn writing_outside_the_project_says_it_can_do_anything() {
        use super::permission_text;
        for p in ["network:localhost", "fs:home:write", "fs:any:write"] {
            assert!(permission_text(p).contains("tout ce que vous pouvez"), "{p}: {}", permission_text(p));
        }
    }

    #[test]
    fn local_network_and_disks_have_their_own_words() {
        use super::permission_text;
        let generic = [permission_text("network:localhost.invalid"), permission_text("fs:project:read")];
        let own = [permission_text("network:localhost"), permission_text("fs:home:write"), permission_text("fs:any:read")];
        for (i, text) in own.iter().enumerate() {
            assert!(!generic.iter().any(|g| g.replace("localhost.invalid", "localhost") == *text || g == text), "{text}");
            assert!(own.iter().skip(i + 1).all(|other| other != text), "{text}");
        }
    }

    #[test]
    fn editor_permissions_have_their_own_words() {
        use super::permission_text;
        let own = ["editor", "diagnostics", "status-bar", "git", "terminal", "clipboard"].map(|p| (p, permission_text(p)));
        for (i, (p, text)) in own.iter().enumerate() {
            assert!(text != p && !text.contains("permissionText"), "{p}: {text}");
            assert!(own.iter().skip(i + 1).all(|(_, other)| other != text), "{text}");
        }
        // `git -c alias.x=!program x` runs anything.
        assert!(permission_text("git").contains("tout ce que vous pouvez"));
    }

    #[test]
    fn snippet_expand_gives_text_and_stops() {
        let e = super::snippet_expand("for ${1:i} in ${2|a,b|} {\n\t$0\n} $$");
        assert_eq!(e.text, "for i in a {\n\t\n} $$");
        assert_eq!(e.stops, vec![4..5, 9..10, 14..14]);
        assert_eq!(super::snippet_expand("end").stops, vec![3..3]);
    }

    use super::{bindings, language_id, parse_combo};
    use absinthe_plugins::contributions::{Merged, Owned};
    use absinthe_plugins::manifest::Keybinding;
    use std::path::Path;

    fn merged(keys: &[(&str, &str)]) -> Merged {
        let keybindings = keys.iter().map(|(command, key)| Owned { plugin: "a.b".into(), item: Keybinding { command: command.to_string(), key: key.to_string() } }).collect();
        Merged { keybindings, ..Default::default() }
    }

    #[test]
    fn a_plugin_key_needs_ctrl_or_alt_unless_it_is_a_function_key() {
        assert!(parse_combo("Ctrl+Maj+K").is_ok());
        assert!(parse_combo("F8").is_ok());
        assert!(parse_combo("Maj+K").is_err());
        assert!(parse_combo("Ctrl+Alt+K").is_err());
        assert!(parse_combo("Hyper+K").is_err());
        assert!(parse_combo("Ctrl+").is_err());
    }

    #[test]
    fn the_user_moves_or_disables_a_plugin_key_and_the_first_plugin_keeps_it() {
        let m = merged(&[("a.b.one", "F8"), ("a.b.two", "F8"), ("a.b.three", "F4")]);
        let user = serde_json::json!({ "plugin.a.b.three": "" }).as_object().unwrap().clone();
        let (found, problems) = bindings(&m, &user);
        assert_eq!(found.iter().map(|b| b.command.as_str()).collect::<Vec<_>>(), ["a.b.one"]);
        assert_eq!(problems.len(), 1);
        let user = serde_json::json!({ "plugin.a.b.two": "Ctrl+Maj+F3" }).as_object().unwrap().clone();
        assert_eq!(bindings(&m, &user).0.len(), 3);
    }

    #[test]
    fn a_file_language_is_its_id() {
        assert_eq!(language_id(Path::new("src/main.rs")), "rust");
        assert_eq!(language_id(Path::new("a.lua")), "lua");
    }
}
