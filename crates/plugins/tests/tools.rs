use std::io::Write;

use absinthe_plugins::manifest::{ToolDecl, ToolSource, platform};
use absinthe_plugins::store::Store;
use sha2::{Digest, Sha256};

fn zipped(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The name is written raw: the builder refuses the hostile ones itself.
fn tarred(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, kind, data) in entries {
        let mut h = tar::Header::new_gnu();
        h.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(*kind);
        h.set_size(data.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        tar.append(&h, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn decl(version: &str, archive: &[u8]) -> ToolDecl {
    let sha256 = Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect();
    let source = ToolSource { url: Some("https://h/x".into()), sha256: Some(sha256), size: Some(archive.len() as u64), path: None, program: Some("bin/ls".into()) };
    ToolDecl { id: "ls".into(), version: version.into(), platforms: [(platform().to_string(), source)].into() }
}

#[test]
fn a_tool_is_installed_found_and_removed() {
    use tar::EntryType::{Directory, Regular};
    for (version, archive) in [("1", zipped(&[("bin/ls", b"zip")])), ("2", tarred(&[("./", Directory, b""), ("./bin/", Directory, b""), ("./bin/ls", Regular, b"tar")]))] {
        let t = tempfile::tempdir().unwrap();
        let tools = Store::new(t.path().join("plugins")).tools();
        let d = decl(version, &archive);
        assert_eq!(tools.program("a.b", t.path(), &d), None);
        let program = tools.install("a.b", &d, &archive).unwrap();
        assert_eq!(program, t.path().join("servers/plugins/a.b/ls").join("bin/ls"));
        assert_eq!(tools.program("a.b", t.path(), &d), Some(program));
        assert_eq!(tools.program("a.b", t.path(), &decl("9", &archive)), None, "another version is declared");
        tools.remove("a.b", "ls").unwrap();
        assert_eq!(tools.program("a.b", t.path(), &d), None);
    }
}

#[test]
fn a_bad_archive_leaves_the_old_version_untouched() {
    use tar::EntryType::{Regular, Symlink};
    let t = tempfile::tempdir().unwrap();
    let tools = Store::new(t.path().join("plugins")).tools();
    let old = zipped(&[("bin/ls", b"old")]);
    let program = tools.install("a.b", &decl("1", &old), &old).unwrap();
    let bad = [
        zipped(&[("../../evil", b"x"), ("bin/ls", b"x")]),
        tarred(&[("../evil", Regular, b"x")]),
        tarred(&[("/evil", Regular, b"x")]),
        tarred(&[("bin/ls", Symlink, b"")]),
        zipped(&[("other", b"x")]),
        b"not an archive".to_vec(),
    ];
    for archive in &bad {
        assert!(tools.install("a.b", &decl("2", archive), archive).is_err());
    }
    let new = zipped(&[("bin/ls", b"new")]);
    assert!(tools.install("a.b", &decl("2", &old), &new).is_err(), "another hash");
    let mut small = decl("2", &new);
    small.platforms.get_mut(platform()).unwrap().size = Some(4);
    assert!(tools.install("a.b", &small, &new).is_err(), "bigger than declared");
    assert_eq!(std::fs::read(&program).unwrap(), b"old");
    assert_eq!(tools.program("a.b", t.path(), &decl("1", &old)), Some(program));
    assert!(!t.path().join("servers/plugins/evil").exists() && !t.path().join("servers/evil").exists());
    let left: Vec<_> = std::fs::read_dir(t.path().join("servers/plugins/a.b")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["ls"], "no staging left");
}

#[test]
fn a_shipped_tool_stays_in_its_package() {
    let t = tempfile::tempdir().unwrap();
    let tools = Store::new(t.path().join("plugins")).tools();
    let package = t.path().join("package");
    std::fs::create_dir_all(package.join("tools")).unwrap();
    std::fs::write(package.join("tools/ls"), "x").unwrap();
    let mut d = decl("1", b"");
    let source = d.platforms.get_mut(platform()).unwrap();
    *source = ToolSource { url: None, sha256: None, size: None, path: Some("tools/ls".into()), program: None };
    assert_eq!(tools.program("a.b", &package, &d), Some(package.join("tools/ls")));
    d.platforms.get_mut(platform()).unwrap().path = Some("tools/absent".into());
    assert_eq!(tools.program("a.b", &package, &d), None);
}

#[test]
fn uninstalling_the_plugin_removes_its_tools() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    let folder = t.path().join("dev");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("absinthe-plugin.toml"), "id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.2\"\n").unwrap();
    store.install(&folder, &[], &[]).unwrap();
    let archive = zipped(&[("bin/ls", b"x")]);
    store.tools().install("a.b", &decl("1", &archive), &archive).unwrap();
    store.uninstall("a.b", false).unwrap();
    assert!(!t.path().join("servers/plugins/a.b").exists());
}

#[test]
fn an_install_is_bound_to_the_declared_hash() {
    let t = tempfile::tempdir().unwrap();
    let tools = Store::new(t.path().join("plugins")).tools();
    let (old, new) = (zipped(&[("bin/ls", b"old")]), zipped(&[("bin/ls", b"new")]));
    tools.install("a.b", &decl("1", &old), &old).unwrap();
    assert_eq!(tools.program("a.b", t.path(), &decl("1", &new)), None, "same version, another file declared");
}

/// The tar reader keeps these records in memory, whatever their size.
#[test]
fn an_oversized_extension_record_is_refused() {
    use tar::EntryType::{Regular, XHeader};
    let t = tempfile::tempdir().unwrap();
    let tools = Store::new(t.path().join("plugins")).tools();
    let value = "a".repeat(100_000);
    let record = format!("{} comment={value}\n", value.len() + " comment=\n".len() + 6);
    let archive = tarred(&[("pax", XHeader, record.as_bytes()), ("bin/ls", Regular, b"x")]);
    assert!(tools.install("a.b", &decl("1", &archive), &archive).is_err());
}

/// A pax `size` moves the next entry's boundary: the check and the extraction would not read the same archive.
#[test]
fn a_record_that_changes_a_size_is_refused() {
    use tar::EntryType::{Regular, XGlobalHeader, XHeader};
    let t = tempfile::tempdir().unwrap();
    let tools = Store::new(t.path().join("plugins")).tools();
    for kind in [XHeader, XGlobalHeader] {
        let archive = tarred(&[("pax", kind, b"9 size=1\n"), ("bin/ls", Regular, b"x")]);
        assert!(tools.install("a.b", &decl("1", &archive), &archive).is_err(), "{kind:?}");
    }
}
