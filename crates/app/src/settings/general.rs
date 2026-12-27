//! The pages « Général », « Éditeur », « Langages », « Git », « Terminal » and « Données », and the search over them.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_core::settings::{Settings, Theme};
use absinthe_core::settings_io::{self, Sources};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{current, matches, row, section, update, Tab};
use crate::shell::Shell;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::{button, checkbox, segment, segmented, switch, Variant};

/// Another page was picked among the search results.
pub struct Jump(pub Tab);

impl EventEmitter<Jump> for General {}

/// One setting: where it is, what it says, its control.
struct Item {
    tab: Tab,
    section: &'static str,
    label: String,
    hint: Option<String>,
    control: AnyElement,
}

fn item(tab: Tab, section: &'static str, label: impl Into<String>, hint: Option<String>, control: impl IntoElement) -> Item {
    Item { tab, section, label: label.into(), hint, control: control.into_any_element() }
}

const UI_SCALES: [f64; 7] = [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];

/// `FORMAT_LANGUAGES`: id, label; Prettier formats the web ones.
fn format_languages() -> [(&'static str, &'static str); 7] {
    [
        ("rust", "Rust"),
        ("typescript", absinthe_i18n::tr!("settings.typescript_and_javascript")),
        ("css", absinthe_i18n::tr!("settings.css_and_scss")),
        ("html", "HTML"),
        ("json", "JSON"),
        ("toml", "TOML"),
        ("slint", "Slint"),
    ]
}

/// `PARTS` of « Exporter et importer ».
fn parts() -> [(&'static str, &'static str); 7] {
    [
        ("settings", absinthe_i18n::tr!("importExport.settings")),
        ("keybindings", absinthe_i18n::tr!("importExport.shortcuts")),
        ("languages", absinthe_i18n::tr!("importExport.languages")),
        ("agents", "Agents"),
        ("mcp", absinthe_i18n::tr!("importExport.mcp_servers")),
        ("layouts", absinthe_i18n::tr!("importExport.project_layouts")),
        ("plugins", absinthe_i18n::tr!("importExport.plugin_list")),
    ]
}

/// A number as the language writes it (`toLocaleString`): « 0,75 » in French.
pub(crate) fn decimal(v: f64) -> String {
    let s = v.to_string();
    if absinthe_i18n::language() == "fr" { s.replace('.', ",") } else { s }
}

