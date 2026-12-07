//! `cargo run -p absinthe-plugins --bin absinthe-plugin -- pack <folder> [out.absplugin]`
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, out) = match args.as_slice() {
        [cmd, dir] if cmd == "pack" => (PathBuf::from(dir), PathBuf::from(format!("{}.absplugin", dir.trim_end_matches(['/', '\\'])))),
        [cmd, dir, out] if cmd == "pack" => (dir.into(), out.into()),
        _ => {
            eprintln!("usage: absinthe-plugin pack <folder> [out.absplugin]");
            std::process::exit(2);
        }
    };
    match absinthe_plugins::store::pack(&dir, &out) {
        Ok(()) => println!("{}", out.display()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
