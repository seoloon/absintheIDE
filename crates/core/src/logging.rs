//! The IDE's own log files (conception phase 6 §7): redacted, one file a day, capped in number and total size.

use std::borrow::Cow;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;

static SECRETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:",
        // Known token shapes.
        r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{16,}|AKIA[0-9A-Z]{12,}|xox[a-z]-[A-Za-z0-9-]{8,}|eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)",
        // `Bearer …`, `Basic …`: the word stays.
        r"|(?P<scheme>\b(?:bearer|basic)\s+)[A-Za-z0-9._~+/=-]{6,}",
        // Credentials in a URL.
        r"|(?P<url>[a-z][a-z0-9+.-]*://)[^/\s@]+@",
        // `password=…`, `"token": "…"`, `PGPASSWORD=…`: the name stays.
        r#"|(?P<name>(?:password|passwd|token|secret|api[_-]?key|[_-]key)["']?\s*[=:]\s*["']?)[^\s"'&,;}]+"#,
        r")"
    ))
    .expect("valid pattern")
});

/// A quoted value under a header or key name `SECRETS` does not redact by name.
static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(?:authorization|cookie)["']?\s*[=:]\s*["']"#).expect("valid pattern"));

/// A secret written in the clear. Only a reference to the keychain (`{ secret = "mcp:…" }`) is not one.
pub fn has_literal_secret(text: &str) -> bool {
    SENSITIVE.is_match(text)
        || SECRETS.captures_iter(text).any(|c| match c.name("name") {
            Some(name) => {
                let value = &c[0][name.len()..];
                !value.starts_with('{') && !value.starts_with("mcp:")
            }
            None => true,
        })
}

/// `line` with every secret-looking part replaced by `***`.
pub fn redact(line: &str) -> Cow<'_, str> {
    SECRETS.replace_all(line, |c: &regex::Captures| {
        if let Some(url) = c.name("url") {
            format!("{}***@", url.as_str())
        } else {
            format!("{}***", c.name("scheme").or_else(|| c.name("name")).map_or("", |m| m.as_str()))
        }
    })
}

/// `AAAA-MM-JJ` (UTC), without a date library.
fn day(secs: u64) -> String {
    // Howard Hinnant's civil-from-days.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// The log files of `dir`, oldest first (their names sort by date, then by part).
pub(crate) fn files(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("absinthe-") && n.ends_with(".log")))
        .collect();
    all.sort_by_key(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let (date, part) = stem.split_once('.').unwrap_or((&stem, "0"));
        (date.to_string(), part.parse::<u32>().unwrap_or(0))
    });
    all
}

/// Writes redacted lines to today's file, starting a new part when it is full and deleting the oldest files.
pub struct RotatingLog {
    dir: PathBuf,
    max_files: usize,
    part_size: u64,
    current: Option<(String, PathBuf, std::fs::File, u64)>,
}

impl RotatingLog {
    pub fn new(dir: PathBuf, max_files: usize, max_total: u64) -> Self {
        RotatingLog { dir, max_files, part_size: max_total / max_files as u64, current: None }
    }

    /// Opens today's newest part, or the next one when `len` more bytes would overfill it.
    fn open(&mut self, today: String, len: u64) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let name = |part: u32| self.dir.join(if part == 0 { format!("absinthe-{today}.log") } else { format!("absinthe-{today}.{part}.log") });
        // Never an earlier number again, even once pruned: the names give the age.
        let prefix = format!("absinthe-{today}");
        let newest = files(&self.dir).iter().filter_map(|p| p.file_stem()?.to_str()?.strip_prefix(&prefix).map(|r| r.trim_start_matches('.').parse::<u32>().unwrap_or(0))).max();
        let mut part = newest.unwrap_or(0);
        let mut size = name(part).metadata().map_or(0, |m| m.len());
        if size > 0 && size + len > self.part_size {
            part += 1;
            size = 0;
        }
        let path = name(part);
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        self.current = Some((today, path, file, size));
        let all = files(&self.dir);
        for old in all.iter().take(all.len().saturating_sub(self.max_files)) {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }
}

impl Write for RotatingLog {
    /// One call is one record (`tracing` writes each event at once): redaction sees it whole.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = redact(&String::from_utf8_lossy(buf)).into_owned();
        // A record larger than a part is cut, so the total cap holds.
        let bytes = &text.as_bytes()[..text.len().min(self.part_size as usize)];
        let today = day(now());
        if self.current.as_ref().is_none_or(|(d, _, _, size)| *d != today || size + bytes.len() as u64 > self.part_size) {
            self.open(today, bytes.len() as u64)?;
        }
        let (_, _, file, size) = self.current.as_mut().expect("opened above");
        file.write_all(bytes)?;
        *size += bytes.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.current.as_mut().map_or(Ok(()), |(_, _, f, _)| f.flush())
    }
}

/// The last `lines` lines of the logs of `dir`.
pub fn tail(dir: &Path, lines: usize) -> String {
    let mut kept: Vec<String> = Vec::new();
    for file in files(dir).iter().rev() {
        let text = String::from_utf8_lossy(&std::fs::read(file).unwrap_or_default()).into_owned();
        let older: Vec<String> = text.lines().rev().take(lines - kept.len()).map(str::to_string).collect();
        kept.extend(older);
        if kept.len() >= lines {
            break;
        }
    }
    kept.reverse();
    kept.join("\n")
}

/// Writes `crash-<date>.txt` in `dir`: what a panic leaves for the next launch.
pub fn crash_report(dir: &Path, message: &str, trace: &str, version: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let secs = now();
    let file = dir.join(format!("crash-{}-{secs}.txt", day(secs)));
    let text = format!(
        "Absinthe {version} — {} {}\n\n{message}\n\n{trace}\n\n--- journal ---\n{}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        tail(dir, 200),
    );
    std::fs::write(&file, redact(&text).as_bytes())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    #[test]
    fn days_are_civil_dates() {
        assert_eq!(super::day(0), "1970-01-01");
        assert_eq!(super::day(1_796_581_055), "2026-12-06");
    }
}