pub struct General {
    shell: Arc<Shell>,
    /// The page drawn, or what is searched and the other pages that answer.
    view: (Tab, String, Vec<Tab>),
    git_path: Entity<InputState>,
    /// « Mémoire des serveurs de langage », in MiB (0: no budget).
    memory: Entity<SliderState>,
    /// « Utilisé : … », once git was looked for.
    found: String,
    shells: Vec<absinthe_core::terminal::launch::ShellChoice>,
    legacy: Option<absinthe_core::migrate::Legacy>,
    /// What « Exporter et importer » says under its label.
    status: String,
    chosen: Vec<&'static str>,
    /// A file to import: what it holds, and the parts checked to take.
    incoming: Option<(PathBuf, settings_io::Preview, Vec<&'static str>)>,
    _subs: Vec<Subscription>,
}

impl General {
    pub fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = current(&shell, cx);
        let git_path = cx.new(|cx| {
            InputState::new(window, cx).placeholder(absinthe_i18n::tr!("settingsForm.git_from_the_path")).default_value(s.git_path.clone().unwrap_or_default())
        });
        let memory = cx.new(|_| SliderState::new().min(0.).max(16384.).step(512.).default_value(s.lsp_memory_mb as f32));
        let subs = vec![
            // Saved on release: each save reconfigures the servers.
            cx.subscribe_in(&memory, window, |this, _, ev: &SliderEvent, _, cx| match ev {
                SliderEvent::Change(_) => cx.notify(),
                SliderEvent::Release(v) => {
                    let mb = v.end() as u32;
                    this.set(|s| s.lsp_memory_mb = mb, cx);
                }
            }),
            cx.subscribe_in(&git_path, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.save_path(window, cx);
                }
            }),
        ];
        let legacy = absinthe_core::migrate::legacy(shell.store.data_dir());
        let mut this = Self {
            shell,
            view: (Tab::General, String::new(), Vec::new()),
            git_path,
            memory,
            found: "…".into(),
            shells: absinthe_core::terminal::launch::shells(),
            legacy,
            status: absinthe_i18n::tr!("importExport.what_is_checked_is_exported").into(),
            chosen: parts().iter().map(|(id, _)| *id).collect(),
            incoming: None,
            _subs: subs,
        };
        this.locate_git(cx);
        this
    }

    pub(super) fn set_view(&mut self, tab: Tab, query: String, others: Vec<Tab>, cx: &mut Context<Self>) {
        self.view = (tab, query, others);
        cx.notify();
    }

    fn set(&self, change: impl FnOnce(&mut Settings), cx: &mut App) {
        update(&self.shell, change, cx);
    }

    /// « Utilisé : git 2.45.1 (PATH) : C:\…\git.exe », or why there is none.
    fn locate_git(&mut self, cx: &mut Context<Self>) {
        let locating = self.shell.locate_git();
        cx.spawn(async move |this, cx| {
            let found = match locating.await {
                Some(Ok(g)) => {
                    let source = match g.source {
                        absinthe_git::locate::Source::User => absinthe_i18n::tr!("settingsForm.set_path"),
                        absinthe_git::locate::Source::System => "PATH",
                        absinthe_git::locate::Source::Module => absinthe_i18n::tr!("settingsForm.ide_s_mingit"),
                    };
                    let (a, b, c) = g.version;
                    format!("git {a}.{b}.{c} ({source}) : {}", g.program.display())
                }
                Some(Err(absinthe_git::locate::GitMissing::TooOld { version: (a, b, c), .. })) => absinthe_i18n::tr!("settingsForm.git_too_old", version = format!("{a}.{b}.{c}")),
                _ => absinthe_i18n::tr!("settingsForm.no_git_found").into(),
            };
            this.update(cx, |this, cx| {
                this.found = found;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_path(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let typed = self.git_path.read(cx).value().trim().to_string();
        let path = (!typed.is_empty()).then_some(typed);
        if path != current(&self.shell, cx).git_path {
            self.set(|s| s.git_path = path, cx);
            self.locate_git(cx);
        }
    }

    fn sources(&self) -> Sources {
        let data = self.shell.store.data_dir().to_path_buf();
        Sources { config: data.clone(), data }
    }

    /// « Exporter… »: the chosen parts to a file the user names.
    fn export(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let name = format!("absinthe-reglages-{}.json", jiff::Zoned::now().date());
        let asked = cx.prompt_for_new_path(&dir, Some(&name));
        let (sources, chosen) = (self.sources(), self.chosen.clone());
        let plugins: Vec<settings_io::PluginRef> = self.shell.plugin_store().list().into_iter().filter(|i| !i.dev).map(|i| settings_io::PluginRef { id: i.manifest.id, version: i.manifest.version.to_string(), origin: i.origin }).collect();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dest))) = asked.await else { return };
            let out = settings_io::export(&sources, env!("CARGO_PKG_VERSION"), &chosen, serde_json::to_string(&plugins).ok());
            let status = match std::fs::write(&dest, out.to_json()) {
                Err(e) => format!("{} : {e}", dest.display()),
                Ok(()) if out.skipped.is_empty() => absinthe_i18n::tr!("importExport.exported").into(),
                Ok(()) => absinthe_i18n::tr!("importExport.exported_without_a_secret_is", value = out.skipped.join(", ")),
            };
            this.update(cx, |this, cx| {
                this.status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// « Importer… »: a file chosen, then what it holds (the parts, the programs it would let the IDE run) shown before
    /// anything is taken.
    fn pick(&mut self, cx: &mut Context<Self>) {
        // shortcut: the system dialog has no « Réglages Absinthe (.json) » filter (GPUI's `PathPromptOptions` has none).
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let preview = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| settings_io::preview(&b).map_err(|e| e.to_string()));
            this.update(cx, |this, cx| {
                match preview {
                    Ok(p) => {
                        let chosen = parts().iter().map(|(id, _)| *id).filter(|id| p.parts.iter().any(|x| x == id)).collect();
                        this.incoming = Some((path, p, chosen));
                    }
                    Err(e) => this.status = e,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// « Prendre »: the checked parts written over the current ones after a confirmation; the plugins are only listed
    /// (installed by the user). The settings and shortcuts are read again.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, preview, chosen)) = self.incoming.clone() else { return };
        let names: Vec<&str> = parts().into_iter().filter(|(id, _)| chosen.contains(id) && *id != "plugins").map(|(_, l)| l).collect();
        let plugins = if chosen.contains(&"plugins") { preview.plugins.iter().map(|p| format!("{} {}", p.id, p.version)).collect::<Vec<_>>() } else { Vec::new() };
        let finish = move |this: &mut Self, imported: bool, cx: &mut Context<Self>| {
            let mut status = Vec::new();
            if imported {
                status.push(absinthe_i18n::tr!("importExport.imported_restart_absinthe_to_apply").to_string());
            }
            if !plugins.is_empty() {
                status.push(absinthe_i18n::tr!("importExport.plugins_to_install_yourself", value = plugins.join(", ")).to_string());
            }
            this.status = status.join(" ");
            this.incoming = None;
            cx.notify();
        };
        if names.is_empty() {
            finish(self, false, cx);
            return;
        }
        let answer = dialog::confirm(
            Confirm {
                title: absinthe_i18n::tr!("importExport.import_these_settings").into(),
                body: Some(absinthe_i18n::tr!("importExport.replaced", value = names.join(", "))),
                confirm_label: absinthe_i18n::tr!("importExport.import").into(),
                primary: true,
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(Answer::Yes) {
                return;
            }
            this.update(cx, |this, cx| {
                let applied = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| settings_io::apply(&this.sources(), &b, &chosen).map_err(|e| e.to_string()));
                match applied {
                    Err(e) => {
                        this.status = e;
                        cx.notify();
                    }
                    Ok(()) => {
                        // The windows hold the settings in memory: their next change would write the old ones back.
                        let loaded = this.shell.store.load_settings();
                        this.set(|s| *s = loaded, cx);
                        crate::keymap::reload(this.shell.store.data_dir(), cx);
                        finish(this, true, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// « Annuler l'import »: the files as they were before the last import.
    fn undo_import(&mut self, cx: &mut Context<Self>) {
        self.status = match settings_io::undo(&self.sources()) {
            Ok(()) => absinthe_i18n::tr!("importExport.import_undone_restart_absinthe").into(),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }

    /// « Supprimer » the old data folder, after a confirmation.
    fn delete_legacy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(legacy) = &self.legacy else { return };
        let mb = mb(legacy.bytes);
        let answer = dialog::confirm(
            Confirm {
                title: absinthe_i18n::tr!("settingsForm.delete_the_old_data_folder").into(),
                body: Some(absinthe_i18n::tr!("settingsForm.will_be_permanently_deleted_your", path = legacy.path.display(), mb = mb)),
                confirm_label: absinthe_i18n::tr!("settingsForm.delete").into(),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(Answer::Yes) {
                return;
            }
            this.update_in(cx, |this, window, cx| match absinthe_core::migrate::delete_legacy(this.shell.store.data_dir()) {
                Ok(()) => {
                    this.legacy = None;
                    cx.notify();
                }
                Err(e) => {
                    drop(dialog::confirm(
                        Confirm {
                            title: absinthe_i18n::tr!("settingsForm.cannot_delete").into(),
                            body: Some(e.to_string()),
                            confirm_label: absinthe_i18n::tr!("settingsForm.close").into(),
                            primary: true,
                            ..Default::default()
                        },
                        window,
                        cx,
                    ));
                }
            })
            .ok();
        })
        .detach();
    }
}

fn mb(bytes: u64) -> String {
    absinthe_i18n::tr!("settingsForm.mb", value = decimal((bytes as f64 / 1e6 * 10.).round() / 10.))
}

/// A `Switch` in the control column: the line box of an inline button (31 px), the switch at its top.
fn toggle(id: &'static str, on: bool, cx: &mut Context<General>, change: impl Fn(&mut Settings, bool) + 'static) -> Div {
    div().h(px(31.)).child(switch(id, on, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| change(s, !on), cx))))
}

/// A `TextField` (36 px, 8 px radius, accent border when focused), `width` px wide, with its `trailing` text.
fn text_field(input: &Entity<InputState>, width: f32, mono: bool, trailing: Option<&'static str>, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
    let muted = theme.muted_foreground;
    h_flex()
        .w(px(width))
        .h_9()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(if focused { theme.primary } else { theme.border })
        .when(!focused, |s| s.hover(move |s| s.border_color(muted)))
        .bg(style::tokens(cx).surface_raised)
        .px_3()
        .text_size(px(14.))
        .when(mono, |s| s.font_family("JetBrains Mono"))
        .child(div().flex_1().min_w_0().child(Input::new(input).appearance(false).px_0()))
        .children(trailing.map(|t| div().pl_3().mr(px(-4.)).text_color(muted).child(t)))
}

impl Render for General {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = current(&self.shell, cx);
        let theme = cx.theme().clone();

        // Apparence
        let languages = [("system", absinthe_i18n::tr!("settingsForm.system")), ("en", "English"), ("fr", "Français")];
        let language = segmented(cx).children(languages.into_iter().map(|(id, label)| {
            segment(SharedString::from(format!("lang-{id}")), label, s.language == id, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| s.language = id.into(), cx)))
        }));
        let themes = [(Theme::Dark, absinthe_i18n::tr!("settingsForm.dark")), (Theme::Light, absinthe_i18n::tr!("settingsForm.light")), (Theme::System, absinthe_i18n::tr!("settingsForm.system"))];
        let theme_choice = segmented(cx).children(themes.into_iter().map(|(t, label)| {
            segment(SharedString::from(format!("theme-{t:?}")), label, s.theme == t, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| s.theme = t, cx)))
        }));
        let nearest = UI_SCALES.into_iter().fold(1., |a, b| if (b - s.ui_scale).abs() < (a - s.ui_scale).abs() { b } else { a });
        let scale = segmented(cx).children(UI_SCALES.into_iter().map(|v| {
            segment(SharedString::from(format!("scale-{v}")), absinthe_i18n::tr!("rs.app.settings.percent", value = (v * 100.).round() as u32), v == nearest, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| s.ui_scale = v, cx)))
        }));

        // Données
        let chosen = self.chosen.clone();
        let part_boxes = h_flex().flex_wrap().gap_x_4().gap_y_2().children(parts().into_iter().map(|(id, label)| {
            let on = chosen.contains(&id);
            checkbox(SharedString::from(format!("part-{id}")), on, label, cx).on_click(cx.listener(move |this, _, _, cx| {
                if on {
                    this.chosen.retain(|c| *c != id);
                } else {
                    this.chosen.push(id);
                }
                cx.notify();
            }))
        }));
        let nothing = self.chosen.is_empty();
        let import_export = v_flex().gap_2().child(part_boxes).child(
            h_flex()
                .flex_wrap()
                .gap(px(6.))
                .child(button("export", absinthe_i18n::tr!("importExport.export"), Variant::Secondary, true, cx).when(nothing, |b| b.opacity(0.5)).when(!nothing, |b| b.on_click(cx.listener(|this, _, _, cx| this.export(cx)))))
                .child(button("import", absinthe_i18n::tr!("importExport.import_2"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, _, cx| this.pick(cx))))
                .child(button("undo-import", absinthe_i18n::tr!("importExport.undo_import"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, _, cx| this.undo_import(cx)))),
        )
        .children(self.incoming.as_ref().map(|(_, preview, chosen)| {
            let border = theme.border;
            let runs: Vec<String> = preview.runs.iter().filter(|r| chosen.iter().any(|c| *c == r.part)).map(|r| format!("{} : {}", r.part, r.what)).collect();
            let boxes = h_flex().flex_wrap().gap_x_3().gap_y_1().children(parts().into_iter().filter(|(id, _)| preview.parts.iter().any(|p| p == id)).map(|(id, label)| {
                let on = chosen.contains(&id);
                checkbox(SharedString::from(format!("in-{id}")), on, label, cx).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((_, _, chosen)) = &mut this.incoming {
                        if on { chosen.retain(|c| *c != id) } else { chosen.push(id) }
                    }
                    cx.notify();
                }))
            }));
            let none = chosen.is_empty();
            v_flex()
                .gap_2()
                .rounded(px(6.))
                .border_1()
                .border_color(border)
                .p_2()
                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(absinthe_i18n::tr!("importExport.file_contents_check_what_should")))
                .when(!runs.is_empty(), |s| {
                    s.child(
                        v_flex()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(border)
                            .p_2()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .child(absinthe_i18n::tr!("importExport.programs_the_ide_will_be"))
                            .child(v_flex().id("import-runs").mt_1().max_h(px(128.)).overflow_y_scroll().font_family("JetBrains Mono").children(runs)),
                    )
                })
                .child(boxes)
                .child(
                    h_flex()
                        .gap(px(6.))
                        .child(button("import-take", absinthe_i18n::tr!("importExport.take"), Variant::Primary, true, cx).when(none, |b| b.opacity(0.5)).when(!none, |b| b.on_click(cx.listener(|this, _, window, cx| this.take(window, cx)))))
                        .child(button("import-cancel", absinthe_i18n::tr!("importExport.cancel"), Variant::Ghost, true, cx).on_click(cx.listener(|this, _, _, cx| {
                            this.incoming = None;
                            cx.notify();
                        }))),
                )
        }));
        let levels = [("error", absinthe_i18n::tr!("settingsForm.errors")), ("warn", absinthe_i18n::tr!("settingsForm.warnings")), ("info", "Infos"), ("debug", absinthe_i18n::tr!("settingsForm.debug"))];
        let log = segmented(cx).children(levels.into_iter().map(|(id, label)| {
            segment(SharedString::from(format!("log-{id}")), label, s.log_level == id, cx).on_click(cx.listener(move |this, _, _, cx| {
                crate::logs::set_level(id);
                this.set(|s| s.log_level = id.into(), cx)
            }))
        }));
        let support = h_flex()
            .flex_wrap()
            .gap(px(6.))
            .child(button("logs-folder", absinthe_i18n::tr!("settingsForm.open_folder"), Variant::Secondary, true, cx).on_click(|_, _, cx| crate::logs::open_folder(cx)))
            .child(button("diagnostics", absinthe_i18n::tr!("settingsForm.diagnostic_bundle"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| super::diagnostics::open(this.shell.clone(), window, cx))));

        // « Mémoire des serveurs de langage »: the budget `shell::governor` holds; the value follows the drag.
        let budget = self.memory.read(cx).value().end();
        let shown = if budget < 1. { absinthe_i18n::tr!("rs.app.memory.no_ceiling").to_string() } else { absinthe_i18n::tr!("rs.app.memory.gb", value = decimal(f64::from(budget) / 1024.)) };
        let ceiling = h_flex().gap_3().items_center().child(div().w(px(220.)).child(Slider::new(&self.memory))).child(div().min_w(px(80.)).child(shown));
        let format = crate::keymap::label("format");
        let formats = h_flex().flex_wrap().max_w(px(440.)).gap_x_4().gap_y_2().children(format_languages().into_iter().map(|(id, label)| {
            let on = s.format_on_save.iter().any(|l| l == id);
            checkbox(SharedString::from(format!("fmt-{id}")), on, label, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.set(|s| if on { s.format_on_save.retain(|l| l != id) } else { s.format_on_save.push(id.into()) }, cx)
            }))
        }));
        // The usual delays, and the one set by hand in the file if it is another.
        let mut delays = vec![0u32, 5, 15, 30, 60];
        if !delays.contains(&s.git_fetch_minutes) {
            delays.push(s.git_fetch_minutes);
            delays.sort_unstable();
        }
        let fetch = segmented(cx).children(delays.into_iter().map(|m| {
            let label = if m == 0 { absinthe_i18n::tr!("rs.app.memory.never").to_string() } else { absinthe_i18n::tr!("rs.app.memory.minutes", count = m).to_string() };
            segment(SharedString::from(format!("fetch-{m}")), label, s.git_fetch_minutes == m, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| s.git_fetch_minutes = m, cx)))
        }));

        let fallback = self.shells.first().map(|x| x.path.clone()).unwrap_or_default();
        let shell_now = s.terminal_shell.clone().unwrap_or_else(|| fallback.clone());
        let background = segmented(cx).children([0u32, 5, 10, 30].map(|m| {
            let label = if m == 0 { absinthe_i18n::tr!("rs.app.memory.never").to_string() } else { absinthe_i18n::tr!("rs.app.memory.minutes", count = m).to_string() };
            segment(SharedString::from(format!("background-{m}")), label, s.lsp_background_minutes == m, cx).on_click(cx.listener(move |this, _, _, cx| this.set(|s| s.lsp_background_minutes = m, cx)))
        }));
        let shells = segmented(cx).children(self.shells.iter().enumerate().map(|(n, x)| {
            let (path, fallback) = (x.path.clone(), fallback.clone());
            segment(SharedString::from(format!("shell-{n}")), x.label.clone(), x.path == shell_now, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let chosen = (path != fallback).then(|| path.clone());
                    this.set(|s| s.terminal_shell = chosen, cx)
                }))
        }));
        let suggest = crate::keymap::label("terminalSuggest");

        let spoken = absinthe_i18n::tr!("rs.app.settings.language");
        let appearance = absinthe_i18n::tr!("settingsForm.appearance");
        let writing = absinthe_i18n::tr!("settingsForm.editor");
        let analysis = absinthe_i18n::tr!("rs.app.settings.analysis");
        let memory = absinthe_i18n::tr!("rs.app.settings.memory");
        let backup = absinthe_i18n::tr!("rs.app.settings.backup");
        let support_title = absinthe_i18n::tr!("rs.app.settings.support");
        let tr_string = |t: &str| Some(t.to_string());

        let mut items = vec![
            item(Tab::General, spoken, "Langue / Language", None, language),
            item(Tab::General, appearance, absinthe_i18n::tr!("settingsForm.theme"), tr_string(absinthe_i18n::tr!("settingsForm.system_follows_the_computer_s")), theme_choice),
        ];
        if cfg!(windows) {
            items.push(item(Tab::General, appearance, absinthe_i18n::tr!("settingsForm.interface_size"), tr_string(absinthe_i18n::tr!("settingsForm.enlarges_or_shrinks_the_whole")), scale));
        }
        items.extend([
            item(Tab::General, "Discord", absinthe_i18n::tr!("rs.app.discord.presence"), tr_string(absinthe_i18n::tr!("rs.app.discord.presence_hint")), toggle("discord-presence", s.discord_presence, cx, |s, v| s.discord_presence = v)),
            item(Tab::Editor, writing, absinthe_i18n::tr!("settingsForm.inlay_hints"), tr_string(absinthe_i18n::tr!("settingsForm.types_and_parameter_names_shown")), toggle("inlay-hints", s.inlay_hints, cx, |s, v| s.inlay_hints = v)),
            item(Tab::Editor, writing, absinthe_i18n::tr!("settingsForm.format_on_save"), Some(absinthe_i18n::tr!("rs.app.settings.format_hint", value = format)), formats),
            item(Tab::Languages, analysis, absinthe_i18n::tr!("settingsForm.check_with_clippy"), tr_string(absinthe_i18n::tr!("settingsForm.rust_analyzer_checks_rust_code")), toggle("clippy", s.clippy_check, cx, |s, v| s.clippy_check = v)),
            item(Tab::Languages, memory, absinthe_i18n::tr!("rs.app.memory.ceiling"), tr_string(absinthe_i18n::tr!("rs.app.memory.ceiling_hint")), ceiling),
            item(Tab::Languages, memory, absinthe_i18n::tr!("rs.app.memory.background"), tr_string(absinthe_i18n::tr!("rs.app.memory.background_hint")), background),
            item(Tab::Git, absinthe_i18n::tr!("rs.app.settings.sync"), absinthe_i18n::tr!("settingsForm.fetch_automatically"), tr_string(absinthe_i18n::tr!("settingsForm.git_fetch_every_n_minutes")), fetch),
            item(Tab::Git, absinthe_i18n::tr!("rs.app.settings.sync"), absinthe_i18n::tr!("rs.app.settings.force_push"), tr_string(absinthe_i18n::tr!("settingsForm.push_replaces_remote_commits_if")), toggle("force-with-lease", s.git_force_with_lease, cx, |s, v| s.git_force_with_lease = v)),
            item(Tab::Git, absinthe_i18n::tr!("rs.app.settings.program"), absinthe_i18n::tr!("settingsForm.git_path"), Some(absinthe_i18n::tr!("settingsForm.empty_the_git_on_the", found = self.found.clone())), text_field(&self.git_path, 288., true, None, window, cx)),
            item(Tab::Terminal, "Shell", absinthe_i18n::tr!("rs.app.settings.shell"), tr_string(absinthe_i18n::tr!("settingsForm.the_one_of_new_terminals")), shells),
            item(Tab::Terminal, absinthe_i18n::tr!("rs.app.settings.typing_help"), absinthe_i18n::tr!("settingsForm.shell_integration"), tr_string(absinthe_i18n::tr!("settingsForm.marks_the_prompt_the_input")), toggle("shell-integration", s.shell_integration, cx, |s, v| s.shell_integration = v)),
            item(Tab::Terminal, absinthe_i18n::tr!("rs.app.settings.typing_help"), absinthe_i18n::tr!("rs.app.settings.suggestions"), Some(absinthe_i18n::tr!("settingsForm.suggests_subcommands_options_project_scripts", value = suggest)), toggle("terminal-suggestions", s.terminal_suggestions, cx, |s, v| s.terminal_suggestions = v)),
            item(Tab::Data, backup, absinthe_i18n::tr!("importExport.export_and_import"), Some(self.status.clone()), import_export),
            item(Tab::Data, support_title, absinthe_i18n::tr!("settingsForm.log"), tr_string(absinthe_i18n::tr!("settingsForm.files_kept_on_this_machine")), support),
            item(Tab::Data, support_title, absinthe_i18n::tr!("rs.app.settings.log_level"), tr_string(absinthe_i18n::tr!("rs.app.settings.log_level_hint")), log),
        ]);
        if let Some(l) = &self.legacy {
            let old = absinthe_i18n::tr!("settingsForm.old_data");
            let delete = button("legacy-delete", absinthe_i18n::tr!("settingsForm.delete"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.delete_legacy(window, cx)));
            items.push(item(Tab::Data, old, absinthe_i18n::tr!("settingsForm.old_data_folder"), Some(absinthe_i18n::tr!("settingsForm.copied_to_the_current_folder", path = l.path.display(), mb = mb(l.bytes))), delete));
            if !l.failed.is_empty() {
                let why = l.failed.iter().take(5).map(|(p, why)| format!("{} : {why}", p.display())).collect::<Vec<_>>().join(" · ");
                items.push(item(Tab::Data, old, absinthe_i18n::tr!("settingsForm.file_s_not_copied", length = l.failed.len()), Some(why), div()));
            }
        }

        let (page, query, others) = self.view.clone();
        items.retain(|i| if query.is_empty() { i.tab == page } else { matches(&query, &[i.tab.label(), i.section, &i.label, i.hint.as_deref().unwrap_or_default()]) });
        let nothing_found = !query.is_empty() && items.is_empty() && others.is_empty();
        let mut under = None;
        let mut body = v_flex().text_color(theme.foreground);
        for (n, i) in items.into_iter().enumerate() {
            // A title when the section changes; in results, with the page it is on.
            let new = under != Some((i.tab, i.section));
            if new {
                under = Some((i.tab, i.section));
                let title = if query.is_empty() || i.tab.label() == i.section { i.section.to_string() } else { format!("{} · {}", i.tab.label(), i.section) };
                body = body.child(section(&title, n == 0, cx));
            }
            body = body.child(row(i.label, i.hint.map(Into::into), i.control, new, cx));
        }
        if !others.is_empty() {
            body = body.child(section(absinthe_i18n::tr!("rs.app.settings.other_pages"), under.is_none(), cx));
            for (n, tab) in others.into_iter().enumerate() {
                let open = button(SharedString::from(format!("jump-{tab:?}")), absinthe_i18n::tr!("rs.app.settings.open"), Variant::Secondary, true, cx).on_click(cx.listener(move |_, _, _, cx| cx.emit(Jump(tab))));
                body = body.child(row(tab.label(), None, open, n == 0, cx));
            }
        }
        body.when(nothing_found, |s| s.child(div().py_3().text_size(px(13.)).text_color(theme.muted_foreground).child(absinthe_i18n::tr!("rs.app.settings.nothing"))))
    }
}
