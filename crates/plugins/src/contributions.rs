//! The declarative contributions of the active plugins, merged. The IDE's own entries always win over these
//! (checked where they are used); between plugins, the first one keeps what both claim.

use absinthe_i18n::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use absinthe_project::detect::stack::{is_program, StackDecl};
use regex::Regex;
use serde::Serialize;

use crate::manifest::{is_name, CommandDecl, Keybinding, Manifest, Menu, PanelDecl};

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub themes: Vec<Theme>,
    pub commands: Vec<Owned<CommandDecl>>,
    pub keybindings: Vec<Owned<Keybinding>>,
    pub menus: Vec<Owned<Menu>>,
    pub panels: Vec<Owned<PanelDecl>>,
    /// The SVG of the panels whose `icon` is a file of their plugin, by `plugin/panel`.
    pub panel_icons: BTreeMap<String, String>,
    pub snippets: Vec<Snippet>,
    /// What each declared language gives the editor besides a server.
    pub langs: Vec<Lang>,
    pub debuggers: Vec<Debugger>,
    /// `[[stack]]`: what project analysis also looks for.
    pub stacks: Vec<StackDecl>,
    /// The programs each plugin `requires`.
    pub requires: Vec<Owned<String>>,
    /// `languages.toml` texts, one per plugin, in merge order.
    pub languages: Vec<Owned<String>>,
    pub problems: Vec<Problem>,
}

#[derive(Serialize, Debug)]
pub struct Owned<T> {
    pub plugin: String,
    pub item: T,
}

#[derive(Serialize, Debug)]
pub struct Theme {
    /// `<plugin>/<theme>`.
    pub id: String,
    pub label: String,
    pub kind: String,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Serialize, Debug)]
pub struct Snippet {
    pub plugin: String,
    pub language: String,
    pub prefix: String,
    pub body: String,
    pub description: String,
}

#[derive(Serialize, Debug)]
pub struct Lang {
    pub id: String,
    pub extensions: Vec<String>,
    /// Name shown in the status bar.
    pub name: Option<String>,
    /// The editor's grammar to color with (`lua`…); the plugin's own `grammar` is named by `id`.
    pub highlight: Option<String>,
    /// Text of the plugin's `.sublime-syntax` grammar.
    pub grammar: Option<String>,
    /// Line comment token (Ctrl+/).
    pub comment: Option<String>,
    /// A built-in Tabler icon name, or the text of the plugin's own SVG (`icon_file`), before the file name.
    pub icon: Option<String>,
    pub icon_svg: Option<String>,
    pub tab_size: Option<usize>,
    pub hard_tabs: bool,
}

/// `[[debugger]]`: a debug adapter the plugin brings, for configurations of `type = kind` in `.absinthe/launch.toml`.
#[derive(Serialize, Debug, Clone)]
pub struct Debugger {
    pub plugin: String,
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
    /// Listens on a port (`{port}` in `args`) rather than on stdin / stdout.
    pub tcp: bool,
    /// The files whose breakpoints it takes (all, when empty).
    pub extensions: Vec<String>,
}

/// VS Code's format: `{ name: { prefix, body: string | string[], description } }`.
fn snippets(plugin: &str, language: &str, text: &str) -> Result<Vec<Snippet>, String> {
    let all: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).map_err(|e| e.to_string())?;
    all.into_iter()
        .map(|(name, s)| {
            let prefix = s["prefix"].as_str().ok_or_else(|| tr!("rs.plugins.contributions.snippet_without_prefix", name = name))?;
            let body = match &s["body"] {
                serde_json::Value::String(line) => line.clone(),
                serde_json::Value::Array(lines) => lines.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join("\n"),
                _ => return Err(tr!("rs.plugins.contributions.snippet_without_body", name = name)),
            };
            Ok(Snippet { plugin: plugin.into(), language: language.into(), prefix: prefix.into(), body, description: s["description"].as_str().unwrap_or(&name).into() })
        })
        .collect()
}

#[derive(Serialize, Debug)]
pub struct Problem {
    pub plugin: String,
    pub message: String,
}

static COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(#([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})|(rgb|rgba|hsl|hsla|oklch)\([0-9.,%/ +-]*(deg)?[0-9.,%/ +-]*\))$").expect("valid pattern")
});
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^--[a-z0-9-]+$").expect("valid pattern"));

/// CSS variables to colors, nothing else: no other CSS value reaches the page.
pub fn validate_theme(tokens: &serde_json::Value) -> Result<BTreeMap<String, String>, String> {
    let map = tokens.as_object().ok_or(tr!("rs.plugins.contributions.a_variable_color_object_is"))?;
    map.iter()
        .map(|(k, v)| {
            let v = v.as_str().unwrap_or_default();
            if TOKEN.is_match(k) && COLOR.is_match(v) { Ok((k.clone(), v.to_string())) } else { Err(tr!("rs.plugins.contributions.is_not_a_color", k = k, v = v)) }
        })
        .collect()
}

