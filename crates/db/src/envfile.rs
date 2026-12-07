//! Writing one variable into a project's `.env` file without touching the rest: the new text and what it replaced, so
//! the caller can show the difference before anything is written.
use absinthe_i18n::tr;
#[derive(Debug, PartialEq)]
pub struct Edit {
    pub after: String,
    /// The variable was already there and its line was replaced (otherwise a line was added).
    pub replaced: bool,
}

/// `text` (`None`: no file yet) with `KEY=value` set. An existing `KEY=` or `export KEY=` line is replaced in place,
/// everything else stays byte for byte; a new line goes last. The value is quoted when it needs it.
pub fn set(text: Option<&str>, key: &str, value: &str) -> Result<Edit, String> {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || key.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(tr!("rs.db.envfile.variable_name_refused", key = format!("{:?}", key)));
    }
    if value.contains(['\n', '\r']) {
        return Err(tr!("rs.db.envfile.the_value_fits_on_a").into());
    }
    let quoted = if value.contains([' ', '#', '"', '\'', '$']) { format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")) } else { value.to_string() };
    let line = format!("{key}={quoted}");
    let text = text.unwrap_or("");
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut replaced = false;
    let mut lines: Vec<String> = text
        .split_inclusive('\n')
        .map(|l| {
            let body = l.trim_end_matches(['\r', '\n']);
            let name = body.trim_start().strip_prefix("export ").unwrap_or(body.trim_start()).split_once('=').map(|(k, _)| k.trim());
            if !replaced && name == Some(key) {
                replaced = true;
                format!("{line}{}", &l[body.len()..])
            } else {
                l.to_string()
            }
        })
        .collect();
    if !replaced {
        if let Some(last) = lines.pop_if(|l| !l.ends_with('\n')) {
            lines.push(format!("{last}{eol}"));
        }
        lines.push(format!("{line}{eol}"));
    }
    Ok(Edit { after: lines.concat(), replaced })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_replaces_existing_variable() {
        let before = "# keep\nA=1\nexport DATABASE_URL=\"old\"\nB=2";
        let e = set(Some(before), "DATABASE_URL", "postgres://u:p@h/d").unwrap();
        assert_eq!(e.after, "# keep\nA=1\nDATABASE_URL=postgres://u:p@h/d\nB=2");
        assert!(e.replaced);
        // Added at the end of a file with no final newline, in its own line ending; a missing file is created.
        assert_eq!(set(Some("A=1\r\nB=2"), "C", "x y").unwrap().after, "A=1\r\nB=2\r\nC=\"x y\"\r\n");
        assert_eq!(set(None, "REDIS_URL", "redis://h:1").unwrap(), Edit { after: "REDIS_URL=redis://h:1\n".into(), replaced: false });
        assert!(set(Some(""), "bad key", "x").is_err() && set(Some(""), "K", "a\nb").is_err());
        // A longer name that merely starts like the key is not the key.
        assert!(!set(Some("DATABASE_URL_TEST=1\n"), "DATABASE_URL", "x").unwrap().replaced);
    }
}
