//! A plugin's `editor` and `diff`: the IDE's code editor and the library's diff view.

use std::time::Duration;

/// The patch from `before` to `after`, as `git diff` writes it; empty when they are the same.
pub(super) fn patch_of(before: &str, after: &str, path: &str) -> String {
    similar::TextDiff::configure()
        // Past this, a coarser diff: it is computed as the view is shown.
        .timeout(Duration::from_millis(300))
        .diff_lines(before, after)
        .unified_diff()
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::patch_of;
    use gpui_kit::component::diff::DiffFile;

    #[test]
    fn two_texts_give_a_patch_the_diff_view_reads() {
        let patch = patch_of("a\nb\nc\n", "a\nB\nc\n", "src/main.rs");
        assert!(patch.contains("-b\n") && patch.contains("+B\n"), "{patch}");
        let files = DiffFile::parse(&patch).unwrap();
        assert_eq!((files.len(), files[0].path().as_ref()), (1, "src/main.rs"));
        // No newline at the end, a name with a space, an empty side.
        for (a, b, name) in [("x", "y", "my file.txt"), ("", "new\n", "n"), ("old\n", "", "o")] {
            assert_eq!(DiffFile::parse(&patch_of(a, b, name)).unwrap().len(), 1, "{name}");
        }
        assert_eq!(patch_of("same\n", "same\n", "f"), "");
    }
}
