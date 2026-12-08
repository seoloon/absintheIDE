//! Proposals (conception §4.3, §4.4): what the agent changed, computed for each file on three texts — the base (where
//! the copy started), the agent's copy and the user's text (the core's document if open, else the disk). A block the
//! agent changed where the user did not is a proposal; a block both changed differently is a conflict, never applied
//! as is; the same text on both sides is nothing. Pure functions: the caller reads the three texts.
//!
//! Line endings are compared normalized; proposed text is given with the user's line endings. Accept plans are whole
//! lines of the user's text, so `src-tauri` can turn them into a version-pinned `WorkspaceEdit` with positions
//! `{ line, character: 0 }` (preflight F12).

use absinthe_i18n::tr;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use absinthe_core::persist::fingerprint;
use serde::{Deserialize, Serialize};
use similar::{DiffTag, DiffableStr, MergeResolution, TextDiff, TextMerge};

/// Past this, a file is proposed whole (conception §4.3).
const MAX_TEXT: usize = 5 * 1024 * 1024;
/// A NUL byte in this many first bytes: binary.
const BINARY_PROBE: usize = 8 * 1024;
/// Past this, a file's diff gives up and the whole file is one block.
const DIFF_DEADLINE: Duration = Duration::from_millis(200);
/// Line breaks the editor's rope counts (VT, FF, NEL, LS, PS) and the line diff does not: in the user's text, line
/// edits would land on the wrong lines.
const OTHER_BREAKS: [char; 5] = ['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];

/// A proposal's identity: its path, the base text it replaces and the text it proposes. A rejected id stays hidden
/// until the agent changes that block again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct HunkId(pub String);

impl HunkId {
    fn of(path: &str, base: &[u8], proposed: &[u8]) -> HunkId {
        let mut key = format!("{}:{path}{}:", path.len(), base.len()).into_bytes();
        key.extend_from_slice(base);
        key.extend_from_slice(proposed);
        HunkId(fingerprint(&key))
    }
}

/// A block of the agent's changes. Ranges are lines (`0`-based, end excluded); texts end with their line endings, the
/// user's.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub id: HunkId,
    pub base_range: Range<usize>,
    pub user_range: Range<usize>,
    /// What the user has there now (the base text, unless `conflict`).
    pub user_text: String,
    pub agent_text: String,
    /// The user changed this block too.
    pub conflict: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileProposal {
    Text {
        path: String,
        hunks: Vec<Hunk>,
        /// The user's text the hunks were computed on (BOM removed), what an accept plan expects.
        #[serde(skip)]
        user: String,
    },
    /// Whole-file proposals carry one id, for rejection.
    /// `lines`: of a UTF-8 text (0 otherwise), shown as the lines added.
    Created { path: String, bytes: usize, lines: usize, id: HunkId },
    Deleted { path: String, id: HunkId },
    /// Deleted and created with the same content (preflight F10).
    Renamed { from: String, to: String, id: HunkId },
    /// Binary, over 5 MiB, not UTF-8, or a user text with `OTHER_BREAKS` or `\r\r\n`. Sizes in bytes of the user's file and the
    /// agent's, `None` where it does not exist. `conflict`: the user changed the file too; never applied as is.
    Binary { path: String, before: Option<usize>, after: Option<usize>, conflict: bool, id: HunkId },
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    Modified,
    Created,
    Deleted,
    Renamed,
    Binary,
}

/// One line of `AgentChanges` (conception §4.3). Lines added and removed by the agent's blocks; `path` is the new
/// path of a renamed file.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileSummary {
    pub path: String,
    pub status: FileStatus,
    pub added: usize,
    pub removed: usize,
    pub conflicts: usize,
}

/// Replaces the user's `lines` with `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub lines: Range<usize>,
    pub text: String,
}

/// Edits of the user's text `expect`, sorted; applied only if the text is still `expect` (a keystroke since: conflict).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplyPlan {
    pub path: String,
    pub edits: Vec<TextEdit>,
    pub expect: String,
}

