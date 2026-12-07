//! The plugin author's tool.
//!   absinthe-plugin pack <folder> [out.absplugin]
//!   absinthe-plugin index add <index.json> <package.absplugin> <https url>
//!   absinthe-plugin index sign <index.json> <minisign secret key>   (writes <index.json>.minisig)
use std::path::{Path, PathBuf};

use absinthe_plugins::index::{self, Index};

fn run(args: &[&str]) -> Result<String, String> {
    let io = |e: std::io::Error| e.to_string();
    match args {
        ["pack", dir] => run(&["pack", dir, &format!("{}.absplugin", dir.trim_end_matches(['/', '\\']))]),
        ["pack", dir, out] => absinthe_plugins::store::pack(Path::new(dir), Path::new(out)).map(|()| out.to_string()),
        ["index", "add", file, package, url] => {
            let mut all: Index = match std::fs::read(file) {
                Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Index::default(),
                Err(e) => return Err(io(e)),
            };
            index::add(&mut all, Path::new(package), url)?;
            std::fs::write(file, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(io)?;
            Ok(file.to_string())
        }
        ["index", "sign", file, key] => {
            // Asks for the key's passphrase.
            let secret = minisign::SecretKey::from_file(PathBuf::from(key), None).map_err(|e| e.to_string())?;
            let data = std::fs::File::open(file).map_err(io)?;
            let signature = minisign::sign(None, &secret, data, None, None).map_err(|e| e.to_string())?;
            let out = format!("{file}.minisig");
            std::fs::write(&out, signature.into_string()).map_err(io)?;
            Ok(out)
        }
        _ => Err("usage: absinthe-plugin pack <folder> [out] | index add <index.json> <package> <url> | index sign <index.json> <key>".into()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
