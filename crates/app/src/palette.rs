//! The palette: one field over the project's scripts, the
//! commands, the files and the recent projects, in tabs; `>` commands, `@` symbols, `#` agents, `:` a line. ↑ ↓ move,
//! Entrée runs, Tab (or a right click) opens the row's actions, Échap closes.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use absinthe_core::persist::RecentProject;
use absinthe_i18n::tr;
use absinthe_project::detect::{Script, ScriptSource};
use absinthe_search::files_index::{FilesIndex, Hit};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use absinthe_lsp::symbols::Symbol;

use crate::commands::{self, Ctx, Glyph};
use crate::style;
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, kbd, keys};

actions!(palette, [Up, Down, Run, Close, Actions]);

pub fn bind_keys(cx: &mut App) {
    // On the field itself: they win over its own (later bindings of the same depth do).
    for ctx in ["AbPalette > Input", "AbPalette"] {
        cx.bind_keys([
            KeyBinding::new("up", Up, Some(ctx)),
            KeyBinding::new("down", Down, Some(ctx)),
            KeyBinding::new("enter", Run, Some(ctx)),
            KeyBinding::new("escape", Close, Some(ctx)),
            KeyBinding::new("tab", Actions, Some(ctx)),
        ]);
    }
}

/// The palette's tabs (`TABS`).
const TABS: [&str; 7] = ["all", "files", "commands", "scripts", "symbols", "projects", "agents"];

fn tab_label(tab: &str) -> String {
    match tab {
        "all" => tr!("sources.all").into(),
        "files" => tr!("sources.files").into(),
        "commands" => tr!("sources.commands").into(),
        "scripts" => "Scripts".into(),
        "symbols" => tr!("sources.symbols").into(),
        "projects" => tr!("sources.projects").into(),
        _ => "Agents".into(),
    }
}

/// The tabs a shortcut opens: their tooltip says which (`TAB_KEYS`).
fn tab_keys(tab: &str) -> Option<&'static str> {
    match tab {
        "all" => Some("palette"),
        "files" => Some("quickOpen"),
        "commands" => Some("commands"),
        _ => None,
    }
}

/// `parseInput`: the tab shown, the query, the sources asked, the line of `:N`.
struct Parsed {
    tab: &'static str,
    query: String,
    sources: Vec<&'static str>,
    line: Option<Option<u32>>,
}

fn parse(input: &str, tab: &'static str) -> Parsed {
    let text = input.trim_start();
    if let Some(rest) = text.strip_prefix(':') {
        let digits = rest.trim();
        let line = (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse().ok()).flatten();
        return Parsed { tab, query: String::new(), sources: vec!["line"], line: Some(line) };
    }
    let prefixed = match text.chars().next() {
        Some('>') => Some("commands"),
        Some('@') => Some("symbols"),
        Some('#') => Some("agents"),
        _ => None,
    };
    let chosen = prefixed.unwrap_or(tab);
    let query = if prefixed.is_some() { &text[1..] } else { text }.trim().to_string();
    let sources = if chosen == "all" { vec!["scripts", "commands", "files", "projects"] } else { vec![chosen] };
    Parsed { tab: chosen, query, sources, line: None }
}

/// `limitOf`: a few of each source in « Tout », 50 in a tab of its own.
fn limit_of(source: &str, tab: &str) -> usize {
    if tab != "all" {
        50
    } else if source == "files" {
        5
    } else {
        3
    }
}

