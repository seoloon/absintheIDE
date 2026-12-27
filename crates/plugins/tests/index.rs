use std::io::Cursor;
use std::path::Path;

use absinthe_plugins::index::{self, Index};
use absinthe_plugins::store::{Store, pack};

fn package(root: &Path, id: &str, version: &str, extra: &str) -> std::path::PathBuf {
    let dir = root.join(format!("{id}-{version}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("absinthe-plugin.toml"), format!("id=\"{id}\"\nname=\"n\"\nversion=\"{version}\"\npublisher=\"p\"\napi=\"^1.0\"\n{extra}")).unwrap();
    let out = root.join(format!("{id}-{version}.absplugin"));
    pack(&dir, &out).unwrap();
    out
}

fn signed(json: &[u8]) -> (String, String) {
    let keys = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let signature = minisign::sign(None, &keys.sk, Cursor::new(json), None, None).unwrap().into_string();
    (signature, keys.pk.to_base64())
}

#[test]
fn only_a_correctly_signed_index_is_read() {
    let json = br#"{"plugins":[]}"#;
    let (signature, key) = signed(json);
    assert!(index::verify(json, &signature, &key).is_ok());
    assert!(index::verify(br#"{"plugins":[ ]}"#, &signature, &key).is_err(), "changed after signing");
    assert!(index::verify(json, &signature, &signed(json).1).is_err(), "another key");
}

#[test]
fn updates_dependencies_and_revocations_come_from_the_index() {
    let t = tempfile::tempdir().unwrap();
    let mut all = Index::default();
    let base = package(t.path(), "a.base", "1.0.0", "");
    let old = package(t.path(), "a.top", "1.0.0", "");
    let new = package(t.path(), "a.top", "1.1.0", "[dependencies]\n\"a.base\"=\"^1\"\n[permissions]\nnetwork=[\"x.example\"]\n");
    for p in [&base, &old, &new] {
        index::add(&mut all, p, &format!("https://example.com/{}", p.file_name().unwrap().to_string_lossy())).unwrap();
    }
    let top = all.install_order("a.top").unwrap();
    assert_eq!(top.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(), ["a.base", "a.top"], "what it needs first");
    assert!(index::check(&std::fs::read(&new).unwrap(), &top[1].1.sha256).is_ok());
    assert!(index::check(b"something else", &top[1].1.sha256).is_err());

    let store = Store::new(t.path().join("plugins"));
    store.install(&old, &[], &[]).unwrap();
    assert!(all.updates(&store.list(), "https://a.example/index.json").is_empty(), "installed by hand: no index may replace it");
    store.set_origin("a.top", Some("https://a.example/index.json".into())).unwrap();
    assert!(all.updates(&store.list(), "https://b.example/index.json").is_empty(), "another index does not take it over");
    let updates = all.updates(&store.list(), "https://a.example/index.json");

    // Replaced from another index, then rolled back: the old version is the first index's again.
    store.install(&new, &["network:x.example".into()], &[]).unwrap();
    store.set_origin("a.top", Some("https://b.example/index.json".into())).unwrap();
    store.rollback("a.top").unwrap();
    assert!(all.updates(&store.list(), "https://b.example/index.json").is_empty());
    assert_eq!(all.updates(&store.list(), "https://a.example/index.json").len(), 1);
    assert_eq!((updates[0].to.as_str(), updates[0].new_permissions.as_slice()), ("1.1.0", ["network:x.example".to_string()].as_slice()));

    all.plugins.iter_mut().find(|p| p.id == "a.top").unwrap().versions.iter_mut().for_each(|v| v.revoked = Some("unsafe".into()));
    assert_eq!(all.revoked(&store.list()), [("a.top".to_string(), "unsafe".to_string())]);
    store.set_revoked("a.top", Some("unsafe".into())).unwrap();
    assert_eq!(store.list()[0].revoked.as_deref(), Some("unsafe"));
}

#[test]
fn a_plugin_can_be_off_for_one_project() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    store.install(&package(t.path(), "a.top", "1.0.0", ""), &[], &[]).unwrap();
    store.set_enabled_in("a.top", "/projects/one", false).unwrap();
    assert!(!store.list()[0].enabled_for(Some("/projects/one")));
    assert!(store.list()[0].enabled_for(Some("/projects/two")));
}

#[test]
fn git_installs_the_highest_version_tag() {
    let t = tempfile::tempdir().unwrap();
    let repo = t.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(ok.status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    for version in ["1.2.0", "1.10.0", "1.9.0"] {
        std::fs::write(repo.join("absinthe-plugin.toml"), format!("id=\"a.git\"\nname=\"n\"\nversion=\"{version}\"\npublisher=\"p\"\napi=\"^1.0\"\n")).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", version]);
        git(&["tag", &format!("v{version}")]);
    }
    let store = Store::new(t.path().join("plugins"));
    let package = store.download_git(&repo.display().to_string()).unwrap();
    assert_eq!(store.plan(&package).unwrap().version, "1.10.0");
    for bad in ["ext::sh -c calc", "--upload-pack=calc", "http://example.com/x.git"] {
        assert!(store.download_git(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_index_carries_the_logo_and_the_readme() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("src");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("absinthe-plugin.toml"), "id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.1\"\nicon=\"icon.svg\"\n").unwrap();
    let out = root.path().join("a.absplugin");
    assert!(pack(&dir, &out).is_err(), "a declared logo that is missing");
    std::fs::write(dir.join("icon.svg"), r#"<svg viewBox="0 0 8 8"/>"#).unwrap();
    std::fs::write(dir.join("README.md"), "# Hello").unwrap();
    pack(&dir, &out).unwrap();
    let mut all = Index::default();
    index::add(&mut all, &out, "https://example.com/a.absplugin").unwrap();
    assert_eq!(all.plugins[0].icon.as_ref().map(|i| i.format.as_str()), Some("svg"));
    assert_eq!(all.plugins[0].readme, "# Hello");
    // An index written before them still reads.
    assert!(serde_json::from_str::<Index>(r#"{"plugins":[{"id":"a.b","name":"n","publisher":"p","repository":null,"versions":[]}]}"#).is_ok());
}
