//! Proposals (conception §4.3, §4.4): each file compared on three texts (base, agent, user), conflicts, rejections
//! remembered, the accept plan and its undo. Pure functions: no copy, no disk.

use std::collections::HashSet;
use std::time::Instant;

use absinthe_agents::proposals::*;

const BASE: &str = "a\nb\nc\nd\ne\n";

fn text(path: &str, base: &str, agent: &str, user: &str, rejected: &HashSet<HunkId>) -> Option<FileProposal> {
    file_proposal(path, Some(base.as_bytes()), Some(agent.as_bytes()), Some(user.as_bytes()), rejected)
}

fn hunks(p: &FileProposal) -> &[Hunk] {
    match p {
        FileProposal::Text { hunks, .. } => hunks,
        other => panic!("not a text proposal: {other:?}"),
    }
}

fn ids(p: &FileProposal) -> Vec<HunkId> {
    hunks(p).iter().map(|h| h.id.clone()).collect()
}

#[test]
fn agent_only_change_is_proposed() {
    // The agent changes `b`; the user added a line on top and changed `e`, far from it.
    let p = text("src/x.rs", BASE, "a\nB\nc\nd\ne\n", "z\na\nb\nc\nd\nE\n", &HashSet::new()).unwrap();
    let h = hunks(&p);
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!((h[0].base_range.clone(), h[0].user_range.clone()), (1..2, 2..3));
    assert_eq!((h[0].user_text.as_str(), h[0].agent_text.as_str()), ("b\n", "B\n"));
    assert!(!h[0].conflict);
    let s = summary(&p);
    assert_eq!((s.path.as_str(), s.status, s.added, s.removed, s.conflicts), ("src/x.rs", FileStatus::Modified, 1, 1, 0));

    // The agent's insertion is placed in the user's text, after the user's own top line.
    let plan = plan_accept(&p, &ids(&p)).unwrap();
    assert_eq!(plan.apply(&plan.expect), "z\na\nB\nc\nd\nE\n");
}

#[test]
fn same_region_changed_by_both_is_conflict() {
    let p = text("x", BASE, "a\nB\nc\nd\ne\n", "a\nX\nc\nd\ne\n", &HashSet::new()).unwrap();
    let h = hunks(&p);
    assert_eq!(h.len(), 1);
    assert!(h[0].conflict);
    assert_eq!((h[0].user_text.as_str(), h[0].agent_text.as_str()), ("X\n", "B\n"));
    assert_eq!(summary(&p).conflicts, 1);
    // Never applied as is.
    assert_eq!(plan_accept(&p, &ids(&p)), Err(ProposalError::Conflict(h[0].id.clone())));
    // « Prendre celle de l'agent » (the user confirmed what it replaces): the agent's text over the user's.
    let forced = plan_take_agent(&p, &ids(&p)).unwrap();
    assert_eq!(forced.apply(&forced.expect), "a\nB\nc\nd\ne\n");

    // Next to each other (no unchanged line between): a conflict too, as in Git.
    let p = text("x", BASE, "a\nB\nc\nd\ne\n", "a\nb\nC\nd\ne\n", &HashSet::new()).unwrap();
    assert!(hunks(&p).iter().all(|h| h.conflict), "{p:?}");
    // One change of the agent, one of the user, an unchanged line between them: no conflict.
    let p = text("x", BASE, "a\nB\nc\nd\ne\n", "a\nb\nc\nD\ne\n", &HashSet::new()).unwrap();
    assert!(!hunks(&p)[0].conflict);
}

#[test]
fn same_text_on_both_sides_is_not_proposed() {
    let none = HashSet::new();
    // The same correction on both sides, or an accepted proposal: nothing.
    assert_eq!(text("x", BASE, "a\nB\nc\nd\ne\n", "a\nB\nc\nd\ne\n", &none), None);
    // Same lines, other line endings.
    assert_eq!(text("x", BASE, "a\nB\nc\nd\ne\n", "a\r\nB\r\nc\r\nd\r\ne\r\n", &none), None);
    // The agent only rewrote the line endings.
    assert_eq!(text("x", BASE, "a\r\nb\r\nc\r\nd\r\ne\r\n", "a\nb\nX\nd\ne\n", &none), None);
    // Agent and user made the same change, the user one more elsewhere: nothing left to propose.
    assert_eq!(text("x", BASE, "a\nB\nc\nd\ne\n", "a\nB\nc\nd\nE\n", &none), None);
    // Untouched by the agent.
    assert_eq!(text("x", BASE, BASE, "changed\n", &none), None);
    assert_eq!(file_proposal("x", None, None, Some(b"user's own file"), &none), None);
}