/// `fuzzyFilter` (nucleo's default configuration, words summed, smart case and accents): the items matching `query`,
/// best first, equal scores in their order; with their score and the matched letters (char indices).
fn fuzzy<T: Clone>(query: &str, items: &[T], text: impl Fn(&T) -> String) -> Vec<(T, u32, Vec<u32>)> {
    let pattern = Pattern::new(query, CaseMatching::Smart, Normalization::Smart, AtomKind::Fuzzy);
    if pattern.atoms.is_empty() {
        return items.iter().map(|i| (i.clone(), 0, Vec::new())).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    let mut out: Vec<_> = items
        .iter()
        .filter_map(|i| {
            let t = text(i);
            let score = pattern.score(Utf32Str::new(&t, &mut buf), &mut matcher)?;
            let mut at = Vec::new();
            pattern.indices(Utf32Str::new(&t, &mut buf), &mut matcher, &mut at);
            Some((i.clone(), score, at))
        })
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}

/// `minCommandScore`: each word found from a word's start, its letters mostly together.
fn min_command_score(query: &str) -> u32 {
    query.split(' ').filter(|w| !w.is_empty()).map(|w| 16 * w.chars().count() as u32 + 5 * (w.chars().count() as u32 + 1)).sum()
}

/// `rankScripts`: at an equal score, the project's own tasks before the package scripts, each source in turn.
fn rank_scripts(query: &str, items: &[Script]) -> Vec<Script> {
    let order = |s: &Script| match s.source {
        ScriptSource::Cargo => 1,
        ScriptSource::Tauri => 2,
        ScriptSource::Uv => 3,
        ScriptSource::PackageJson => 4,
        ScriptSource::Stack => 5,
    };
    let hits = fuzzy(query, items, |s| format!("{} {}", s.label, s.command));
    let mut turn: HashMap<(u32, u8), usize> = HashMap::new();
    let mut keyed: Vec<_> = hits
        .into_iter()
        .enumerate()
        .map(|(i, (s, score, _))| {
            let rank = order(&s);
            let n = turn.entry((score, rank)).or_default();
            *n += 1;
            (score, *n, rank, i, s)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
    keyed.into_iter().map(|k| k.4).collect()
}

/// `rankProjects`: by name, else by path with each word as typed.
fn rank_projects(query: &str, items: &[RecentProject]) -> Vec<RecentProject> {
    let by_name: Vec<_> = fuzzy(query, items, |p| p.name.clone()).into_iter().map(|h| h.0).collect();
    let words: Vec<String> = query.to_lowercase().split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
    let by_path = items.iter().filter(|p| !by_name.iter().any(|n| n.path == p.path) && words.iter().all(|w| p.path.to_lowercase().contains(w))).cloned();
    by_name.iter().cloned().chain(by_path).collect()
}

/// `splitCommand`: the tool and its verb, then its arguments (greyed).
fn split_command(command: &str) -> (String, String) {
    let words: Vec<&str> = command.split(' ').collect();
    let head = words.iter().take(2).copied().collect::<Vec<_>>().join(" ");
    (head.clone(), command[head.len().min(command.len())..].trim().to_string())
}

/// The file lists of the projects, walked in the background each time the palette opens; the last one meanwhile.
static INDEXES: Mutex<Option<HashMap<PathBuf, Arc<FilesIndex>>>> = Mutex::new(None);

fn index_of(root: &Path) -> Option<Arc<FilesIndex>> {
    INDEXES.lock().unwrap().as_ref()?.get(root).cloned()
}

type RunFn = Rc<dyn Fn(&mut Window, &mut App)>;
type ActionsFn = Rc<dyn Fn() -> Vec<Entry>>;

enum Lead {
    Glyph(Glyph),
    Play,
    Badge(&'static str, Hsla),
}

enum Detail {
    Text(String),
    Mono(String),
    Keys(String),
}

struct Row {
    lead: Lead,
    /// The label, its greyed tail, and the letters to highlight (byte ranges of the label).
    label: String,
    tail: Option<String>,
    marks: Vec<std::ops::Range<usize>>,
    detail: Option<Detail>,
    run: RunFn,
    actions: Option<ActionsFn>,
}

pub struct Palette {
    input: Entity<InputState>,
    tab: &'static str,
    active: usize,
    files: Option<(String, Vec<Hit>)>,
    recent: Vec<RecentProject>,
    workbench: WeakEntity<crate::workbench::Workbench>,
    root: PathBuf,
    project_name: String,
    shell: Arc<crate::shell::Shell>,
    ctx: Ctx,
    scripts: Vec<Script>,
    open_files: Vec<String>,
    scroll: ScrollHandle,
    querying: Option<Task<()>>,
    project: crate::shell::Project,
    shown: Option<PathBuf>,
    /// « @ »: the query asked, its symbols (ranked) and whether they are the active file's (the project gave none).
    symbols: Option<(String, Vec<Symbol>, bool)>,
    asking: Option<Task<()>>,
    _input: Subscription,
}

pub struct Opening {
    pub workbench: WeakEntity<crate::workbench::Workbench>,
    pub project: crate::shell::Project,
    /// The file in view, its editor focused or not (the active file's symbols).
    pub shown: Option<PathBuf>,
    pub root: PathBuf,
    pub project_name: String,
    pub shell: Arc<crate::shell::Shell>,
    pub ctx: Ctx,
    pub scripts: Vec<Script>,
    pub open_files: Vec<PathBuf>,
    pub tab: &'static str,
    pub text: &'static str,
}

impl EventEmitter<DismissEvent> for Palette {}

impl Palette {
    pub fn new(o: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("palette.search_or_run_a_command")).default_value(o.text));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe(&input, |this: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.active = 0;
                this.query_files(cx);
                this.query_symbols(cx);
                cx.notify();
            }
        });
        let rel = |p: &PathBuf| p.strip_prefix(&o.root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let mut open_files: Vec<String> = o.open_files.iter().map(rel).collect();
        open_files.dedup();
        let recent = o.shell.store.load_recent();
        // Shown: the file list is walked meanwhile (`palette_files` with nothing to match).
        let root = o.root.clone();
        let shell = o.shell.clone();
        cx.spawn(async move |this, cx| {
            let walking = root.clone();
            // A remote project's list is read from its host (`find` there), not walked here.
            let index = match absinthe_core::host::split_virtual(&root) {
                Some((alias, posix)) => {
                    let listing = shell.spawn(async move {
                        let conn = absinthe_remote::host::connection(&alias)?;
                        absinthe_remote::search::files(&conn, &posix).await.ok()
                    });
                    let Some(list) = listing.await.flatten() else { return };
                    Arc::new(FilesIndex::from_list(&walking, list))
                }
                None => cx.background_executor().spawn(async move { Arc::new(FilesIndex::build(&walking)) }).await,
            };
            INDEXES.lock().unwrap().get_or_insert_with(HashMap::new).insert(root, index);
            this.update(cx, |this, cx| this.query_files(cx)).ok();
        })
        .detach();
        let mut this = Self {
            input,
            tab: o.tab,
            active: 0,
            files: None,
            recent,
            workbench: o.workbench,
            root: o.root,
            project_name: o.project_name,
            shell: o.shell,
            ctx: o.ctx,
            scripts: o.scripts,
            open_files,
            scroll: ScrollHandle::new(),
            querying: None,
            project: o.project,
            shown: o.shown,
            symbols: None,
            asking: None,
            _input: sub,
        };
        this.query_files(cx);
        this.query_symbols(cx);
        this
    }

    fn parsed(&self, cx: &App) -> Parsed {
        parse(&self.input.read(cx).value(), self.tab)
    }

    /// Files: matched at each keystroke in the background; an answer to an older query is dropped.
    fn query_files(&mut self, cx: &mut Context<Self>) {
        let parsed = self.parsed(cx);
        if !parsed.sources.contains(&"files") || parsed.query.is_empty() {
            return;
        }
        let Some(index) = index_of(&self.root) else { return };
        let (query, limit) = (parsed.query.clone(), limit_of("files", parsed.tab));
        self.querying = Some(cx.spawn(async move |this, cx| {
            let q = query.clone();
            let hits = cx.background_executor().spawn(async move { index.query(&q, limit) }).await;
            this.update(cx, |this, cx| {
                this.files = Some((query, hits));
                cx.notify();
            })
            .ok();
        }));
    }

    /// Symbols (`@`): the project's (`workspace/symbol`), else the active file's; asked once typing pauses, an older
    /// answer dropped.
    fn query_symbols(&mut self, cx: &mut Context<Self>) {
        let parsed = self.parsed(cx);
        if !parsed.sources.contains(&"symbols") {
            return;
        }
        let (query, project, file) = (parsed.query.clone(), self.project.clone(), self.shown.clone());
        self.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            let list = if query.is_empty() { Vec::new() } else { project.workspace_symbols(query.clone()).await };
            let (list, local) = match file {
                Some(file) if list.is_empty() => (project.document_symbols(&file).await, true),
                _ => (list, false),
            };
            // The servers' lists merged, ranked like the rest of the palette (a server's own order means nothing to another's).
            let ranked = fuzzy(&query, &list, |s| s.name.clone()).into_iter().map(|(s, ..)| s).collect();
            this.update(cx, |this, cx| {
                this.symbols = Some((query, ranked, local));
                cx.notify();
            })
            .ok();
        }));
    }

    /// A symbol's row: its kind's icon, its name and container, its file and line; a click opens it there.
    fn symbol_row(&self, s: &Symbol) -> Row {
        let icon = match s.kind {
            5 | 10 | 11 | 23 | 26 => IconName::Box,
            6 | 9 | 12 => IconName::Braces,
            _ => IconName::Variable,
        };
        let (line, character) = (s.range.pointer("/start/line").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32, s.range.pointer("/start/character").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32);
        let rel = s.path.strip_prefix(&self.root).unwrap_or(&s.path).to_string_lossy().replace('\\', "/");
        let path = s.path.clone();
        Row {
            lead: Lead::Glyph(Glyph::Lucide(icon)),
            label: s.name.clone(),
            tail: s.container.clone(),
            marks: Vec::new(),
            detail: Some(Detail::Mono(format!("{rel}:{}", line + 1))),
            run: self.closing(move |w, window, cx| w.open(path.clone(), Some((line, character)), window, cx)),
            actions: None,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// Closes the palette, then runs `then` (`close` of `Env`).
    fn closing(&self, then: impl Fn(&mut crate::workbench::Workbench, &mut Window, &mut Context<crate::workbench::Workbench>) + 'static) -> RunFn {
        let wb = self.workbench.clone();
        Rc::new(move |window, cx| {
            wb.update(cx, |w, cx| {
                w.close_palette(window, cx);
                then(w, window, cx);
            })
            .ok();
        })
    }

    fn rows(&self, cx: &App) -> Vec<(String, Vec<Row>)> {
        let t = style::tokens(cx);
        let theme = cx.theme();
        let parsed = self.parsed(cx);
        let q = parsed.query.as_str();
        let limit = |s: &str| limit_of(s, parsed.tab);
        let mut out: Vec<(String, Vec<Row>)> = Vec::new();
        let mut push = |title: String, rows: Vec<Row>| {
            if !rows.is_empty() {
                out.push((title, rows));
            }
        };
        if parsed.sources.contains(&"scripts") {
            let rows = rank_scripts(q, &self.scripts)
                .into_iter()
                .take(limit("scripts"))
                .map(|s| {
                    let (head, args) = split_command(&s.command);
                    let tool = match s.source {
                        ScriptSource::Cargo => "Cargo".to_string(),
                        ScriptSource::Tauri => "Tauri".to_string(),
                        ScriptSource::Uv => "uv".to_string(),
                        ScriptSource::PackageJson => "npm".to_string(),
                        ScriptSource::Stack => s.id.split(':').nth(1).unwrap_or_default().to_string(),
                    };
                    let detail = [tool, s.cwd.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
                    let command = s.command.clone();
                    let copy = command.clone();
                    let id = s.id.clone();
                    let run = self.closing(move |w, window, cx| w.run_task(Some(id.clone()), window, cx));
                    let copy_run = self.closing(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())));
                    let run2 = run.clone();
                    Row {
                        lead: Lead::Play,
                        label: head,
                        tail: (!args.is_empty()).then_some(args),
                        marks: Vec::new(),
                        detail: Some(Detail::Text(detail)),
                        run,
                        actions: Some(Rc::new(move || {
                            let (r, c) = (run2.clone(), copy_run.clone());
                            vec![
                                Entry::item(tr!("items.run"), move |w, cx| r(w, cx)).icon(IconName::Play).shortcut(tr!("keys.enter")),
                                Entry::item(tr!("items.debug_no_linked_configuration"), |_, _| {}).svg("brand/bug.svg").disabled(true),
                                Entry::item(tr!("items.open_a_terminal_in_its"), |w, cx| w.dispatch_action(Box::new(crate::workbench::NewTerminal), cx)).icon(IconName::SquareTerminal),
                                Entry::Separator,
                                Entry::item(tr!("items.copy_command"), move |w, cx| c(w, cx)).icon(IconName::Copy),
                            ]
                        })),
                    }
                })
                .collect();
            push(tr!("palette.scripts_and_tasks").into(), rows);
        }
        if parsed.sources.contains(&"commands") {
            let list = commands::registered(&self.ctx);
            let min = min_command_score(q);
            let ranked = fuzzy(q, &(0..list.len()).collect::<Vec<_>>(), |i| format!("{} {}", list[*i].title, list[*i].category));
            let rows = ranked
                .into_iter()
                .filter(|h| h.1 >= min)
                .take(limit("commands"))
                .map(|(i, _, _)| {
                    let c = &list[i];
                    let act = c.act;
                    let run = self.closing(move |w, window, cx| w.run_act(act, window, cx));
                    let keys_label = c.shortcut.map(crate::keymap::label).filter(|k| !k.is_empty());
                    let r = run.clone();
                    let shortcut = keys_label.clone().unwrap_or_else(|| tr!("keys.enter").to_string());
                    Row {
                        lead: Lead::Glyph(c.icon),
                        label: c.title.clone(),
                        tail: None,
                        marks: Vec::new(),
                        detail: Some(keys_label.map(Detail::Keys).unwrap_or_else(|| Detail::Text(c.category.clone()))),
                        run,
                        actions: Some(Rc::new(move || {
                            let r = r.clone();
                            vec![Entry::item(tr!("items.run"), move |w, cx| r(w, cx)).icon(IconName::Play).shortcut(shortcut.clone())]
                        })),
                    }
                })
                .collect();
            push(tr!("palette.commands").into(), rows);
        }
        if parsed.sources.contains(&"symbols")
            && let Some((_, list, local)) = &self.symbols
        {
            let rows = list.iter().take(limit("symbols")).map(|s| self.symbol_row(s)).collect();
            push(if *local { tr!("palette.file_symbols") } else { tr!("palette.symbols") }.into(), rows);
        }
        if parsed.sources.contains(&"files") {
            let (title, hits): (String, Vec<Hit>) = if q.is_empty() {
                (tr!("palette.open_files").into(), self.open_files.iter().take(limit("files")).map(|p| Hit { path: p.clone(), score: 0, positions: Vec::new() }).collect())
            } else {
                let stale = self.files.as_ref().is_some_and(|(fq, _)| fq != q);
                let hits = self.files.as_ref().map(|f| f.1.clone()).unwrap_or_default();
                (tr!("palette.files").into(), if stale { hits.into_iter().map(|h| Hit { positions: Vec::new(), ..h }).collect() } else { hits })
            };
            let rows = hits.into_iter().map(|h| self.file_row(h, &t, theme.muted_foreground, theme.primary)).collect();
            push(title, rows);
        }
        if parsed.sources.contains(&"projects") && (!q.is_empty() || parsed.tab == "projects") {
            let here = absinthe_core::host::ProjectUri::from_path(&self.root).to_string();
            let others: Vec<_> = self.recent.iter().filter(|r| r.path != here).cloned().collect();
            let rows = rank_projects(q, &others)
                .into_iter()
                .take(limit("projects"))
                .map(|r| {
                    let (shell, path, text) = (self.shell.clone(), r.path.clone(), r.path.clone());
                    let run = self.closing(move |_, window, cx| crate::windows::open_recent(&shell, path.clone(), Some(window.window_handle()), window, cx));
                    let (shell2, path2) = (self.shell.clone(), r.path.clone());
                    let other = self.closing(move |_, window, cx| crate::windows::open_recent(&shell2, path2.clone(), None, window, cx));
                    let copy = self.closing(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())));
                    let r2 = run.clone();
                    Row {
                        lead: Lead::Glyph(Glyph::Lucide(IconName::FolderOpen)),
                        label: r.name.clone(),
                        tail: None,
                        marks: Vec::new(),
                        detail: Some(Detail::Mono(r.path.clone())),
                        run,
                        actions: Some(Rc::new(move || {
                            let (a, b, c) = (r2.clone(), other.clone(), copy.clone());
                            vec![
                                Entry::item(tr!("items.open_2"), move |w, cx| a(w, cx)).icon(IconName::FolderOpen).shortcut(tr!("keys.enter")),
                                Entry::item(tr!("items.open_in_a_new_window"), move |w, cx| b(w, cx)).icon(IconName::AppWindow),
                                Entry::Separator,
                                Entry::item(tr!("items.copy_path"), move |w, cx| c(w, cx)).icon(IconName::Copy),
                            ]
                        })),
                    }
                })
                .collect();
            push(tr!("palette.recent_projects").into(), rows);
        }
        if parsed.sources.contains(&"line") {
            // shortcut: the editor reports no line count yet, so `:N` goes to N as typed (clamped by the editor).
            let line = parsed.line.flatten();
            let label = match (self.ctx.editor, line) {
                (false, _) => tr!("items.no_active_editor").to_string(),
                (true, Some(n)) => tr!("items.go_to_line", line = n),
                (true, None) => tr!("items.type_a_line_number_1", lines = "…"),
            };
            let run = match line {
                Some(n) if self.ctx.editor => self.closing(move |w, window, cx| w.go_to_line(n, window, cx)),
                _ => Rc::new(|_: &mut Window, _: &mut App| {}),
            };
            let detail = self.ctx.file.as_ref().map(|f| Detail::Mono(f.strip_prefix(&self.root).unwrap_or(f).to_string_lossy().replace('\\', "/")));
            push(tr!("palette.line").into(), vec![Row { lead: Lead::Glyph(Glyph::Lucide(IconName::CornerDownRight)), label, tail: None, marks: Vec::new(), detail, run, actions: None }]);
        }
        out
    }

    fn file_row(&self, h: Hit, t: &style::Tokens, muted: Hsla, accent: Hsla) -> Row {
        let cut = h.path.rfind('/').map_or(0, |i| i + 1);
        let name = h.path[cut..].to_string();
        let dir = h.path[..cut.saturating_sub(1)].to_string();
        // The UTF-16 offsets of the name's matched letters, as byte ranges of `name`.
        let mut marks = Vec::new();
        let mut utf16 = cut as u32;
        if h.path.is_ascii() {
            for p in &h.positions {
                if (*p as usize) >= cut {
                    let b = *p as usize - cut;
                    marks.push(b..b + 1);
                }
            }
        } else {
            utf16 = h.path[..cut].encode_utf16().count() as u32;
            let mut at = utf16;
            for (b, c) in name.char_indices() {
                if h.positions.contains(&at) {
                    marks.push(b..b + c.len_utf8());
                }
                at += c.len_utf16() as u32;
            }
        }
        let _ = utf16;
        let badge = style::file_type(&name, t, muted, accent).unwrap_or(("icons/file.svg", muted));
        let path = self.root.join(&h.path);
        let (p1, p2, p3) = (path.clone(), path.clone(), path.display().to_string());
        let rel = h.path.clone();
        let run = self.closing(move |w, window, cx| w.open_path(p1.clone(), window, cx));
        let reveal = {
            let p = path.clone();
            self.closing(move |w, window, cx| w.reveal_file(p.clone(), window, cx))
        };
        let beside = self.closing(move |w, window, cx| w.open_beside(p2.clone(), window, cx));
        let copy = self.closing(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(p3.clone())));
        let copy_rel = self.closing(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(rel.clone())));
        let r = run.clone();
        let compare = self.ctx.file.clone().filter(|f| *f != path).map(|active| {
            let right = path.clone();
            self.closing(move |w, window, cx| {
                use crate::workbench::diff_panel::DiffSide;
                w.open_diff(DiffSide::Worktree { path: active.clone() }, DiffSide::Worktree { path: right.clone() }, window, cx)
            })
        });
        Row {
            lead: Lead::Badge(badge.0, badge.1),
            label: name,
            tail: None,
            marks,
            detail: Some(Detail::Mono(dir)),
            run,
            actions: Some(Rc::new(move || {
                let (a, b, c, d, e) = (r.clone(), beside.clone(), reveal.clone(), copy.clone(), copy_rel.clone());
                let mut items = vec![
                    Entry::item(tr!("items.open"), move |w, cx| a(w, cx)).icon(IconName::FileText).shortcut(tr!("keys.enter")),
                    Entry::item(tr!("items.open_to_the_side"), move |w, cx| b(w, cx)).icon(IconName::Columns2),
                    Entry::item(tr!("items.reveal_in_the_ide_explorer"), move |w, cx| c(w, cx)).icon(IconName::ListTree),
                ];
                if let Some(f) = compare.clone() {
                    items.push(Entry::item(tr!("items.compare_with_the_active_file"), move |w, cx| f(w, cx)).icon(IconName::GitCompareArrows));
                }
                items.extend([
                    Entry::Separator,
                    Entry::item(tr!("items.copy_path"), move |w, cx| d(w, cx)).icon(IconName::Copy),
                    Entry::item(tr!("items.copy_relative_path"), move |w, cx| e(w, cx)).icon(IconName::Copy),
                ]);
                items
            })),
        }
    }

    fn flat_len(&self, cx: &App) -> usize {
        self.rows(cx).iter().map(|g| g.1.len()).sum()
    }

    fn step(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.flat_len(cx);
        if n == 0 {
            return;
        }
        let current = self.active.min(n - 1) as isize;
        self.active = ((current + d + n as isize) % n as isize) as usize;
        self.scroll.scroll_to_item(self.active);
        cx.notify();
    }

    fn run_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let n: usize = rows.iter().map(|g| g.1.len()).sum();
        if let Some(row) = rows.into_iter().flat_map(|g| g.1).nth(self.active.min(n.saturating_sub(1))) {
            (row.run)(window, cx);
        }
    }

    /// The row's actions, under its right part (or at the pointer).
    fn open_actions(&mut self, i: usize, at: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows(cx).into_iter().flat_map(|g| g.1).nth(i) else { return };
        let Some(actions) = row.actions else { return };
        let at = at.unwrap_or_else(|| {
            let b = self.scroll.bounds_for_item(i).unwrap_or_default();
            point(b.right() - px(160.), b.bottom())
        });
        menu::show(actions(), at, false, window, cx);
    }

    fn choose_tab(&mut self, tab: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.active = 0;
        // A prefix chose another tab: the tab clicked wins.
        let text = self.input.read(cx).value().to_string();
        let trimmed = text.trim_start();
        if trimmed.starts_with(['>', '@', ':']) {
            let rest = trimmed[1..].to_string();
            self.input.update(cx, |i, cx| i.set_value(rest, window, cx));
        }
        self.input.update(cx, |i, cx| i.focus(window, cx));
        self.query_files(cx);
        self.query_symbols(cx);
        cx.notify();
    }
}

