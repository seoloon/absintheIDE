//! The Windows executable's icon and version (Explorer, taskbar, task manager). GPUI brings the manifest. The Tabler
//! icons of `assets/tabler`, as a table built in (`icons.rs`).
fn main() {
    tabler();
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/brand/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
        let macros = [format!("VERSION=\"{}\"", std::env::var("CARGO_PKG_VERSION").unwrap()), format!("NUMBERS={},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"))];
        embed_resource::compile("app.rc", macros).manifest_required().unwrap();
    }
}

/// `$OUT_DIR/tabler.rs`: `TABLER`, each icon's name (its file without `.svg`) and bytes, sorted by name.
fn tabler() {
    println!("cargo:rerun-if-changed=assets/tabler");
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("tabler");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".svg").map(String::from)).collect();
    names.sort();
    let rows: String = names.iter().map(|n| format!("    ({n:?}, include_bytes!({:?})),\n", dir.join(format!("{n}.svg")))).collect();
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("tabler.rs");
    std::fs::write(out, format!("static TABLER: &[(&str, &[u8])] = &[\n{rows}];\n")).unwrap();
}