#[test]
fn rejected_hunk_hidden_until_agent_changes_it_again() {
    let agent = "a\nB\nc\nd\nE\n";
    let p = text("x", BASE, agent, BASE, &HashSet::new()).unwrap();
    assert_eq!(hunks(&p).len(), 2);
    let rejected: HashSet<HunkId> = [hunks(&p)[0].id.clone()].into();

    // The rejected block is hidden; the other stays.
    let p = text("x", BASE, agent, BASE, &rejected).unwrap();
    assert_eq!(hunks(&p).len(), 1);
    assert_eq!(hunks(&p)[0].agent_text, "E\n");
    // Still hidden after the user edits elsewhere.
    let p = text("x", BASE, agent, "top\na\nb\nc\nd\ne\n", &rejected).unwrap();
    assert_eq!(hunks(&p).len(), 1);
    // Still hidden after the user edits the line right after it (the block now touches the user's change).
    let p = text("x", BASE, agent, "a\nb\nC\nd\ne\n", &rejected).unwrap();
    assert_eq!(hunks(&p).len(), 1, "{p:?}");
    assert_eq!(hunks(&p)[0].agent_text, "E\n");
    // A rejected conflict stays hidden when the user goes on editing next to it.
    let p = text("x", BASE, agent, "a\nX\nc\nd\ne\n", &HashSet::new()).unwrap();
    assert!(hunks(&p)[0].conflict);
    let conflict: HashSet<HunkId> = [hunks(&p)[0].id.clone()].into();
    let p = text("x", BASE, agent, "a\nX\nC\nd\ne\n", &conflict).unwrap();
    assert_eq!(hunks(&p).len(), 1, "{p:?}");
    assert_eq!(hunks(&p)[0].agent_text, "E\n");
    // Every block rejected: no proposal at all.
    let all: HashSet<HunkId> = ids(&text("x", BASE, agent, BASE, &HashSet::new()).unwrap()).into_iter().collect();
    assert_eq!(text("x", BASE, agent, BASE, &all), None);
    // The same block in another file is another proposal.
    assert_eq!(hunks(&text("y", BASE, agent, BASE, &rejected).unwrap()).len(), 2);

    // The agent changes the rejected block again: it is back.
    let p = text("x", BASE, "a\nBB\nc\nd\nE\n", BASE, &rejected).unwrap();
    assert_eq!(hunks(&p).len(), 2);
    assert_eq!(hunks(&p)[0].agent_text, "BB\n");
}