fn glyph(g: Glyph, color: Hsla) -> AnyElement {
    match g {
        Glyph::Lucide(i) => icon(i, 16.).flex_shrink_0().text_color(color).into_any_element(),
        Glyph::Svg(p) => svg().path(p).size_4().flex_shrink_0().text_color(color).into_any_element(),
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let parsed = self.parsed(cx);
        let groups = self.rows(cx);
        let n: usize = groups.iter().map(|g| g.1.len()).sum();
        let current = self.active.min(n.saturating_sub(1));
        let empty = if !parsed.query.is_empty() {
            tr!("palette.no_result")
        } else if parsed.sources.contains(&"symbols") {
            tr!("palette.type_a_symbol_name")
        } else if parsed.sources.contains(&"projects") && parsed.tab == "projects" {
            tr!("palette.no_recent_project")
        } else {
            tr!("palette.type_to_search")
        };
        let (accent, muted, fg, hover) = (theme.primary, theme.muted_foreground, theme.foreground, theme.list_hover);
        let mut index = 0usize;
        let list = groups.into_iter().map(|(title, rows)| {
            v_flex()
                .child(div().px(px(10.)).pb_1().pt(px(10.)).text_size(px(12.)).line_height(px(18.)).text_color(muted).child(title))
                .children(rows.into_iter().map(|row| {
                    let i = index;
                    index += 1;
                    let on = i == current;
                    let lead = match row.lead {
                        Lead::Glyph(g) => glyph(g, muted),
                        Lead::Play => svg().path("brand/play-outline.svg").size_4().flex_shrink_0().text_color(if on { accent } else { muted }).into_any_element(),
                        Lead::Badge(l, c) => style::badge(l, c, 16.).into_any_element(),
                    };
                    let label = if row.marks.is_empty() {
                        StyledText::new(row.label.clone()).into_any_element()
                    } else {
                        let style = HighlightStyle { color: Some(accent), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
                        StyledText::new(row.label.clone()).with_highlights(row.marks.iter().map(|r| (r.clone(), style))).into_any_element()
                    };
                    let detail = row.detail.map(|d| match d {
                        Detail::Text(s) => div().text_size(px(12.)).text_color(muted).child(s).into_any_element(),
                        Detail::Mono(s) => div().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(11.5)).text_color(muted).child(s).into_any_element(),
                        Detail::Keys(k) => keys(&k, cx).into_any_element(),
                    });
                    let run = row.run.clone();
                    h_flex()
                        .id(("palette-row", i))
                        .h(px(38.))
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(10.))
                        .whitespace_nowrap()
                        .rounded(px(6.))
                        .px(px(10.))
                        .text_color(fg)
                        .map(|s| if on { s.bg(t.accent_muted) } else { s.hover(move |s| s.bg(hover)) })
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.active != i {
                                this.active = i;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            this.active = i;
                            this.open_actions(i, Some(e.position), window, cx);
                        }))
                        .on_click(move |_, window, cx| run(window, cx))
                        .child(lead)
                        .child(h_flex().flex_1().min_w_0().overflow_hidden().child(div().min_w_0().truncate().child(label)).children(row.tail.map(|tail| div().flex_shrink_0().text_color(muted).child(format!("\u{a0}{tail}")))))
                        .children(detail.map(|d| h_flex().min_w_0().max_w(relative(0.55)).flex_shrink_0().justify_end().child(d)))
                        .when(on, |s| s.child(kbd("↵", cx)))
                }))
        });
        let tabs = TABS.iter().map(|&tab| {
            let chosen = parsed.tab == tab;
            let b = div()
                .id(SharedString::from(format!("palette-tab-{tab}")))
                .flex()
                .h(px(26.))
                .items_center()
                .rounded(px(8.))
                .px(px(10.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .map(|s| if chosen { s.bg(t.accent_muted).text_color(accent) } else { s.text_color(muted).hover(move |s| s.bg(hover).text_color(fg)) })
                .on_click(cx.listener(move |this, _, window, cx| this.choose_tab(tab, window, cx)))
                .child(tab_label(tab));
            match tab_keys(tab) {
                Some(k) => crate::ui::Tipped::tip(b, crate::ui::Side::Bottom, tab_label(tab), Some(crate::keymap::label(k))),
                None => b,
            }
        });
        let hint = |k: &str| div().font_family("JetBrains Mono").text_color(fg).child(k.to_string());
        v_flex()
            .id("palette")
            .key_context("AbPalette")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Run, window, cx| this.run_current(window, cx)))
            .on_action(cx.listener(|this, _: &Close, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &Actions, window, cx| {
                let i = this.active;
                this.open_actions(i, None, window, cx)
            }))
            .w_full()
            .max_w(px(680.))
            .overflow_hidden()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(t.shadow_float())
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(theme.border)
                    .pl_4()
                    .pr(px(14.))
                    .child(icon(IconName::Search, 16.).flex_shrink_0().text_color(muted))
                    .child(div().h(px(52.)).flex().items_center().flex_1().min_w_0().text_size(px(16.)).child(Input::new(&self.input).appearance(false).px_0().text_size(px(16.))))
                    .child(
                        div()
                            .flex()
                            .h(px(22.))
                            .flex_shrink_0()
                            .items_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(t.surface_raised)
                            .px_2()
                            .text_size(px(11.))
                            .text_color(muted)
                            .child(self.project_name.clone()),
                    )
                    .child(kbd("Esc", cx)),
            )
            .child(h_flex().gap_1().border_b_1().border_color(theme.border).px(px(10.)).py_2().children(tabs))
            .child(
                v_flex()
                    .id("palette-list")
                    .track_scroll(&self.scroll)
                    .max_h(window.viewport_size().height - px(280.))
                    .overflow_y_scroll()
                    .pb(px(6.))
                    .px(px(6.))
                    .pt_1()
                    .text_size(px(13.5))
                    .when(n == 0, |s| s.child(div().px(px(10.)).py_6().text_center().text_size(px(12.)).text_color(muted).child(empty)))
                    .children(list),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(14.))
                    .border_t_1()
                    .border_color(theme.border)
                    .px_4()
                    .py(px(10.))
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(h_flex().items_center().gap(px(5.)).child(kbd("↑", cx)).child(kbd("↓", cx)).child(tr!("palette.navigate")))
                    .child(h_flex().items_center().gap(px(5.)).child(kbd("↵", cx)).child(tr!("palette.run")))
                    .child(h_flex().items_center().gap(px(5.)).child(kbd("Tab", cx)).child("actions"))
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .child(hint(">"))
                            .child(tr!("palette.commands_2"))
                            .child(hint("@"))
                            .child(tr!("palette.symbols_2"))
                            .child(hint("#"))
                            .child("agents ·")
                            .child(hint(":"))
                            .child(tr!("palette.line_2")),
                    ),
            )
    }
}