impl ApplyPlan {
    /// `text` with the edits applied. Lines are split like the diff splits them (`\n`, `\r\n`, `\r`).
    pub fn apply(&self, text: &str) -> String {
        let lines = text.tokenize_lines();
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for e in &self.edits {
            out.extend(lines[at..e.lines.start].iter().copied());
            out.push_str(&e.text);
            at = e.lines.end;
        }
        out.extend(lines[at..].iter().copied());
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProposalError {
    /// The user changed this block too.
    Conflict(HunkId),
    /// Not in the proposal (it changed since the selection).
    Unknown(HunkId),
    /// Created, deleted, renamed or binary: applied as a file, not as text.
    WholeFile,
}

impl std::fmt::Display for ProposalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ProposalError::Conflict(_) => tr!("rs.agents.proposals.you_also_changed_this_hunk"),
            ProposalError::Unknown(_) => tr!("rs.agents.proposals.the_proposal_changed_since_read"),
            ProposalError::WholeFile => tr!("rs.agents.proposals.this_file_is_taken_as"),
        })
    }
}

impl std::error::Error for ProposalError {}

/// The text of a file, BOM removed, or `None` when it is proposed whole.
fn text(bytes: &[u8]) -> Option<&str> {
    if bytes.len() > MAX_TEXT || bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok().map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
}

/// What is compared: the text with `\n` line endings, or the raw bytes.
fn norm(bytes: &[u8]) -> Cow<'_, [u8]> {
    match text(bytes) {
        Some(t) if t.contains('\r') => Cow::Owned(t.replace("\r\n", "\n").into_bytes()),
        Some(t) => Cow::Borrowed(t.as_bytes()),
        None => Cow::Borrowed(bytes),
    }
}

/// The agent's proposal for one file, `None` when there is nothing to review (untouched, already accepted, the same
/// change on both sides, or rejected). A `None` text: the file does not exist on that side.
pub fn file_proposal(path: &str, base: Option<&[u8]>, agent: Option<&[u8]>, user: Option<&[u8]>, rejected: &HashSet<HunkId>) -> Option<FileProposal> {
    proposal_with(path, base, agent, user, rejected, DIFF_DEADLINE)
}

