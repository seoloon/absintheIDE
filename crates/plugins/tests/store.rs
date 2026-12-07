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
    assert!(store.install(&package, &[]).is_err(), "permissions not accepted: nothing installed");
    assert!(store.list().is_empty());
    store.install(&package, &plan.new_permissions).unwrap();

    let v2 = folder(t.path(), "v2", "2.0.0", "\"one.example\", \"two.example\"");
    let package2 = t.path().join("p2.absplugin");
    pack(&v2, &package2).unwrap();
    assert_eq!(store.plan(&package2).unwrap().new_permissions, ["network:two.example"]);
    assert!(store.install(&package2, &[]).is_err());
    assert_eq!(store.list()[0].manifest.version.to_string(), "1.0.0", "the current version stays until accepted");
    store.install(&package2, &["network:two.example".into()]).unwrap();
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
    store.install(&dev, &[]).unwrap();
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
    store.install(&dir, &["process:ls".into()]).unwrap();
    let languages = || {
        let one = &store.list()[0];
        absinthe_plugins::contributions::merge(&[(&one.effective(), one.dir.as_path())]).languages.len()
    };
    assert_eq!(languages(), 1);
    store.revoke("a.b", "process:ls").unwrap();
    assert_eq!(languages(), 0);
}