/// The palette above the window: a 62 % black backdrop (a click on it closes), the palette 92 px from the top.
pub fn overlay(palette: &Option<Entity<Palette>>) -> Option<impl IntoElement + use<>> {
    let palette = palette.clone()?;
    let weak = palette.downgrade();
    Some(
        deferred(
            crate::ui::backdrop_in(
            div()
                .id("palette-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .justify_center()
                .items_start()
                .px_6()
                .pt(px(92.))
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    weak.update(cx, |p, cx| p.close(cx)).ok();
                })
                .child(palette),
            "palette-in",
            ),
        )
        .with_priority(5),
    )
}

#[cfg(test)]
mod tests {
    use super::{min_command_score, parse, split_command};

    #[test]
    fn prefixes_choose_the_tab() {
        let p = parse("> save", "all");
        assert_eq!((p.tab, p.query.as_str(), p.sources), ("commands", "save", vec!["commands"]));
        let p = parse(":12", "all");
        assert_eq!((p.sources, p.line), (vec!["line"], Some(Some(12))));
        assert_eq!(parse("abc", "all").sources, vec!["scripts", "commands", "files", "projects"]);
    }

    #[test]
    fn commands_need_word_starts() {
        assert_eq!(min_command_score("test"), 16 * 4 + 5 * 5);
        assert_eq!(split_command("cargo test -p absinthe-core"), ("cargo test".to_string(), "-p absinthe-core".to_string()));
    }
}
