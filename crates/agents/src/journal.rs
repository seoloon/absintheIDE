//! The session journal (conception §3): each entry appended to `<data>/agents/sessions/<id>.jsonl`, the agent's
//! message chunks merged by block and written together with the next other entry. At most `MAX_BYTES` per session:
//! past it the oldest lines become one « n messages plus anciens » line. `<data>/agents/sessions.json` lists the
//! sessions. The environment is never written: entries hold what the agent and the user said, nothing of the process.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use absinthe_core::persist::write_atomic_sync;
use serde_json::{Value, json};

use crate::session::{Entry, SessionId, SessionInfo};

pub const MAX_BYTES: u64 = 50 * 1024 * 1024;

fn agents_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agents")
}

fn journal_file(data_dir: &Path, id: &SessionId) -> PathBuf {
    agents_dir(data_dir).join("sessions").join(format!("{id}.jsonl"))
}

pub struct Journal {
    file: PathBuf,
    /// Read from the file on the first entry.
    next: Option<u64>,
    /// Lines not written yet, the last one maybe a message still growing.
    pending: Vec<Value>,
    max_bytes: u64,
}

impl Journal {
    /// The journal of `id`, appended to after what is already there.
    pub fn open(data_dir: &Path, id: &SessionId, max_bytes: u64) -> Journal {
        Journal { file: journal_file(data_dir, id), next: None, pending: Vec::new(), max_bytes }
    }

    /// shortcut: reads the whole file once to find the last sequence number (50 MiB at most); read its tail if a
    /// resumption is measured slow.
    fn next_seq(&mut self) -> u64 {
        let file = &self.file;
        let next = *self.next.get_or_insert_with(|| {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            text.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()?["seq"].as_u64()).map_or(0, |s| s + 1)
        });
        self.next = Some(next + 1);
        next
    }

    /// Adds `entry` (at `at`, milliseconds): its sequence number, and its index among the chunks of its line. A
    /// message chunk merged into the message before shares its number; a message line counts its chunks (`parts`),
    /// so a window that read it while it grew knows which live chunks it holds. Anything but a message writes what
    /// waits.
    pub fn push(&mut self, entry: &Entry, at: u64) -> (u64, u64) {
        let mut line = serde_json::to_value(entry).unwrap_or_default();
        if let Some(last) = self.pending.last_mut()
            && merge(last, &line)
        {
            let part = last["parts"].as_u64().unwrap_or(1);
            last["parts"] = (part + 1).into();
            return (last["seq"].as_u64().unwrap_or_default(), part);
        }
        let seq = self.next_seq();
        line["seq"] = seq.into();
        line["at"] = at.into();
        let message = role(&line).is_some();
        if message {
            line["parts"] = 1.into();
        }
        self.pending.push(line);
        if !message {
            // A full disk loses lines, never the session.
            // shortcut: one append per non-message entry; batch on a timer if tool-call updates are measured costly.
            let _ = self.flush();
        }
        (seq, 0)
    }

    /// The lines not written yet (the last one maybe a message still growing): a read shows them without writing
    /// them, so later chunks still join their message.
    pub fn unwritten(&self) -> Vec<Value> {
        self.pending.clone()
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = String::new();
        for line in self.pending.drain(..) {
            text.push_str(&line.to_string());
            text.push('\n');
        }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.file)?;
        f.write_all(text.as_bytes())?;
        if f.metadata()?.len() > self.max_bytes {
            drop(f);
            self.trim()?;
        }
        Ok(())
    }

    /// Keeps the newest lines within three quarters of the cap, the others counted in one line before them.
    fn trim(&self) -> io::Result<()> {
        let text = std::fs::read_to_string(&self.file)?;
        let lines: Vec<&str> = text.lines().collect();
        let (mut start, mut kept) = (lines.len(), 0u64);
        while start > 1 && kept + (lines[start - 1].len() as u64) < self.max_bytes * 3 / 4 {
            start -= 1;
            kept += lines[start].len() as u64 + 1;
        }
        let dropped: Vec<Value> = lines[..start].iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let count: u64 = dropped.iter().map(|v| if v["type"] == "older" { v["count"].as_u64().unwrap_or(0) } else { 1 }).sum();
        let first = dropped.first().cloned().unwrap_or_default();
        let mut out = json!({"type": "older", "count": count, "seq": first["seq"], "at": first["at"]}).to_string();
        for l in &lines[start..] {
            out.push('\n');
            out.push_str(l);
        }
        out.push('\n');
        write_atomic_sync(&self.file, out.as_bytes())
    }
}

/// The role of a message line (`None`: not a message).
fn role(line: &Value) -> Option<&Value> {
    (line["type"] == "event" && line["event"]["kind"] == "message").then(|| &line["event"]["data"]["role"])
}

/// Appends message `next` to `last` when both are messages of the same role: text to text, other blocks after.
fn merge(last: &mut Value, next: &Value) -> bool {
    if role(last).is_none() || role(last) != role(next) {
        return false;
    }
    let Some(blocks) = last["event"]["data"]["blocks"].as_array_mut() else { return false };
    for b in next["event"]["data"]["blocks"].as_array().into_iter().flatten() {
        match blocks.last_mut() {
            Some(prev) if prev["type"] == "text" && b["type"] == "text" => {
                let text = format!("{}{}", prev["text"].as_str().unwrap_or_default(), b["text"].as_str().unwrap_or_default());
                prev["text"] = text.into();
            }
            _ => blocks.push(b.clone()),
        }
    }
    true
}

