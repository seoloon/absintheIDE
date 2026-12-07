//! The test plugin, built once per test binary.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use absinthe_plugins::host::Runtime;

pub fn wasm() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture");
        let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), |t| PathBuf::from(t).join("wasm-fixture"));
        let status = std::process::Command::new(env!("CARGO"))
            .args(["build", "--release", "--target", "wasm32-wasip2"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success());
        target.join("wasm32-wasip2/release/fixture.wasm")
    })
}

#[allow(dead_code)]
pub fn runtime() -> Runtime {
    Runtime::new().unwrap()
}
