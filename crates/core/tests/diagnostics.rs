use std::path::Path;

use absinthe_core::diagnostics::{DiagnosticInputs, build_bundle, sanitize_paths, write_zip};

#[test]
fn bundle_is_redacted() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("absinthe-2026-01-01.log"), "C:\\Users\\Marie\\p token=hunter2\n/c/Users/Marie ok\n").unwrap();
    std::fs::write(dir.path().join("crash-2026-01-01-1.txt"), "ghp_abcdefghijklmnopqrstuvwxyz0123456789").unwrap();
    std::fs::write(dir.path().join("crash-2026-01-01-1.seen"), "").unwrap();
    let files = build_bundle(&DiagnosticInputs {
        system: "Absinthe 1".into(),
        extra: vec![("settings.json".into(), "{\"gitPath\": \"C:/Users/Marie/git.exe\"}".into())],
        logs: dir.path().to_path_buf(),
        home: Path::new("C:\\Users\\Marie").to_path_buf(),
        user: "Marie".into(),
    });
    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["system.txt", "settings.json", "logs/absinthe-2026-01-01.log", "crashes/crash-2026-01-01-1.txt"]);
    let all: String = files.iter().map(|f| f.content.as_str()).collect();
    for secret in ["Marie", "hunter2", "ghp_abc"] {
        assert!(!all.contains(secret), "{secret} left in {all}");
    }
}

#[test]
fn home_and_user_are_replaced_whatever_the_separators_and_case() {
    let home = Path::new("C:\\Users\\Marie");
    assert_eq!(sanitize_paths("c:/users/marie/a C:\\\\Users\\\\Marie\\\\b", home, "Marie"), "~/a ~\\\\b");
    // A user name inside a longer word stays: « Al » must not eat « Alerte ».
    assert_eq!(sanitize_paths("Alerte de Al", Path::new("/home/Al"), "Al"), "Alerte de <utilisateur>");
}

#[test]
fn unchecked_files_are_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("d.zip");
    write_zip(&[("system.txt".into(), "kept".into())], "ma note", &dest).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(dest).unwrap()).unwrap();
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    assert_eq!(zip.len(), 2, "{names:?}");
    let mut note = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("note.txt").unwrap(), &mut note).unwrap();
    assert_eq!(note, "ma note");
}

#[test]
fn large_logs_are_prepared_under_2s() {
    let dir = tempfile::tempdir().unwrap();
    let line = "2026-01-01 INFO absinthe: opened C:/p/src/main.rs in 3 ms\n";
    for day in 1..=2 {
        std::fs::write(dir.path().join(format!("absinthe-2026-01-0{day}.log")), line.repeat(25_000_000 / line.len())).unwrap();
    }
    let start = std::time::Instant::now();
    let files = build_bundle(&DiagnosticInputs { system: String::new(), extra: vec![], logs: dir.path().to_path_buf(), home: "C:/Users/Marie".into(), user: "Marie".into() });
    assert_eq!(files.len(), 3);
    // The debug build redacts far slower than the shipped one: the budget is checked in release.
    assert!(cfg!(debug_assertions) || start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
}
