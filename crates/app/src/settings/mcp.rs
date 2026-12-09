//! « MCP » (`McpSettings.tsx`): the servers every agent session gets, the user's and the project's.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_agents::mcp::{McpServer, Transport, Value};
use absinthe_agents::repo_config::{self, ConfigTrust};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::agents::small;
use crate::shell::Shell;
use crate::style;
use crate::ui::{icon, segment, segmented};

pub struct Mcp {
    shell: Arc<Shell>,
    /// The project's folder: `None` on the home (the user's list only).
    root: Option<PathBuf>,
    project: bool,
    servers: Vec<McpServer>,
    /// The project's file exists and is not confirmed yet.
    unconfirmed: bool,
}

impl Mcp {
    pub fn new(shell: Arc<Shell>, root: Option<PathBuf>) -> Self {
        let mut this = Self { shell, root, project: false, servers: Vec::new(), unconfirmed: false };
        this.read();
        this
    }

    /// `mcp_list`: the file as saved (references, never values).
    fn read(&mut self) {
        let path = match (&self.root, self.project) {
            (Some(root), true) => root.join(".absinthe").join("mcp.toml"),
            // shortcut: the user's `mcp.toml` is read from the GPUI app's data folder (the Tauri app's `<config>`).
            _ => self.shell.store.data_dir().join("mcp.toml"),
        };
        self.servers = std::fs::read_to_string(&path).ok().and_then(|t| absinthe_agents::mcp::parse(&t).ok()).unwrap_or_default();
        self.unconfirmed = match (&self.root, self.project) {
            (Some(root), true) if path.is_file() => !matches!(repo_config::check(&self.shell.store, root), ConfigTrust::Trusted),
            _ => false,
        };
    }
}

impl Render for Mcp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let text = |s: &'static str| div().text_size(px(12.5)).line_height(px(18.75)).text_color(muted).child(s);
        // shortcut: « Importer depuis… », « Ajouter », edit and remove write the file and the credential store
        // (`mcp_set`, `mcp_import`); shown, inert, until the agents and their secrets are ported (step 3).
        let bar = h_flex()
            .items_center()
            .gap_2()
            .when(self.root.is_some(), |s| {
                let project = self.project;
                s.child(segmented(cx).children([(false, absinthe_i18n::tr!("mcpSettings.mine")), (true, absinthe_i18n::tr!("mcpSettings.this_project"))].map(|(p, label)| {
                    segment(SharedString::from(format!("mcp-scope-{p}")), label, p == project, cx).on_click(cx.listener(move |this, _, _, cx| {
                        this.project = p;
                        this.read();
                        cx.notify();
                    }))
                })))
            })
            .child(div().flex_1())
            .child(small("mcp-import", Some(icon(IconName::Download, 14.)), absinthe_i18n::tr!("mcpSettings.import_from"), cx))
            .child(small("mcp-add", Some(icon(IconName::Plus, 14.)), absinthe_i18n::tr!("mcpSettings.add"), cx));
        let rows = self.servers.iter().map(|s| {
            let (line, values) = match &s.transport {
                Transport::Http { url, headers } => (url.clone(), headers),
                Transport::Stdio { command, args, env } => (format!("{command} {}", args.join(" ")), env),
            };
            let secrets = values.values().filter(|v| matches!(v, Value::Secret { .. })).count();
            h_flex()
                .items_center()
                .gap_2()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .px_3()
                .py_2()
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::MEDIUM).child(s.name.clone()))
                        .child(div().truncate().font_family("JetBrains Mono").text_size(px(11.5)).line_height(px(17.25)).text_color(muted).child(line)),
                )
                .when(secrets > 0, |r| r.child(h_flex().items_center().gap_1().text_size(px(11.5)).text_color(muted).child(icon(IconName::KeyRound, 13.)).child(secrets.to_string())))
                .child(small(SharedString::from(format!("mcp-edit-{}", s.name)), Some(icon(IconName::Pencil, 14.)), "", cx))
                .child(small(SharedString::from(format!("mcp-remove-{}", s.name)), Some(Icon::empty().path("brand/trash-2.svg").size(px(14.))), "", cx))
        });
        v_flex()
            .gap_3()
            .child(text(absinthe_i18n::tr!("mcpSettings.the_mcp_servers_given_to")))
            .child(bar)
            .when(self.project && self.unconfirmed, |s| s.child(crate::ui::banner(absinthe_i18n::tr!("mcpSettings.this_repository_file_is_not"), cx)))
            .when(self.servers.is_empty(), |s| s.child(text(absinthe_i18n::tr!("mcpSettings.no_server"))))
            .children(rows)
    }
}
