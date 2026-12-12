//! Tabler Icons (MIT, `assets/tabler`): the app's icons, served in place of the kit's Lucide ones (`Assets`); the files'
//! icons are `style::file_type`.
include!(concat!(env!("OUT_DIR"), "/tabler.rs"));

/// The kit's Lucide icons whose Tabler icon has another name; the others keep theirs.
const RENAMED: &[(&str, &str)] = &[
    ("arrow-down-a-z", "sort-ascending-letters"),
    ("arrow-up-a-z", "sort-descending-letters"),
    ("arrow-down-to-dot", "arrow-down-to-arc"),
    ("arrow-down-to-line", "arrow-bar-to-down"),
    ("arrow-right-left", "arrows-left-right"),
    ("arrow-right-to-line", "arrow-bar-to-right"),
    ("arrow-up-from-dot", "arrow-up-from-arc"),
    ("book-open", "book"),
    ("case-sensitive", "letter-case"),
    ("check-check", "checks"),
    ("chevrons-down-up", "fold"),
    ("chevrons-up-down", "selector"),
    ("circle-alert", "alert-circle"),
    ("circle-dot-dashed", "circle-dashed"),
    ("circle-question-mark", "help-circle"),
    ("clipboard-paste", "clipboard"),
    ("close", "x"),
    // The Docker panel's (the only container drawn).
    ("container", "brand-docker"),
    ("delete", "backspace"),
    ("ellipsis", "dots"),
    ("film", "movie"),
    ("flask-conical", "flask"),
    ("folder-archive", "folder-down"),
    ("folder-clock", "clock"),
    ("folder-input", "folder-arrow-right"),
    ("git-branch-plus", "git-branch"),
    ("git-commit-horizontal", "git-commit"),
    ("git-compare-arrows", "git-compare"),
    ("git-graph", "git-fork"),
    ("git-pull-request-create", "git-pull-request"),
    ("github", "brand-github"),
    ("image", "photo"),
    ("info", "info-circle"),
    ("inspector", "zoom-code"),
    ("key-round", "key"),
    ("layers", "stack-2"),
    ("layout-panel-left", "layout-sidebar"),
    ("loader-circle", "loader-2"),
    ("log-in", "login"),
    ("maximize-2", "arrows-maximize"),
    ("message-square-code", "message-code"),
    ("mic", "microphone"),
    ("monitor", "device-desktop"),
    ("octagon-x", "octagon-off"),
    ("package-minus", "package-off"),
    ("package-open", "package"),
    ("package-plus", "package-import"),
    ("panel-bottom", "layout-bottombar"),
    ("panel-bottom-open", "layout-bottombar-expand"),
    ("panel-left", "layout-sidebar"),
    ("panel-left-close", "layout-sidebar-left-collapse"),
    ("panel-left-open", "layout-sidebar-left-expand"),
    ("panel-right", "layout-sidebar-right"),
    ("panel-right-close", "layout-sidebar-right-collapse"),
    ("panel-right-open", "layout-sidebar-right-expand"),
    ("pause", "player-pause"),
    ("pen-line", "pencil"),
    ("play", "player-play"),
    ("plug-zap", "plug-connected"),
    ("redo-2", "arrow-forward-up"),
    ("refresh-cw", "refresh"),
    ("rewind", "player-skip-back"),
    ("rotate-ccw", "rotate"),
    ("rotate-cw", "rotate-clockwise"),
    ("rows-2", "layout-rows"),
    ("save", "device-floppy"),
    ("scroll-text", "script"),
    ("shield-alert", "shield-exclamation"),
    ("square-arrow-out-up-right", "external-link"),
    ("square-terminal", "terminal-2"),
    ("star-fill", "filled-star"),
    ("table-2", "table"),
    ("text-align-start", "align-left"),
    ("text-cursor-input", "cursor-text"),
    ("text-quote", "quote"),
    ("triangle-alert", "alert-triangle"),
    ("undo-2", "arrow-back-up"),
    ("window-close", "x"),
    ("window-restore", "squares"),
    ("wrench", "tool"),
];

/// The `brand/` icons that were Lucide's, drawn by Tabler now.
const BRAND: &[(&str, &str)] = &[
    ("bug", "bug"),
    ("history", "history"),
    ("trash-2", "trash"),
    ("text-select", "select-all"),
    ("play", "filled-player-play"),
    ("play-outline", "player-play"),
    ("stop", "filled-player-stop"),
    ("run-config", "square-plus"),
];

/// Tabler icon `name` (its file, `filled-` for a filled one).
pub fn tabler(name: &str) -> Option<&'static [u8]> {
    TABLER.binary_search_by_key(&name, |(n, _)| n).ok().map(|i| TABLER[i].1)
}

/// The Tabler icon for the kit's Lucide icon `name`; `None`: none was chosen, the Lucide one stays.
pub fn for_lucide(name: &str) -> Option<&'static [u8]> {
    tabler(RENAMED.iter().find(|(l, _)| *l == name).map_or(name, |(_, t)| t))
}

/// The Tabler icon for `brand/<name>.svg`, if it was one of Lucide's.
pub fn for_brand(name: &str) -> Option<&'static [u8]> {
    BRAND.iter().find(|(b, _)| *b == name).and_then(|(_, t)| tabler(t))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{for_brand, for_lucide, tabler, BRAND, RENAMED, TABLER};

    #[test]
    fn every_icon_named_is_built_in() {
        assert!(TABLER.windows(2).all(|w| w[0].0 < w[1].0), "sorted: the lookup is a binary search");
        for (lucide, name) in RENAMED.iter().chain(BRAND) {
            assert!(tabler(name).is_some(), "{lucide} → {name}");
        }
        assert!(for_lucide("search").is_some() && for_lucide("undo-2").is_some() && for_brand("trash-2").is_some());
        assert!(for_lucide("not-an-icon").is_none());
    }
}