/// A file of the plugin, read only if it really is inside its folder (a link pointing out is refused).
fn read(dir: &Path, file: &str) -> Result<String, String> {
    let real = dir.join(file).canonicalize().map_err(|e| format!("{file} : {e}"))?;
    if !real.starts_with(dir.canonicalize().map_err(|e| e.to_string())?) {
        return Err(tr!("rs.plugins.contributions.leaves_the_plugin_folder", file = file));
    }
    std::fs::read_to_string(real).map_err(|e| format!("{file} : {e}"))
}

pub fn merge(active: &[(&Manifest, &Path)]) -> Merged {
    let mut out = Merged::default();
    let mut languages = BTreeSet::<String>::new();
    let mut seen_stacks = BTreeSet::<String>::new();
    for (m, dir) in active {
        let mut problem = |message: String| out.problems.push(Problem { plugin: m.id.clone(), message });
        let c = &m.contributes;
        out.requires.extend(m.requires.iter().map(|p| Owned { plugin: m.id.clone(), item: p.clone() }));
        for t in &c.themes {
            match read(dir, &t.tokens).and_then(|text| validate_theme(&serde_json::from_str(&text).map_err(|e| e.to_string())?)) {
                Ok(tokens) => out.themes.push(Theme { id: format!("{}/{}", m.id, t.id), label: t.label.clone(), kind: t.kind.clone(), tokens }),
                Err(e) => problem(tr!("rs.plugins.contributions.theme", a0 = t.id, e = e)),
            }
        }
        for s in &c.snippets {
            match read(dir, &s.path).and_then(|text| snippets(&m.id, &s.language, &text)) {
                Ok(found) => out.snippets.extend(found),
                Err(e) => problem(format!("{} : {e}", s.path)),
            }
        }
        if let Some(file) = &c.languages {
            match read(dir, file).and_then(|text| check_languages(m, &text, &mut languages)) {
                Ok((text, warnings)) => {
                    warnings.into_iter().for_each(&mut problem);
                    out.langs.extend(langs(&text, dir));
                    out.debuggers.extend(debuggers(&m.id, &text));
                    let (found, refused) = stacks(m, &text, &mut seen_stacks);
                    out.stacks.extend(found);
                    refused.into_iter().for_each(&mut problem);
                    out.languages.push(Owned { plugin: m.id.clone(), item: text });
                }
                Err(e) => problem(e),
            }
        }
        out.commands.extend(c.commands.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        out.keybindings.extend(c.keybindings.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        out.menus.extend(c.menus.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        out.panels.extend(c.panels.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        for panel in &c.panels {
            let svg = panel.icon.as_ref().filter(|i| i.ends_with(".svg")).and_then(|i| read(dir, i).ok()).filter(|t| safe_svg(t));
            out.panel_icons.extend(svg.map(|svg| (format!("{}/{}", m.id, panel.id), svg)));
        }
    }
    out
}

/// The ids of the language servers a `languages.toml` declares.
pub fn server_ids(text: &str) -> Vec<String> {
    let doc: toml::Table = toml::from_str(text).unwrap_or_default();
    doc.get("server").and_then(toml::Value::as_array).into_iter().flatten().filter_map(|s| s.get("id")?.as_str().map(str::to_string)).collect()
}

/// Whether a `languages.toml` text declares server `id` as running `command` with `args` and `env`.
pub fn declares_server(text: &str, id: &str, command: &str, args: &[String], env: &BTreeMap<String, String>) -> bool {
    let doc: toml::Table = toml::from_str(text).unwrap_or_default();
    let servers = doc.get("server").and_then(toml::Value::as_array).into_iter().flatten();
    servers.filter(|s| s.get("enabled").and_then(toml::Value::as_bool) != Some(false)).any(|s| {
        let of = |key: &str| s.get(key).and_then(toml::Value::as_str);
        let given = s.get("args").and_then(toml::Value::as_array).into_iter().flatten().map(|a| a.as_str().unwrap_or_default());
        let set: BTreeMap<&str, &str> = s.get("env").and_then(toml::Value::as_table).into_iter().flatten().map(|(k, v)| (k.as_str(), v.as_str().unwrap_or_default())).collect();
        of("id") == Some(id) && of("command") == Some(command) && given.eq(args.iter().map(String::as_str)) && set.into_iter().eq(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    })
}

/// An exact file name or `*.ext`: never a path.
fn is_pattern(p: &str) -> bool {
    let name = p.strip_prefix("*.").unwrap_or(p);
    !name.is_empty() && name != ".." && !name.contains(['/', '\\', ':', '*', '\0'])
}

/// The `[[stack]]` entries of a `languages.toml`, one by one: a bad entry, or a bad part of one, is left out and said.
fn stacks(m: &Manifest, text: &str, seen: &mut BTreeSet<String>) -> (Vec<StackDecl>, Vec<String>) {
    let doc: toml::Table = toml::from_str(text).unwrap_or_default();
    let (mut out, mut problems) = (Vec::new(), Vec::new());
    for entry in doc.get("stack").and_then(toml::Value::as_array).into_iter().flatten() {
        let named = entry.get("id").and_then(toml::Value::as_str).unwrap_or_default().to_string();
        let invalid = |error: &str| tr!("rs.plugins.contributions.stack_invalid", id = named, error = error).to_string();
        let mut stack: StackDecl = match entry.clone().try_into() {
            Ok(s) => s,
            Err(e) => {
                problems.push(invalid(e.message()));
                continue;
            }
        };
        if !is_name(&stack.id) {
            problems.push(invalid("id"));
            continue;
        }
        if !seen.insert(stack.id.clone()) {
            problems.push(tr!("rs.plugins.contributions.stack_already_provided", id = stack.id).to_string());
            continue;
        }
        // Whether the part named `what` is kept; says it when not.
        let mut keep = |ok: bool, what: &str| {
            if !ok {
                problems.push(invalid(what));
            }
            ok
        };
        if let Some(c) = &stack.color
            && !keep(COLOR.is_match(c), c)
        {
            stack.color = None;
        }
        stack.files.retain(|p| keep(is_pattern(p), p));
        stack.version.retain(|v| keep(is_pattern(&v.file) && !v.file.starts_with('*') && Regex::new(&v.regex).is_ok_and(|r| r.captures_len() > 1), &v.regex));
        for manager in &mut stack.package_manager {
            manager.files.retain(|p| keep(is_pattern(p), p));
            manager.lockfiles.retain(|p| keep(is_pattern(p) && !p.starts_with('*'), p));
        }
        stack.script.retain(|s| keep(is_pattern(&s.when), &s.when));
        stack.tool.retain(|t| keep(is_program(&t.program), &t.program));
        // A command runs a program: asked for and granted, like a plugin's own commands.
        let mut granted = |argv: &[String]| {
            let program = argv.first().map(String::as_str).unwrap_or_default();
            let ok = is_program(program) && m.permissions.allows_process(program);
            if !ok {
                problems.push(tr!("rs.plugins.contributions.stack_command_refused", command = program).to_string());
            }
            ok
        };
        stack.script.retain(|s| granted(&s.run));
        for tool in &mut stack.tool {
            tool.install.retain(|_, argv| granted(argv));
        }
        out.push(stack);
    }
    (out, problems)
}

fn langs(text: &str, dir: &Path) -> Vec<Lang> {
    let doc: toml::Table = toml::from_str(text).unwrap_or_default();
    let str_of = |l: &toml::Value, k: &str| l.get(k).and_then(toml::Value::as_str).map(str::to_string);
    let languages = doc.get("language").and_then(toml::Value::as_array).into_iter().flatten();
    languages
        .filter_map(|l| {
            let id = str_of(l, "id")?;
            let extensions = l.get("extensions").and_then(toml::Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
            // A grammar that cannot be read is skipped: the language then stays uncolored.
            let grammar = str_of(l, "grammar").and_then(|f| read(dir, &f).ok());
            let icon_svg = str_of(l, "icon_file").and_then(|f| read(dir, &f).ok()).filter(|t| safe_svg(t));
            let tab_size = l.get("tab_size").and_then(toml::Value::as_integer).map(|n| n.clamp(1, 16) as usize);
            let hard_tabs = l.get("hard_tabs").and_then(toml::Value::as_bool).unwrap_or(false);
            Some(Lang { icon: str_of(l, "icon"), icon_svg, tab_size, hard_tabs, highlight: str_of(l, "highlight"), name: str_of(l, "name"), comment: str_of(l, "comment"), grammar, id, extensions })
        })
        .collect()
}

/// An icon is a small, self-contained drawing of shapes and colours. Nothing that can make the renderer read a file or a
/// network path is accepted, and since a substring test can be dodged by writing the text another way, whatever
/// writes text another way is refused too: entities (`&#117;rl(`), CSS escapes and `style`, declarations (`<!`, `<?`),
/// links (`href`), `<image>`, scripts. `url()` may only point to an `#id` of the file itself.
// shortcut: a refusing filter, not a parser: a valid icon that uses `style` or entities is refused; upgrade to an XML allowlist if one is wanted.
pub(crate) fn safe_svg(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    let urls_local = t.match_indices("url(").all(|(i, _)| t[i + 4..].trim_start_matches(['\'', '"', ' ']).starts_with('#'));
    text.len() <= 64 * 1024 && urls_local && !["&", "\\", "<!", "<?", "<image", "feimage", "href", "<script", "foreignobject", "style", "@import"].iter().any(|bad| t.contains(bad))
        // Last: only what the filter accepted reaches a parser.
        && small_raster(text)
}

/// The IDE rasterizes an icon at its size: it starts with `<svg` (nothing sniffed as another image) and the renderer's
/// own parser measures it at 1024 px at most. No `<text>`: the renderer has fonts and this measure none, so a drawing
/// without a size would not be measured the same. The parser reaches no file.
fn small_raster(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let no_text = usvg::roxmltree::Document::parse(text).is_ok_and(|d| d.descendants().all(|n| n.tag_name().name() != "text"));
    // Nothing to resolve: not a data URL, not a path.
    let nothing = usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _| None), resolve_string: Box::new(|_, _| None) };
    let options = usvg::Options { image_href_resolver: nothing, ..Default::default() };
    text.starts_with("<svg") && no_text && usvg::Tree::from_str(text, &options).is_ok_and(|t| t.size().width() <= 1024.0 && t.size().height() <= 1024.0)
}

fn debuggers(plugin: &str, text: &str) -> Vec<Debugger> {
    let doc: toml::Table = toml::from_str(text).unwrap_or_default();
    let strings = |v: Option<&toml::Value>| v.and_then(toml::Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>();
    let list = doc.get("debugger").and_then(toml::Value::as_array).into_iter().flatten();
    list.filter_map(|d| {
        Some(Debugger {
            plugin: plugin.into(),
            kind: d.get("type")?.as_str()?.into(),
            command: d.get("command")?.as_str()?.into(),
            args: strings(d.get("args")),
            tcp: d.get("tcp").and_then(toml::Value::as_bool).unwrap_or(false),
            extensions: strings(d.get("extensions")).into_iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect(),
        })
    })
    .collect()
}

/// The command a server or a debugger on a tool gets (`tool = "<id>"`): the app finds the program at each launch.
const TOOL: &str = "tool:";

/// `tool:<plugin>/<tool>`.
pub fn tool_ref(command: &str) -> Option<(&str, &str)> {
    command.strip_prefix(TOOL)?.split_once('/')
}

/// A declared server is a program that runs: one whose command is not granted is left out, its languages stay. Returns
/// the text to use and the problems (not fatal).
fn check_languages(m: &Manifest, text: &str, seen: &mut BTreeSet<String>) -> Result<(String, Vec<String>), String> {
    let mut doc: toml::Table = toml::from_str(text).map_err(|e| format!("languages.toml : {}", e.message()))?;
    let mut problems = Vec::new();
    let mut rewritten = false;
    for key in ["server", "debugger"] {
        let Some(toml::Value::Array(list)) = doc.get_mut(key) else { continue };
        list.retain_mut(|server| {
            let command = server.get("command").and_then(toml::Value::as_str).unwrap_or_default().to_string();
            // `module` and `package` would run the IDE's own shipped programs: not for plugins.
            let shipped = server.get("module").is_some() || server.get("package").is_some();
            let tool = server.get("tool").and_then(toml::Value::as_str).map(str::to_string);
            let ok = !shipped
                && match &tool {
                    Some(id) => command.is_empty() && m.permissions.allows_tools() && m.tools.iter().any(|t| &t.id == id),
                    // Never written by hand: it would name another plugin's tool.
                    None => !command.starts_with(TOOL) && m.permissions.allows_process(&command),
                };
            if !ok {
                let named = tool.as_deref().unwrap_or(&command);
                problems.push(match &tool {
                    Some(_) => tr!("rs.plugins.contributions.server_refused_tool", tool = named).to_string(),
                    None => tr!("rs.plugins.contributions.server_refused_is_not_in", command = named).to_string(),
                });
            } else if let (Some(id), Some(table)) = (tool, server.as_table_mut()) {
                table.remove("tool");
                table.insert("command".into(), format!("{TOOL}{}/{id}", m.id).into());
                rewritten = true;
            }
            ok
        });
        if list.is_empty() {
            doc.remove(key);
        }
    }
    let text = if problems.is_empty() && !rewritten { text.to_string() } else { toml::to_string(&doc).map_err(|e| e.to_string())? };
    let entries = |key: &str| doc.get(key).and_then(toml::Value::as_array).cloned().unwrap_or_default();
    let ids = entries("language").into_iter().filter_map(|l| l.get("id")?.as_str().map(str::to_string));
    problems.extend(ids.filter(|id| !seen.insert(id.clone())).map(|id| tr!("rs.plugins.contributions.language_already_provided_by_another", id = id).to_string()));
    Ok((text, problems))
}
