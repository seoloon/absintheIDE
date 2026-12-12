//! « Mémoire d'un serveur de langage » (Réglages › Général): a target the servers are configured for, not a ceiling that
//! kills them. rust-analyzer has no limit of its own, so the target picks what makes it big: how many syntax trees it keeps
//! (`lru.capacity`), the cache it fills at start, its threads and those of `cargo check`.
use serde_json::{json, Value};

/// rust-analyzer's settings for a target of `mb` MiB (0: none, its defaults).
/// shortcut: fixed steps by guess, not measured on a given project; tune them if a target still is not held.
pub(super) fn rust_analyzer(mb: u32) -> Value {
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
        let (low, high) = (rust_analyzer(2048), rust_analyzer(8192));
        assert!(low["lru"]["capacity"].as_u64() < high["lru"]["capacity"].as_u64());
        assert!(low["numThreads"].as_u64() < high["numThreads"].as_u64());
        assert_eq!(low["cachePriming"]["enable"], false);
        assert_eq!(rust_analyzer(0), serde_json::json!({}));
    }
}