/// Up to `limit` lines before sequence number `before` (`None`: the newest), oldest first: the file's, then
/// `unwritten` (`Journal::unwritten`).
/// shortcut: reads the whole file for each page (50 MiB at most); index the line offsets if paging is measured slow.
pub fn page(data_dir: &Path, id: &SessionId, before: Option<u64>, limit: usize, unwritten: Vec<Value>) -> io::Result<Vec<Value>> {
    let text = match std::fs::read_to_string(journal_file(data_dir, id)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let file: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect();
    // Cloned before a flush that wrote them: the file has them already.
    let written = file.last().and_then(|l| l["seq"].as_u64());
    let lines: Vec<Value> = file
        .into_iter()
        .chain(unwritten.into_iter().filter(|l| written.is_none_or(|w| l["seq"].as_u64().is_some_and(|s| s > w))))
        .filter(|v| before.is_none_or(|b| v["seq"].as_u64().is_some_and(|s| s < b)))
        .collect();
    Ok(lines[lines.len().saturating_sub(limit)..].to_vec())
}

/// « Supprimer l'historique ».
pub fn remove(data_dir: &Path, id: &SessionId) -> io::Result<()> {
    match std::fs::remove_file(journal_file(data_dir, id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn sessions_file(data_dir: &Path) -> PathBuf {
    agents_dir(data_dir).join("sessions.json")
}

/// The sessions listed when the IDE last saved them; an unreadable list is none.
pub fn load_sessions(data_dir: &Path) -> Vec<SessionInfo> {
    std::fs::read(sessions_file(data_dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_sessions(data_dir: &Path, sessions: &[SessionInfo]) -> io::Result<()> {
    write_atomic_sync(&sessions_file(data_dir), &serde_json::to_vec_pretty(sessions).map_err(io::Error::other)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::types::ContentBlock;
    use crate::{Role, SessionEvent};

    fn chunk(role: Role, text: &str) -> Entry {
        Entry::Event { event: SessionEvent::Message { role, blocks: vec![ContentBlock::text(text)] } }
    }

    #[test]
    fn roundtrip_and_paging() {
        let data = tempfile::tempdir().unwrap();
        let id = SessionId("s1".into());
        let mut j = Journal::open(data.path(), &id, MAX_BYTES);
        assert_eq!(j.push(&Entry::User { blocks: vec![ContentBlock::text("Bonjour")] }, 1), (0, 0));
        // Chunks of one message share a line, written with the next other entry.
        // Each chunk has its index in the line, the line the count of its chunks (review N1).
        assert_eq!(j.push(&chunk(Role::Agent, "Je "), 2), (1, 0));
        assert_eq!(j.push(&chunk(Role::Agent, "regarde."), 3), (1, 1));
        assert_eq!(j.unwritten()[0]["parts"], 2);
        assert!(page(data.path(), &id, None, 10, Vec::new()).unwrap().len() == 1, "the message is still growing");
        assert_eq!(page(data.path(), &id, None, 10, j.unwritten()).unwrap()[1]["event"]["data"]["blocks"][0]["text"], "Je regarde.", "shown unwritten");
        // Unwritten lines cloned before a flush that wrote them (review N2): not shown twice.
        let snapshot = j.unwritten();
        j.flush().unwrap();
        assert_eq!(page(data.path(), &id, None, 10, snapshot).unwrap().len(), 2, "message line once");
        assert_eq!(j.push(&chunk(Role::Thought, "hmm"), 4), (2, 0));
        assert_eq!(j.push(&Entry::Note { text: "fin".into() }, 5), (3, 0));
        let all = page(data.path(), &id, None, 10, Vec::new()).unwrap();
        assert_eq!(all.iter().map(|v| v["seq"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(all[1]["event"]["data"]["blocks"], json!([{"type": "text", "text": "Je regarde."}]));
        assert_eq!(all[0]["blocks"][0]["text"], "Bonjour");
        assert_eq!(all[3]["at"], 5);

        // Pages go back from `before`, oldest first.
        assert_eq!(page(data.path(), &id, Some(3), 2, Vec::new()).unwrap().iter().map(|v| v["seq"].as_u64().unwrap()).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(page(data.path(), &id, Some(1), 5, Vec::new()).unwrap().len(), 1);
        assert!(page(data.path(), &SessionId("absente".into()), None, 5, Vec::new()).unwrap().is_empty());

        // Reopened (after a restart), it goes on after the last line.
        drop(j);
        let mut j = Journal::open(data.path(), &id, 400);
        assert_eq!(j.push(&Entry::Note { text: "reprise".into() }, 6), (4, 0));
        // Past the cap, the oldest lines are counted in one line.
        for n in 0..10 {
            j.push(&Entry::Note { text: format!("note {n} {}", "x".repeat(40)) }, 7);
        }
        let all = page(data.path(), &id, None, 100, Vec::new()).unwrap();
        let bytes = std::fs::metadata(journal_file(data.path(), &id)).unwrap().len();
        assert!(bytes <= 400, "{bytes}");
        assert_eq!(all[0]["type"], "older");
        let older = all[0]["count"].as_u64().unwrap();
        assert_eq!(older + all.len() as u64 - 1, 15, "every line is either kept or counted");
        assert_eq!(all.last().unwrap()["seq"], 14);
        assert!(all.windows(2).all(|w| w[0]["seq"].as_u64() < w[1]["seq"].as_u64()));
    }
}
