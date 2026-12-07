//! After the IDE is updated, a module the user had updated may be older than the one now shipped (conception phase 6
//! §5). Versions here are semver (`0.9.3`), dates (`2026-11-30`) or tags (`v1.100.1`): compared number by number.

fn numbers(version: &str) -> Option<Vec<u64>> {
    let core = version.trim_start_matches('v').split(['+', ' ']).next()?;
    // A pre-release suffix (`-beta.1`) is not compared: only digits separated by `.` or `-`.
    core.split(['.', '-']).map(|n| n.parse().ok()).take_while(Option::is_some).collect::<Option<Vec<u64>>>().filter(|v| !v.is_empty())
}

/// Whether `version` is known to be older than `than`. A version that cannot be read is never called older.
pub fn older(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a < b)
}

/// `version = "…"` of `[id]` in the shipped `manifest.toml`.
pub fn pinned_version(manifest: &str, id: &str) -> Option<String> {
    let header = format!("[{id}]");
    manifest
        .lines()
        .map(str::trim)
        .skip_while(|l| *l != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.strip_prefix("version")?.trim_start().strip_prefix('=').map(|v| v.trim().trim_matches('"').to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_dates_and_tags_compare() {
        for (a, b) in [("0.9.3", "0.10.0"), ("2026-11-30", "2026-12-07"), ("v1.9.0", "v1.100.1"), ("1.0", "1.0.1")] {
            assert!(older(a, b), "{a} < {b}");
            assert!(!older(b, a), "{b} < {a}");
        }
        assert!(!older("1.0.0", "1.0.0"));
    }

    #[test]
    fn an_unreadable_version_is_kept() {
        assert!(!older("nightly", "1.0.0"));
        assert!(!older("1.0.0", "nightly"));
    }

    #[test]
    fn the_pinned_version_is_read_from_its_table() {
        let manifest = "[node]\nversion = \"26.0.0\"\n[node.windows-x64]\nurl = \"u\"\n[codelldb]\noptional = true\nversion = \"1.2.3\"\n";
        assert_eq!(pinned_version(manifest, "codelldb").as_deref(), Some("1.2.3"));
        assert_eq!(pinned_version(manifest, "git"), None);
    }
}
