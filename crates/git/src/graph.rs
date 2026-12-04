//! The history graph (conception §2.7), computed in the core: one lane per line of descent, free lanes reused, a
//! color per branch kept down its whole lane. Pages of `git log` continue the layout through `LayoutState`.
//!
//! A row's edges are the lines drawn between the previous row (`from_lane`) and this one (`to_lane`): the commit dot
//! sits on `lane`.

use serde::Serialize;

use crate::log::Commit;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub lane: usize,
    /// Index into the UI's palette (modulo its size).
    pub color: usize,
    pub edges: Vec<Edge>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub from_lane: usize,
    pub to_lane: usize,
    pub kind: EdgeKind,
    /// The color of the lane it draws (a merge's: its parent's lane).
    pub color: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EdgeKind {
    /// A lane going on.
    Straight,
    /// From a merge commit to one of its other parents.
    Merge,
    /// A lane joining the commit it forked from.
    Branch,
}

/// Where the layout stands after a page.
#[derive(Clone, Debug, Default)]
pub struct LayoutState {
    /// The commit each lane waits for, below the last row.
    lanes: Vec<Option<Lane>>,
    /// The lines leaving the last row.
    lines: Vec<Line>,
    next_color: usize,
}

#[derive(Clone, Debug)]
struct Lane {
    oid: String,
    color: usize,
}

/// From column `from` of the last row toward lane `slot` (or the commit that lane waits for).
#[derive(Clone, Copy, Debug)]
struct Line {
    from: usize,
    slot: usize,
    kind: EdgeKind,
    color: usize,
}

/// `commits` in `git log --topo-order` order.
pub fn layout(commits: &[Commit]) -> Vec<GraphRow> {
    layout_continue(&mut LayoutState::default(), commits)
}

/// The next page of the same log.
pub fn layout_continue(state: &mut LayoutState, commits: &[Commit]) -> Vec<GraphRow> {
    commits.iter().map(|c| state.row(c)).collect()
}

impl LayoutState {
    fn row(&mut self, commit: &Commit) -> GraphRow {
        let waits = |l: &Option<Lane>| l.as_ref().is_some_and(|l| l.oid == commit.oid);
        // The leftmost lane waiting for it; none: a branch tip, in a free lane with a color of its own.
        let (lane, color) = match self.lanes.iter().position(waits) {
            Some(i) => (i, self.lanes[i].as_ref().map_or(0, |l| l.color)),
            None => (self.free(), self.new_color()),
        };
        let mut edges: Vec<Edge> = self
            .lines
            .iter()
            .map(|l| {
                let to_lane = if waits(&self.lanes[l.slot]) { lane } else { l.slot };
                let kind = if l.kind == EdgeKind::Straight && to_lane != l.from { EdgeKind::Branch } else { l.kind };
                Edge { from_lane: l.from, to_lane, kind, color: l.color }
            })
            .collect();
        edges.sort_by_key(|e| (e.from_lane, e.to_lane));

        for l in &mut self.lanes {
            if waits(l) {
                *l = None;
            }
        }
        let mut lines: Vec<Line> = (0..self.lanes.len()).filter_map(|i| Some(Line { from: i, slot: i, kind: EdgeKind::Straight, color: self.lanes[i].as_ref()?.color })).collect();
        for (n, parent) in commit.parents.iter().enumerate() {
            let waiting = self.lanes.iter().position(|l| l.as_ref().is_some_and(|l| &l.oid == parent));
            let slot = match (n, waiting) {
                // The first parent goes on in this lane and color, even if another lane waits for it too (they
                // join when it comes).
                (0, _) => lane,
                (_, Some(slot)) => {
                    let color = self.lanes[slot].as_ref().map_or(0, |l| l.color);
                    lines.push(Line { from: lane, slot, kind: EdgeKind::Merge, color });
                    continue;
                }
                (_, None) => self.free(),
            };
            let color = if n == 0 { color } else { self.new_color() };
            self.lanes[slot] = Some(Lane { oid: parent.clone(), color });
            lines.push(Line { from: lane, slot, kind: if n == 0 { EdgeKind::Straight } else { EdgeKind::Merge }, color });
        }
        self.lines = lines;
        GraphRow { lane, color, edges }
    }

    /// The leftmost free lane.
    fn free(&mut self) -> usize {
        self.lanes.iter().position(Option::is_none).unwrap_or_else(|| {
            self.lanes.push(None);
            self.lanes.len() - 1
        })
    }

    fn new_color(&mut self) -> usize {
        self.next_color += 1;
        self.next_color - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commits(graph: &[(&str, &[&str])]) -> Vec<Commit> {
        graph
            .iter()
            .map(|(oid, parents)| Commit {
                oid: (*oid).into(),
                parents: parents.iter().map(|p| (*p).into()).collect(),
                author: String::new(),
                email: String::new(),
                time: 0,
                refs: vec![],
                subject: String::new(),
            })
            .collect()
    }

    fn edge(from_lane: usize, to_lane: usize, kind: EdgeKind, color: usize) -> Edge {
        Edge { from_lane, to_lane, kind, color }
    }

    /// M merges B into A; both fork from R.
    #[test]
    fn merge_and_branch_lanes() {
        let rows = layout(&commits(&[("M", &["A", "B"]), ("A", &["R"]), ("B", &["R"]), ("R", &[])]));
        let lanes: Vec<_> = rows.iter().map(|r| (r.lane, r.color)).collect();
        assert_eq!(lanes, [(0, 0), (0, 0), (1, 1), (0, 0)]);
        assert_eq!(rows[0].edges, []);
        assert_eq!(rows[1].edges, [edge(0, 0, EdgeKind::Straight, 0), edge(0, 1, EdgeKind::Merge, 1)]);
        assert_eq!(rows[2].edges, [edge(0, 0, EdgeKind::Straight, 0), edge(1, 1, EdgeKind::Straight, 1)]);
        assert_eq!(rows[3].edges, [edge(0, 0, EdgeKind::Straight, 0), edge(1, 0, EdgeKind::Branch, 1)]);
    }

    /// Once B's lane joined R, the tip T (another branch, listed with « Toutes les branches ») takes the freed lane,
    /// with a color of its own; split in two pages, the layout is the same.
    #[test]
    fn lanes_are_reused_after_merge() {
        let history = commits(&[("M", &["A", "B"]), ("A", &["R"]), ("B", &["R"]), ("R", &["S"]), ("T", &["S"]), ("S", &[])]);
        let rows = layout(&history);
        let lanes: Vec<_> = rows.iter().map(|r| (r.lane, r.color)).collect();
        assert_eq!(lanes, [(0, 0), (0, 0), (1, 1), (0, 0), (1, 2), (0, 0)]);
        assert_eq!(rows[4].edges, [edge(0, 0, EdgeKind::Straight, 0)]);
        assert_eq!(rows[5].edges, [edge(0, 0, EdgeKind::Straight, 0), edge(1, 0, EdgeKind::Branch, 2)]);

        let mut state = LayoutState::default();
        let mut paged = layout_continue(&mut state, &history[..3]);
        paged.extend(layout_continue(&mut state, &history[3..]));
        assert_eq!(paged, rows);
    }
}
