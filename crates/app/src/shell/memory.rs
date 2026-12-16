//! « Mémoire d'un serveur de langage » (Réglages › Général): a target the servers are configured for, not a ceiling that
//! kills them. rust-analyzer has no limit of its own, so the target picks what makes it big: how many syntax trees it keeps
//! (`lru.capacity`), the cache it fills at start, its threads and those of `cargo check`.
use serde_json::{json, Value};

/// rust-analyzer's settings for a budget of `mb` MiB (0: none, its defaults); `brake` (over the budget, `governor`):
/// `cargo check` on one core, and no more on save.
/// shortcut: fixed steps by guess, not measured on a given project; tune them if a target still is not held.
pub(super) fn rust_analyzer(mb: u32, brake: bool) -> Value {
    let mut v = sized(mb);
    if brake {
        v["check"]["extraArgs"] = json!(["-j", "1"]);
        v["checkOnSave"] = false.into();
    }
    v
}

fn sized(mb: u32) -> Value {
    if mb == 0 {
        return json!({});
    }
    let (lru, threads) = match mb {
        ..=2048 => (32, 2),
        ..=3072 => (64, 3),
        ..=4096 => (128, 4),
        ..=6144 => (256, 6),
        _ => (512, 8),
    };
    json!({ "lru": { "capacity": lru }, "numThreads": threads, "cachePriming": { "enable": mb > 4096, "numThreads": threads / 2 }, "check": { "extraArgs": ["-j", threads.to_string()] } })
}

/// The same target for the servers that take one (tsserver, under vtsls, restarts itself past its limit).
pub(super) fn vtsls(mb: u32) -> Value {
    if mb == 0 {
        return json!({});
    }
    json!({ "typescript": { "tsserver": { "maxTsServerMemory": mb } } })
}

#[cfg(test)]
mod tests {
    use super::rust_analyzer;

    #[test]
    fn a_lower_target_keeps_fewer_trees_and_threads() {
        let (low, high) = (rust_analyzer(2048, false), rust_analyzer(8192, false));
        assert!(low["lru"]["capacity"].as_u64() < high["lru"]["capacity"].as_u64());
        assert!(low["numThreads"].as_u64() < high["numThreads"].as_u64());
        assert_eq!(low["cachePriming"]["enable"], false);
        assert_eq!(rust_analyzer(0, false), serde_json::json!({}));
    }

    #[test]
    fn the_brake_checks_on_one_core_and_not_on_save() {
        let v = rust_analyzer(4096, true);
        assert_eq!(v["check"]["extraArgs"], serde_json::json!(["-j", "1"]));
        assert_eq!(v["checkOnSave"], false);
        assert!(rust_analyzer(4096, false).get("checkOnSave").is_none());
        assert_eq!(rust_analyzer(0, true)["checkOnSave"], false);
    }
}