fn proposal_with(path: &str, base: Option<&[u8]>, agent: Option<&[u8]>, user: Option<&[u8]>, rejected: &HashSet<HunkId>, deadline: Duration) -> Option<FileProposal> {
    let (b, a, u) = (base.map(norm), agent.map(norm), user.map(norm));
    if a == b || a == u {
        return None;
    }
    let path_s = path.to_string();
    let id = HunkId::of(path, b.as_deref().unwrap_or_default(), a.as_deref().unwrap_or_default());
    let whole = |p: FileProposal| (!rejected.contains(&id)).then_some(p);
    if b.is_none() && u.is_none() {
        let lines = agent.and_then(|b| std::str::from_utf8(b).ok()).map_or(0, |t| t.tokenize_lines().len());
        return whole(FileProposal::Created { path: path_s, bytes: agent.map_or(0, <[u8]>::len), lines, id: id.clone() });
    }
    if a.is_none() && u == b {
        return whole(FileProposal::Deleted { path: path_s, id: id.clone() });
    }
    // A missing file is an empty text: a change on the other side then overlaps it, a conflict. `\r\r\n` is two lines,
    // one once `lf` made it `\r\n`: the user's lines would no longer be the lines the edits count.
    let user_text = user.map_or(Some(""), text).filter(|t| !t.contains(OTHER_BREAKS) && !t.contains("\r\r\n"));
    let (Some(bt), Some(at), Some(ut)) = (base.map_or(Some(""), text), agent.map_or(Some(""), text), user_text) else {
        let len = |x: Option<&[u8]>| x.map(<[u8]>::len);
        return whole(FileProposal::Binary { path: path_s, before: len(user), after: len(agent), conflict: u != b, id: id.clone() });
    };
    let lf = |t: &str| t.replace("\r\n", "\n");
    let (bn, an, un) = (lf(bt), lf(at), lf(ut));
    // Only when every line ends so: the core's text is `\n`-only, a stray `\r` there does not make it CRLF.
    let crlf = ut.contains("\r\n") && ut.matches('\n').count() == ut.matches("\r\n").count();
    let ending = |s: String| if crlf { s.replace('\n', "\r\n") } else { s };

    let started = Instant::now();
    let agent_diff = TextDiff::configure().deadline(started + deadline).diff_lines(bn.as_str(), an.as_str());
    let slow = || started.elapsed() >= deadline;
    let late = slow() || {
        let _ = TextDiff::configure().deadline(started + deadline).diff_lines(bn.as_str(), un.as_str());
        slow()
    };
    let hunks: Vec<Hunk> = if late {
        // The diff gave up: the whole file is one block.
        let lines = |t: &str| t.tokenize_lines().len();
        vec![Hunk {
            id: HunkId::of(path, bn.as_bytes(), an.as_bytes()),
            base_range: 0..lines(&bn),
            user_range: 0..lines(&un),
            user_text: ending(un.clone()),
            agent_text: ending(an.clone()),
            conflict: bn != un,
        }]
    } else {
        // The agent's own edits and their ids. A block's id comes from them, so a user edit that joins the block (a
        // conflict) keeps it, and a rejection holds until the agent changes that block again.
        let edits: Vec<(Range<usize>, HunkId)> = agent_diff
            .ops()
            .iter()
            .filter(|op| op.tag() != DiffTag::Equal)
            .map(|op| {
                let base_text: String = op.old_range().filter_map(|i| agent_diff.old_slice(i)).collect();
                let agent_text: String = op.new_range().filter_map(|i| agent_diff.new_slice(i)).collect();
                (op.old_range(), HunkId::of(path, base_text.as_bytes(), agent_text.as_bytes()))
            })
            .collect();
        // The user is "ours", the agent "theirs": a region only the agent changed is a proposal.
        let merge = TextMerge::from_lines(bn.as_str(), un.as_str(), an.as_str());
        merge
            .regions()
            .iter()
            .filter(|r| matches!(r.resolution(), MergeResolution::Theirs | MergeResolution::Conflict))
            .filter_map(|r| {
                let range = r.base_range();
                let inside: Vec<&HunkId> = edits.iter().filter(|(e, _)| range.start <= e.start && e.end <= range.end).map(|(_, id)| id).collect();
                if !inside.is_empty() && inside.iter().all(|id| rejected.contains(*id)) {
                    return None;
                }
                let agent_text: String = r.theirs_range().filter_map(|i| merge.theirs_line(i)).collect();
                let id = match inside[..] {
                    [one] => one.clone(),
                    [] => HunkId::of(path, range.clone().filter_map(|i| merge.base_line(i)).collect::<String>().as_bytes(), agent_text.as_bytes()),
                    _ => HunkId::of(path, inside.iter().map(|id| id.0.as_str()).collect::<String>().as_bytes(), b""),
                };
                Some(Hunk {
                    id,
                    base_range: r.base_range(),
                    user_range: r.ours_range(),
                    user_text: ending(r.ours_range().filter_map(|i| merge.ours_line(i)).collect()),
                    agent_text: ending(agent_text),
                    conflict: r.is_conflict(),
                })
            })
            .collect()
    };
    let hunks: Vec<Hunk> = hunks.into_iter().filter(|h| !rejected.contains(&h.id)).collect();
    (!hunks.is_empty()).then(|| FileProposal::Text { path: path_s, hunks, user: ut.to_string() })
}

/// One file's `(path, base, agent, user)`, as `file_proposal` takes them.
pub type FileTexts<'a> = (&'a str, Option<&'a [u8]>, Option<&'a [u8]>, Option<&'a [u8]>);