#[test]
fn created_deleted_binary_files() {
    let none = HashSet::new();
    let p = file_proposal("new.rs", None, Some(b"fn main() {}\n"), None, &none).unwrap();
    assert!(matches!(&p, FileProposal::Created { path, bytes: 13, .. } if path == "new.rs"), "{p:?}");
    assert_eq!((summary(&p).status, summary(&p).added), (FileStatus::Created, 1));
    assert_eq!(plan_accept(&p, &[]), Err(ProposalError::WholeFile));

    let p = file_proposal("old.rs", Some(b"x\n"), None, Some(b"x\r\n"), &none).unwrap();
    assert!(matches!(&p, FileProposal::Deleted { path, .. } if path == "old.rs"), "{p:?}");
    assert_eq!(summary(&p).status, FileStatus::Deleted);

    // Deleted by the agent, changed by the user: a conflict, never a silent deletion.
    let p = file_proposal("old.rs", Some(b"x\n"), None, Some(b"y\n"), &none).unwrap();
    assert!(hunks(&p).iter().all(|h| h.conflict) && !hunks(&p).is_empty());

    // A NUL byte in the first 8 KiB: whole file.
    let p = file_proposal("logo.png", Some(b"\x89PNG\0a"), Some(b"\x89PNG\0bb"), Some(b"\x89PNG\0a"), &none).unwrap();
    assert!(matches!(&p, FileProposal::Binary { before: Some(6), after: Some(7), conflict: false, .. }), "{p:?}");
    assert_eq!((summary(&p).status, summary(&p).conflicts), (FileStatus::Binary, 0));
    // Changed on both sides, deleted by the user, or deleted by the agent after the user changed it: a conflict.
    let p = file_proposal("logo.png", Some(b"\x89PNG\0a"), Some(b"\x89PNG\0bb"), Some(b"\x89PNG\0c"), &none).unwrap();
    assert!(matches!(&p, FileProposal::Binary { conflict: true, .. }), "{p:?}");
    assert_eq!(summary(&p).conflicts, 1);
    let p = file_proposal("logo.png", Some(b"\x89PNG\0a"), Some(b"\x89PNG\0bb"), None, &none).unwrap();
    assert!(matches!(&p, FileProposal::Binary { before: None, conflict: true, .. }), "{p:?}");
    let p = file_proposal("logo.png", Some(b"\x89PNG\0a"), None, Some(b"\x89PNG\0c"), &none).unwrap();
    assert!(matches!(&p, FileProposal::Binary { after: None, conflict: true, .. }), "{p:?}");
    // Over 5 MiB: whole file.
    let big = "line\n".repeat(1_100_000);
    let p = file_proposal("big.txt", Some(big.as_bytes()), Some(format!("{big}more\n").as_bytes()), Some(big.as_bytes()), &none).unwrap();
    assert!(matches!(p, FileProposal::Binary { .. }), "{p:?}");

    // A whole-file proposal, once rejected, stays hidden until the agent changes the file again.
    let p = file_proposal("new.rs", None, Some(b"fn main() {}\n"), None, &none).unwrap();
    let rejected: HashSet<HunkId> = [proposal_id(&p).unwrap().clone()].into();
    assert_eq!(file_proposal("new.rs", None, Some(b"fn main() {}\n"), None, &rejected), None);
    assert!(file_proposal("new.rs", None, Some(b"fn main() { run() }\n"), None, &rejected).is_some());

    // Renamed: deleted and created with the same content (line endings aside).
    let files: [FileTexts; 3] = [
        ("src/a.rs", Some(b"one\ntwo\n"), None, Some(b"one\ntwo\n")),
        ("src/b.rs", None, Some(b"one\r\ntwo\r\n"), None),
        ("src/c.rs", None, Some(b"other\n"), None),
    ];
    let ps = file_proposals(&files, &none);
    assert_eq!(ps.len(), 2, "{ps:?}");
    assert!(ps.iter().any(|p| matches!(p, FileProposal::Renamed { from, to, .. } if from == "src/a.rs" && to == "src/b.rs")), "{ps:?}");
    assert!(ps.iter().any(|p| matches!(p, FileProposal::Created { path, .. } if path == "src/c.rs")));
    let renamed = ps.iter().find(|p| matches!(p, FileProposal::Renamed { .. })).unwrap();
    assert_eq!(summary(renamed).status, FileStatus::Renamed);
    let rejected: HashSet<HunkId> = [proposal_id(renamed).unwrap().clone()].into();
    assert_eq!(file_proposals(&files, &rejected).len(), 1);
}

#[test]
fn other_line_breaks_proposed_whole() {
    // The editor (ropey) also breaks lines on VT, FF, NEL, LS and PS, the line diff does not: line edits would land
    // on the wrong lines, so such a user file is proposed whole.
    for brk in ["\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}"] {
        let user = format!("a{brk}x\nb\nc\nd\ne\n");
        let p = text("x.c", &user, &user.replace("c\n", "C\n"), &user, &HashSet::new()).unwrap();
        assert!(matches!(p, FileProposal::Binary { conflict: false, .. }), "{brk:?}: {p:?}");
    }
    // In the agent's text only: the user's line numbers stay right.
    assert!(matches!(text("x", BASE, "a\nB\u{c}\nc\nd\ne\n", BASE, &HashSet::new()), Some(FileProposal::Text { .. })));
    // An undo on such a text is refused.
    let p = text("x", BASE, "a\nB\nc\nd\ne\n", BASE, &HashSet::new()).unwrap();
    let plan = plan_accept(&p, &ids(&p)).unwrap();
    assert_eq!(plan_undo(&plan, "a\nB\nc\nd\ne\u{c}\n"), None);
}

#[test]
fn crlf_user_file_keeps_crlf() {
    // Base and agent in LF (the agent's tools write LF), the user's file in CRLF.
    let p = text("x", BASE, "a\nB\nnew\nc\nd\ne\n", "a\r\nb\r\nc\r\nd\r\ne\r\n", &HashSet::new()).unwrap();
    let h = hunks(&p);
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].agent_text, "B\r\nnew\r\n");
    let plan = plan_accept(&p, &ids(&p)).unwrap();
    assert_eq!(plan.expect, "a\r\nb\r\nc\r\nd\r\ne\r\n");
    assert_eq!(plan.apply(&plan.expect), "a\r\nB\r\nnew\r\nc\r\nd\r\ne\r\n");

    // An LF file stays LF.
    let p = text("x", BASE, "a\r\nB\r\nc\r\nd\r\ne\r\n", BASE, &HashSet::new()).unwrap();
    assert_eq!(hunks(&p)[0].agent_text, "B\n");
}

