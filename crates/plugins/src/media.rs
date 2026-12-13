//! How a plugin shows itself: its logo (`icon` of the manifest) and its `README.md`. Both are bounded here: they are
//! copied into the catalogue's index, and drawn before anything of the plugin is installed.

use std::path::Path;

use absinthe_i18n::tr;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::manifest::{Manifest, is_inside};

const ICON_BYTES: u64 = 64 * 1024;
const ICON_SIDE: u32 = 512;
// shortcut: every readme travels in the index; serve them beside it when the index gets heavy.
const README_CHARS: usize = 32 * 1024;

/// `format`: `svg` or `png`; `data`: base64, as a panel's picture.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Logo {
    pub format: String,
    pub data: String,
}

/// A file of the folder itself (no link leads out of it), of `max` bytes at most.
fn file(dir: &Path, name: &str, max: u64) -> Option<Vec<u8>> {
    let real = dir.join(name).canonicalize().ok()?;
    if !is_inside(name) || !real.starts_with(dir.canonicalize().ok()?) || std::fs::metadata(&real).ok()?.len() > max {
        return None;
    }
    std::fs::read(real).ok()
}

/// A small PNG, or an SVG of shapes and colours only.
fn logo(name: &str, bytes: &[u8]) -> Option<Logo> {
    let format = match name.rsplit_once('.')?.1 {
        "png" => {
            let side = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().expect("4 bytes")));
            let fits = |at| side(at).is_some_and(|n| (1..=ICON_SIDE).contains(&n));
            (bytes.starts_with(b"\x89PNG\r\n\x1a\n") && fits(16) && fits(20)).then_some("png")?
        }
        "svg" => std::str::from_utf8(bytes).ok().filter(|t| crate::contributions::safe_svg(t)).map(|_| "svg")?,
        _ => return None,
    };
    Some(Logo { format: format.into(), data: base64::engine::general_purpose::STANDARD.encode(bytes) })
}

/// The logo `m` declares, when it can be shown.
pub fn icon(dir: &Path, m: &Manifest) -> Option<Logo> {
    let name = m.icon.as_deref()?;
    logo(name, &file(dir, name, ICON_BYTES)?)
}

/// `README.md`, cut at 32 Ki characters; empty without one.
pub fn readme(dir: &Path) -> String {
    file(dir, "README.md", 4 * README_CHARS as u64).map(|b| cut(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

/// Also for what an index says.
pub fn cut(text: &str) -> String {
    text.chars().take(README_CHARS).collect()
}

/// Before packing: a declared logo that would not be shown is the author's mistake.
pub fn check(dir: &Path, m: &Manifest) -> Result<(), String> {
    match &m.icon {
        Some(name) if icon(dir, m).is_none() => Err(tr!("rs.plugins.media.icon_refused", file = name)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::logo;

    #[test]
    fn a_logo_is_small_and_self_contained() {
        let png = |side: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".as_slice(), &side.to_be_bytes(), &side.to_be_bytes()].concat();
        assert!(logo("a.png", &png(128)).is_some());
        assert!(logo("a.png", &png(100_000)).is_none() && logo("a.png", b"GIF89a").is_none());
        assert!(logo("a.svg", br#"<svg viewBox="0 0 8 8"><path d="M0 0h8v8z"/></svg>"#).is_some());
        assert!(logo("a.svg", br#"<svg><image href="C:/x.png"/></svg>"#).is_none());
        assert!(logo("a.jpg", &png(8)).is_none());
    }
}