/// The proposals of a list of files, where a deleted file and a created one with the same content are one rename.
pub fn file_proposals(files: &[FileTexts<'_>], rejected: &HashSet<HunkId>) -> Vec<FileProposal> {
    let mut out = Vec::new();
    // By content: the deleted files' base, the created files' text.
    let mut deleted: HashMap<Cow<'_, [u8]>, usize> = HashMap::new();
    let mut created = Vec::new();
    for &(path, base, agent, user) in files {
        let Some(p) = file_proposal(path, base, agent, user, rejected) else { continue };
        match &p {
            FileProposal::Deleted { .. } => _ = deleted.entry(norm(base.unwrap_or_default())).or_insert(out.len()),
            FileProposal::Created { .. } => created.push((out.len(), norm(agent.unwrap_or_default()))),
            _ => {}
        }
        out.push(p);
    }
    let mut gone = HashSet::new();
    for (c, content) in created {
        let Some(d) = deleted.remove(&content) else { continue };
        let (FileProposal::Deleted { path: from, .. }, FileProposal::Created { path: to, .. }) = (&out[d], &out[c]) else { unreachable!() };
        let id = HunkId::of(&format!("{from}
{to}"), &content, &content);
        let renamed = FileProposal::Renamed { from: from.clone(), to: to.clone(), id };
        gone.insert(c);
        if rejected.contains(proposal_id(&renamed).unwrap()) {
            gone.insert(d);
        } else {
            out[d] = renamed;
        }
    }
    out.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, p)| p).collect()
}

/// The id of a whole-file proposal (`None` for a text: its hunks have theirs).
pub fn proposal_id(p: &FileProposal) -> Option<&HunkId> {
    match p {
        FileProposal::Text { .. } => None,
        FileProposal::Created { id, .. } | FileProposal::Deleted { id, .. } | FileProposal::Renamed { id, .. } | FileProposal::Binary { id, .. } => Some(id),
    }
}

pub fn summary(p: &FileProposal) -> FileSummary {
    let s = |path: &String, status| FileSummary { path: path.clone(), status, added: 0, removed: 0, conflicts: 0 };
    match p {
        FileProposal::Text { path, hunks, .. } => FileSummary {
            added: hunks.iter().map(|h| h.agent_text.tokenize_lines().len()).sum(),
            removed: hunks.iter().map(|h| h.user_range.len()).sum(),
            conflicts: hunks.iter().filter(|h| h.conflict).count(),
            ..s(path, FileStatus::Modified)
        },
        FileProposal::Created { path, lines, .. } => FileSummary { added: *lines, ..s(path, FileStatus::Created) },
        FileProposal::Deleted { path, .. } => s(path, FileStatus::Deleted),
        FileProposal::Renamed { to, .. } => s(to, FileStatus::Renamed),
        FileProposal::Binary { path, conflict, .. } => FileSummary { conflicts: usize::from(*conflict), ..s(path, FileStatus::Binary) },
    }
}

/// The plan that accepts these blocks of `p`. A conflict is never accepted as is. Blocks with the same id (the same
/// change of the same text) are accepted together, as they are rejected together.
pub fn plan_accept(p: &FileProposal, hunks: &[HunkId]) -> Result<ApplyPlan, ProposalError> {
    plan(p, hunks, false)
}

/// « Prendre celle de l'agent »: `plan_accept` with the conflicts taken too (the agent's text over the user's), once
/// the user confirmed what it replaces.
pub fn plan_take_agent(p: &FileProposal, hunks: &[HunkId]) -> Result<ApplyPlan, ProposalError> {
    plan(p, hunks, true)
}

fn plan(p: &FileProposal, hunks: &[HunkId], force: bool) -> Result<ApplyPlan, ProposalError> {
    let FileProposal::Text { path, hunks: all, user } = p else { return Err(ProposalError::WholeFile) };
    if let Some(id) = hunks.iter().find(|id| !all.iter().any(|h| &h.id == *id)) {
        return Err(ProposalError::Unknown(id.clone()));
    }
    // `all` is in the text's order.
    let edits = all
        .iter()
        .filter(|h| hunks.contains(&h.id))
        .map(|h| match h.conflict && !force {
            true => Err(ProposalError::Conflict(h.id.clone())),
            false => Ok(TextEdit { lines: h.user_range.clone(), text: h.agent_text.clone() }),
        })
        .collect::<Result<_, _>>()?;
    Ok(ApplyPlan { path: path.clone(), edits, expect: user.clone() })
}

/// The plan that puts back the text `applied` replaced, or `None` when an accepted block, or a line next to it, no
/// longer reads the same at the same place in `current`.
pub fn plan_undo(applied: &ApplyPlan, current: &str) -> Option<ApplyPlan> {
    if current.contains(OTHER_BREAKS) {
        return None;
    }
    let before = applied.expect.tokenize_lines();
    let after = applied.apply(&applied.expect);
    let after = after.tokenize_lines();
    let now = current.tokenize_lines();
    let mut shift = 0isize;
    let mut edits = Vec::with_capacity(applied.edits.len());
    for e in &applied.edits {
        let start = e.lines.start.checked_add_signed(shift)?;
        let lines = start..start + e.text.tokenize_lines().len();
        let (lo, hi) = (lines.start.saturating_sub(1), (lines.end + 1).min(after.len()));
        if now.get(lo..hi)? != &after[lo..hi] {
            return None;
        }
        shift += lines.len() as isize - e.lines.len() as isize;
        edits.push(TextEdit { lines, text: before[e.lines.clone()].concat() });
    }
    Some(ApplyPlan { path: applied.path.clone(), edits, expect: current.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_past_its_deadline_proposes_the_whole_file() {
        let p = proposal_with("x", Some(b"a\nb\n"), Some(b"a\nB\n"), Some(b"a\nb\n"), &HashSet::new(), Duration::ZERO).unwrap();
        let FileProposal::Text { hunks, .. } = &p else { panic!("{p:?}") };
        assert_eq!(hunks.len(), 1);
        assert_eq!((hunks[0].base_range.clone(), hunks[0].user_range.clone(), hunks[0].conflict), (0..2, 0..2, false));
        assert_eq!(hunks[0].agent_text, "a\nB\n");
    }

    #[test]
    fn a_file_the_user_made_since_is_no_longer_the_created_proposal() {
        // `proposals_apply` looks the whole-file id up again just before writing.
        let created = file_proposal("n", None, Some(b"agent\n"), None, &HashSet::new()).unwrap();
        let now = file_proposal("n", None, Some(b"agent\n"), Some(b"mine\n"), &HashSet::new()).unwrap();
        assert!(proposal_id(&created).is_some() && proposal_id(&now) != proposal_id(&created), "{now:?}");
    }

    #[test]
    fn stray_carriage_returns_never_shift_or_change_the_lines() {
        // `\r\r\n`: two lines that `lf` would make one, so the block would land on the line above.
        let p = file_proposal("x", Some(b"a\r\r\nb\n"), Some(b"a\r\r\nB\n"), Some(b"a\r\r\nb\n"), &HashSet::new()).unwrap();
        assert!(matches!(p, FileProposal::Binary { conflict: false, .. }), "{p:?}");
        // The core's text of a file with a stray `\r` before a CRLF: its lines stay `\n`.
        let p = file_proposal("x", Some(b"a\r\nb\nc\n"), Some(b"a\r\nb\nC\n"), Some(b"a\r\nb\nc\n"), &HashSet::new()).unwrap();
        let FileProposal::Text { hunks, .. } = &p else { panic!("{p:?}") };
        assert_eq!((hunks[0].user_range.clone(), hunks[0].agent_text.as_str()), (2..3, "C\n"));
        // A CRLF file keeps its endings.
        let p = file_proposal("x", Some(b"a\r\nb\r\n"), Some(b"a\r\nB\r\n"), Some(b"a\r\nb\r\n"), &HashSet::new()).unwrap();
        let FileProposal::Text { hunks, .. } = &p else { panic!("{p:?}") };
        assert_eq!(hunks[0].agent_text, "B\r\n");
    }
}
