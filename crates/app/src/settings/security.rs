//! « Sécurité » (`SecurityPanel.tsx`): the trusted folders. A project in one of them, or under one, runs its code;
//! any other opens in restricted mode.
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::section;
use crate::shell::Shell;
use crate::ui::dialog;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, Variant};

pub struct Security {
    shell: Arc<Shell>,
}

impl Security {
    pub fn new(shell: Arc<Shell>) -> Self {
        Self { shell }
    }

    fn change(&mut self, path: PathBuf, grant: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.shell.change_trust(&path, grant) {
            dialog::fail(format!("{} : {e}", self.shell.store.trust_file().display()), window, cx);
        }
        // The restricted-mode banners of the windows follow.
        cx.refresh_windows();
    }

    /// « Ajouter un dossier… »: the system's folder picker.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| this.change(path, true, window, cx)).ok();
        })
        .detach();
    }
}

impl Render for Security {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let list = self.shell.trusted_folders();
        let rows = list.iter().enumerate().map(|(n, p)| {
            let shown = p.display().to_string();
            let (path, copy) = (p.clone(), shown.clone());
            let view = cx.entity().downgrade();
            let removing = p.clone();
            let row = h_flex()
                .id(SharedString::from(format!("trusted-{n}")))
                .items_center()
                .gap_6()
                .py_2()
                .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                .child(div().min_w_0().flex_1().truncate().font_family("JetBrains Mono").text_size(px(12.)).line_height(px(16.)).child(shown))
                .child(button(SharedString::from(format!("trusted-remove-{n}")), absinthe_i18n::tr!("securityPanel.remove"), Variant::Secondary, true, cx).on_click(cx.listener(move |this, _, window, cx| this.change(removing.clone(), false, window, cx))));
            menu::context(row, move |_, _| {
                let (view, path, copy) = (view.clone(), path.clone(), copy.clone());
                vec![
                    Entry::item(absinthe_i18n::tr!("securityPanel.remove"), move |window, cx| {
                        view.update(cx, |this, cx| this.change(path.clone(), false, window, cx)).ok();
                    })
                    .icon(IconName::CircleMinus),
                    Entry::item(absinthe_i18n::tr!("securityPanel.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))).icon(IconName::Copy),
                ]
            })
        });
        v_flex()
            .child(section(absinthe_i18n::tr!("securityPanel.trusted_folders"), true, cx))
            .child(div().pb_2().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(absinthe_i18n::tr!("securityPanel.a_project_in_these_folders")))
            .child(
                v_flex()
                    .when(list.is_empty(), |s| s.child(div().py_3().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(absinthe_i18n::tr!("securityPanel.no_trusted_folder"))))
                    .children(rows),
            )
            .child(div().pt_3().child(h_flex().child(button("trusted-add", absinthe_i18n::tr!("securityPanel.add_a_folder"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.add(window, cx))))))
    }
}
