use std::io::Write;
use std::path::{Path, PathBuf};

use absinthe_plugins::store::{Limits, Store, extract, pack};

const LIMITS: Limits = Limits { files: 100, bytes: 1_000_000 };

fn manifest(version: &str, network: &str) -> String {
    format!("id=\"a.b\"\nname=\"n\"\nversion=\"{version}\"\npublisher=\"p\"\napi=\"^1.0\"\n[permissions]\nnetwork=[{network}]\n")
}

fn folder(root: &Path, name: &str, version: &str, network: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("absinthe-plugin.toml"), manifest(version, network)).unwrap();
    dir
}

fn zip_with(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn hostile_packages_write_nothing_outside() {
    let t = tempfile::tempdir().unwrap();
    for (i, name) in ["../evil", "/abs", "a/../../evil", "c:evil", "a\\..\\..\\evil"].iter().enumerate() {
        let pkg = t.path().join(format!("{i}.absplugin"));
        zip_with(&pkg, &[(name, b"x")]);
        assert!(extract(&pkg, &t.path().join("out"), LIMITS).is_err(), "{name}");
    }
    let bomb = t.path().join("bomb.absplugin");
    zip_with(&bomb, &[("big", &vec![0u8; 2_000_000])]);
    assert!(extract(&bomb, &t.path().join("bomb"), LIMITS).is_err());
    assert!(!t.path().join("evil").exists());
}

#[test]
fn install_asks_for_new_permissions_and_rolls_back() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    let v1 = folder(t.path(), "v1", "1.0.0", "\"one.example\"");
    let package = t.path().join("p.absplugin");
    pack(&v1, &package).unwrap();

    let plan = store.plan(&package).unwrap();
    assert_eq!(plan.new_permissions, ["network:one.example"]);
    store.install(&package, &plan.new_permissions, &plan.new_permissions).unwrap();

    let v2 = folder(t.path(), "v2", "2.0.0", "\"one.example\", \"two.example\"");
    let package2 = t.path().join("p2.absplugin");
    pack(&v2, &package2).unwrap();
    assert_eq!(store.plan(&package2).unwrap().new_permissions, ["network:two.example"]);
    store.install(&package2, &["network:two.example".into()], &["network:two.example".into()]).unwrap();
    assert_eq!(store.list()[0].manifest.version.to_string(), "2.0.0");

    store.revoke("a.b", "network:two.example").unwrap();
    assert_eq!(store.list()[0].granted().network, ["one.example"]);
    store.rollback("a.b").unwrap();
    assert_eq!(store.list()[0].manifest.version.to_string(), "1.0.0");
    store.set_enabled("a.b", false).unwrap();
    assert!(!store.list()[0].enabled);
    store.uninstall("a.b", true).unwrap();
    assert!(store.list().is_empty() && !t.path().join("plugins/a.b").exists());
}

#[test]
fn a_development_folder_is_linked_not_copied() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    let dev = folder(t.path(), "dev", "1.0.0", "");
    store.install(&dev, &[], &[]).unwrap();
    std::fs::write(dev.join("absinthe-plugin.toml"), manifest("1.0.1", "\"new.example\"")).unwrap();
    let one = &store.list()[0];
    assert!(one.dev);
    assert_eq!(one.manifest.version.to_string(), "1.0.1");
    assert!(one.granted().network.is_empty(), "a permission added to the folder is not granted by itself");
    store.uninstall("a.b", true).unwrap();
    assert!(dev.join("absinthe-plugin.toml").exists());
}

#[test]
fn a_revoked_program_declares_no_language_server() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    let dir = t.path().join("srv");
    std::fs::create_dir_all(&dir).unwrap();
    let head = "id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n";
    std::fs::write(dir.join("absinthe-plugin.toml"), format!("{head}[permissions]\nprocess=[\"ls\"]\n[contributes]\nlanguages=\"l.toml\"\n")).unwrap();
    std::fs::write(dir.join("l.toml"), "[[server]]\nid=\"x\"\ncommand=\"ls\"\nlanguages=[\"lua\"]\n").unwrap();
    store.install(&dir, &["process:ls".into()], &["process:ls".into()]).unwrap();
    let servers = || {
        let one = &store.list()[0];
        absinthe_plugins::contributions::merge(&[(&one.effective(), one.dir.as_path())]).languages.iter().filter(|l| l.item.contains("server")).count()
    };
    assert_eq!(servers(), 1);
    store.revoke("a.b", "process:ls").unwrap();
    assert_eq!(servers(), 0);
}