#[test]
fn accept_plan_then_undo() {
    let agent = "a\nB\nc\nd\ne\nf\n";
    let p = text("x", BASE, agent, BASE, &HashSet::new()).unwrap();
    assert_eq!(hunks(&p).len(), 2);
    let plan = plan_accept(&p, &ids(&p)).unwrap();
    assert_eq!(plan.path, "x");
    // Whole lines of the user's text.
    assert_eq!(plan.edits, vec![TextEdit { lines: 1..2, text: "B\n".into() }, TextEdit { lines: 5..5, text: "f\n".into() }]);
    let applied = plan.apply(&plan.expect);
    assert_eq!(applied, agent);
    // Accepted: nothing left to propose.
    assert_eq!(text("x", BASE, agent, &applied, &HashSet::new()), None);

    let undo = plan_undo(&plan, &applied).unwrap();
    assert_eq!(undo.expect, applied);
    assert_eq!(undo.apply(&applied), BASE);

    // Only one block, of two.
    let one = plan_accept(&p, &ids(&p)[1..]).unwrap();
    assert_eq!(one.apply(BASE), "a\nb\nc\nd\ne\nf\n");
    // The same change of the same text twice: one id, both blocks accepted together.
    let p = text("x", "x\na\nx\n", "y\na\ny\n", "x\na\nx\n", &HashSet::new()).unwrap();
    assert_eq!(hunks(&p).len(), 2);
    assert_eq!(plan_accept(&p, &ids(&p)[..1]).unwrap().apply("x\na\nx\n"), "y\na\ny\n");
    // An id that is not in the proposal (stale selection) is refused.
    let other = ids(&text("y", BASE, agent, BASE, &HashSet::new()).unwrap());
    assert_eq!(plan_accept(&p, &other[..1]), Err(ProposalError::Unknown(other[0].clone())));
}

#[test]
fn undo_refused_when_region_moved() {
    let agent = "a\nB\nc\nd\ne\n";
    let p = text("x", BASE, agent, BASE, &HashSet::new()).unwrap();
    let plan = plan_accept(&p, &ids(&p)).unwrap();
    let applied = plan.apply(BASE);

    // A line added above: the accepted block moved.
    assert_eq!(plan_undo(&plan, &format!("top\n{applied}")), None);
    // The accepted block itself edited.
    assert_eq!(plan_undo(&plan, "a\nBX\nc\nd\ne\n"), None);
    // An edit further down does not move it: the undo keeps that edit.
    let undo = plan_undo(&plan, "a\nB\nc\nd\nE\n").unwrap();
    assert_eq!(undo.apply("a\nB\nc\nd\nE\n"), "a\nb\nc\nd\nE\n");
}

/// Budgets of conception §11, measured in release by Task 11 (preflight F11):
/// `cargo test --release -p absinthe-agents --test proposals -- --ignored --nocapture`.
#[test]
#[ignore]
fn bench_list_and_large_file() {
    let file: String = (0..100).map(|i| format!("fn line_{i}() {{ let value = {i}; }}\n")).collect();
    let agent = file.replace("value = 50;", "value = 5000;");
    let files: Vec<(String, String)> = (0..200).map(|i| (format!("src/f{i}.rs"), agent.clone())).collect();
    let input: Vec<FileTexts> =
        files.iter().map(|(p, a)| (p.as_str(), Some(file.as_bytes()), Some(a.as_bytes()), Some(file.as_bytes()))).collect();
    let t = Instant::now();
    let list: Vec<FileSummary> = file_proposals(&input, &HashSet::new()).iter().map(summary).collect();
    let list_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(list.len(), 200);

    let big: String = (0..10_000).map(|i| format!("    let value_{i} = compute({i});\n")).collect();
    let big_agent = big.replace("compute(5000)", "compute(5000) + 1").replace("compute(9000)", "compute(9001)");
    let t = Instant::now();
    let p = file_proposal("big.rs", Some(big.as_bytes()), Some(big_agent.as_bytes()), Some(big.as_bytes()), &HashSet::new()).unwrap();
    let big_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(hunks(&p).len(), 2);

    println!("200 changed files: {list_ms:.1} ms (budget 300); 10,000-line file: {big_ms:.1} ms (budget 100)");
    assert!(list_ms < 300.0 && big_ms < 100.0);
}
