//! The Windows executable's icon and version (Explorer, taskbar, task manager). GPUI brings the manifest.
fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/brand/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
        let macros = [format!("VERSION=\"{}\"", std::env::var("CARGO_PKG_VERSION").unwrap()), format!("NUMBERS={},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"))];
        embed_resource::compile("app.rc", macros).manifest_required().unwrap();
    }
}