fn installed_with(t: &Path, store: &Store, name: &str, version: &str, network: &str, accepted: &[&str]) {
    let package = t.join(format!("{name}.absplugin"));
    pack(&folder(t, name, version, network), &package).unwrap();
    let shown = store.plan(&package).unwrap().new_permissions;
    store.install(&package, &shown, &accepted.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
}

#[test]
fn a_partial_install_grants_what_was_checked_and_remembers_the_rest() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "\"a.org\", \"b.org\"", &["network:a.org"]);
    let one = &store.list()[0];
    assert!(one.granted().allows_host("a.org") && !one.granted().allows_host("b.org"));
    assert_eq!(one.refused(), ["network:b.org"]);
}

#[test]
fn an_update_does_not_ask_again_what_was_refused() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "\"a.org\", \"b.org\"", &["network:a.org"]);
    let package = t.path().join("v2.absplugin");
    pack(&folder(t.path(), "v2", "2.0.0", "\"a.org\", \"b.org\", \"c.org\""), &package).unwrap();
    assert_eq!(store.plan(&package).unwrap().new_permissions, ["network:c.org"]);
    store.install(&package, &["network:c.org".into()], &[]).unwrap();
    assert_eq!(store.list()[0].manifest.version.to_string(), "2.0.0");
    assert_eq!(store.list()[0].refused(), ["network:b.org", "network:c.org"]);
}

#[test]
fn revoke_then_grant_moves_a_permission_back_and_forth() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "\"a.org\"", &["network:a.org"]);
    store.revoke("a.b", "network:a.org").unwrap();
    assert_eq!(store.list()[0].refused(), ["network:a.org"]);
    store.grant("a.b", "network:a.org").unwrap();
    assert!(store.list()[0].granted().allows_host("a.org") && store.list()[0].refused().is_empty());
    assert!(store.grant("a.b", "network:z.org").is_err(), "only what this version asks for");
    assert!(!store.list()[0].granted().allows_host("z.org"));
}

#[test]
fn a_package_that_asks_for_more_than_was_shown_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "\"a.org\"", &["network:a.org"]);
    let package = t.path().join("v2.absplugin");
    pack(&folder(t.path(), "v2", "2.0.0", "\"a.org\", \"c.org\", \"d.org\""), &package).unwrap();
    // The window showed c.org only: d.org was never seen, so it is not refused for the user either.
    let c = ["network:c.org".to_string()];
    assert!(store.install(&package, &c, &c).is_err());
    assert_eq!(store.list()[0].manifest.version.to_string(), "1.0.0");
    assert_eq!(store.plan(&package).unwrap().new_permissions, ["network:c.org", "network:d.org"]);
}

#[test]
fn a_picked_program_is_remembered_until_forgotten() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "", &[]);
    store.add_program("a.b", "C:/Server/FXServer.exe").unwrap();
    assert!(store.list()[0].programs.contains("C:/Server/FXServer.exe"));
    installed_with(t.path(), &store, "v2", "2.0.0", "", &[]);
    assert!(store.list()[0].programs.contains("C:/Server/FXServer.exe"), "an update keeps it");
    store.remove_program("a.b", "C:/Server/FXServer.exe").unwrap();
    assert!(store.list()[0].programs.is_empty());
}

#[test]
fn a_setting_survives_an_update() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    installed_with(t.path(), &store, "v1", "1.0.0", "", &[]);
    store.set_setting("a.b", "port", Some("8080".into())).unwrap();
    installed_with(t.path(), &store, "v2", "2.0.0", "", &[]);
    assert_eq!(store.list()[0].settings["port"], "8080");
    store.set_setting("a.b", "port", None).unwrap();
    assert!(store.list()[0].settings.is_empty());
}
