//! What the home decides, apart from how it draws it: what was typed, which projects it finds, where the folders
//! stand, what « Next up » lists, the commits of each day.
use absinthe_core::persist::RecentProject;

/// What the field holds.
#[derive(Debug, PartialEq)]
pub enum Typed {
    /// A Git URL, and the folder it would clone into.
    Clone { url: String, name: String },
    Ssh(String),
    Path(String),
    Words(String),
}

pub fn typed(text: &str) -> Typed {
    let t = text.trim();
    let lower = t.to_lowercase();
    let last = |s: &str| s.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next().unwrap_or_default().trim_end_matches(".git").to_string();
    let drive = matches!(t.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic());
    if ["http://", "https://", "git@", "git://"].iter().any(|p| lower.starts_with(p)) {
        Typed::Clone { url: t.into(), name: last(t) }
    } else if lower.starts_with("ssh://") || lower.starts_with("ssh ") {
        Typed::Ssh(t[if lower.starts_with("ssh://") { 6 } else { 4 }..].trim().split('/').next().unwrap_or_default().into())
    } else if drive || t.starts_with('~') || t.starts_with('/') || t.starts_with("\\\\") {
        Typed::Path(t.into())
    } else {
        Typed::Words(lower)
    }
}

/// 0: no match; higher is closer: the name's start, inside the name, its letters in order, then the rest.
pub fn score(name: &str, others: &[&str], query: &str) -> u8 {
    if query.is_empty() {
        return 1;
    }
    let name = name.to_lowercase();
    if name.starts_with(query) {
        return 5;
    }
    if name.contains(query) {
        return 4;
    }
    let mut letters = name.chars();
    if query.chars().count() > 1 && query.chars().all(|c| letters.any(|n| n == c)) {
        return 3;
    }
    if others.iter().any(|o| o.to_lowercase().contains(query)) { 2 } else { 0 }
}

pub type Group = (Option<String>, Vec<RecentProject>);

/// The folders by name, « no folder » last; in each, the projects by name: every one keeps its place.
pub fn groups(recent: &[RecentProject]) -> Vec<Group> {
    let mut sorted: Vec<&RecentProject> = recent.iter().collect();
    sorted.sort_by_cached_key(|r| (r.folder.is_none(), r.folder.as_ref().map(|f| (f.to_lowercase(), f.clone())), r.name.to_lowercase()));
    let mut out: Vec<Group> = Vec::new();
    for r in sorted {
        match out.last_mut() {
            Some((folder, inside)) if *folder == r.folder => inside.push(r.clone()),
            _ => out.push((r.folder.clone(), vec![r.clone()])),
        }
    }
    out
}

/// Which groups stand in each of `n` columns: in order, then each under the shortest one. `heights`: in rows.
pub fn columns(heights: &[usize], n: usize) -> Vec<Vec<usize>> {
    let mut cols = vec![(0, Vec::new()); n.max(1)];
    for (i, h) in heights.iter().enumerate() {
        // The first of the shortest ones.
        let col = cols.iter_mut().min_by_key(|c| c.0).expect("at least one column");
        col.0 += h + 1;
        col.1.push(i);
    }
    cols.into_iter().map(|c| c.1).collect()
}

/// The highlight after an arrow: `shown` holds the paths of each column, top to bottom. A search goes through them all
/// in a loop (`found`).
pub fn step(shown: &[Vec<String>], at: Option<&str>, dx: isize, dy: isize, found: Option<&[String]>) -> Option<String> {
    if let Some(found) = found {
        let n = found.len() as isize;
        let i = at.and_then(|a| found.iter().position(|p| p == a)).map_or(0, |i| (i as isize + dx + dy).rem_euclid(n.max(1)));
        return found.get(i as usize).cloned();
    }
    let full: Vec<&Vec<String>> = shown.iter().filter(|c| !c.is_empty()).collect();
    let Some((x, y)) = full.iter().enumerate().find_map(|(x, c)| c.iter().position(|p| Some(p.as_str()) == at).map(|y| (x, y))) else {
        return full.first().map(|c| c[0].clone());
    };
    let column = full[(x as isize + dx).clamp(0, full.len() as isize - 1) as usize];
    Some(column[(y as isize + dy).clamp(0, column.len() as isize - 1) as usize].clone())
}

/// Why a project is in « Next up ».
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Why {
    Permission,
    Review(usize),
    Pull(u32),
    Recent,
}

/// Four projects: what waits for the user, then the last opened ones, `start` (the one highlighted at first) apart.
/// `recent` is the most recent first. Never empty when there is a project.
pub fn next_up(recent: &[RecentProject], start: Option<&str>, waiting: impl Fn(&str) -> Option<Why>) -> Vec<(RecentProject, Why)> {
    let mut out: Vec<(RecentProject, Why)> = recent.iter().filter_map(|r| waiting(&r.path).map(|w| (r.clone(), w))).collect();
    out.sort_by_key(|(_, w)| match w {
        Why::Permission => 0,
        Why::Review(_) => 1,
        Why::Pull(_) => 2,
        Why::Recent => 3,
    });
    for r in recent {
        if out.len() < 4 && Some(r.path.as_str()) != start && !out.iter().any(|(o, _)| o.path == r.path) {
            out.push((r.clone(), Why::Recent));
        }
    }
    if out.is_empty() {
        out.extend(recent.first().map(|r| (r.clone(), Why::Recent)));
    }
    out.truncate(4);
    out
}

pub const DAYS: usize = 28;

/// Commits per day, the last one today, from how many days ago each was made.
pub fn per_day(ago: impl IntoIterator<Item = i64>) -> [u32; DAYS] {
    let mut out = [0; DAYS];
    for d in ago {
        if (0..DAYS as i64).contains(&d) {
            out[DAYS - 1 - d as usize] += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, folder: Option<&str>) -> RecentProject {
        RecentProject { path: format!("/{name}"), name: name.into(), opened_at: 0, folder: folder.map(Into::into) }
    }

    #[test]
    fn what_was_typed() {
        assert_eq!(typed("https://github.com/a/web.git"), Typed::Clone { url: "https://github.com/a/web.git".into(), name: "web".into() });
        assert_eq!(typed("git@host:a/web.git"), Typed::Clone { url: "git@host:a/web.git".into(), name: "web".into() });
        assert_eq!(typed("ssh vps"), Typed::Ssh("vps".into()));
        assert_eq!(typed("ssh://vps/srv"), Typed::Ssh("vps".into()));
        assert_eq!(typed(r"D:\DEV\x"), Typed::Path(r"D:\DEV\x".into()));
        assert_eq!(typed("~/x"), Typed::Path("~/x".into()));
        assert_eq!(typed(" Web "), Typed::Words("web".into()));
        assert_eq!(typed("é:"), Typed::Words("é:".into()));
    }

    #[test]
    fn a_closer_match_scores_higher() {
        assert_eq!(score("core-website", &[], "core"), 5);
        assert_eq!(score("core-website", &[], "web"), 4);
        assert_eq!(score("core-website", &[], "cweb"), 3);
        assert_eq!(score("x", &["feat/web"], "web"), 2);
        assert_eq!(score("x", &[], "web"), 0);
    }

    #[test]
    fn folders_then_names() {
        let g = groups(&[p("z", None), p("b", Some("Zed")), p("c", Some("abc")), p("A", Some("Zed"))]);
        let names: Vec<_> = g.iter().map(|(f, i)| (f.as_deref(), i.iter().map(|r| r.name.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(names, [(Some("abc"), vec!["c"]), (Some("Zed"), vec!["A", "b"]), (None, vec!["z"])]);
    }

    #[test]
    fn a_fifth_folder_goes_under_the_shortest() {
        assert_eq!(columns(&[4, 12, 8, 10, 1], 4), [vec![0, 4], vec![1], vec![2], vec![3]]);
    }

    #[test]
    fn arrows() {
        let cols = vec![vec!["a".to_string(), "b".into()], vec![], vec!["c".to_string()]];
        assert_eq!(step(&cols, Some("b"), 1, 0, None).unwrap(), "c");
        assert_eq!(step(&cols, Some("b"), 0, 1, None).unwrap(), "b");
        assert_eq!(step(&cols, None, 0, 1, None).unwrap(), "a");
        let found = ["x".to_string(), "y".into()];
        assert_eq!(step(&cols, Some("y"), 0, 1, Some(&found)).unwrap(), "x");
        assert_eq!(step(&cols, Some("x"), 0, -1, Some(&found)).unwrap(), "y");
        assert_eq!(step(&cols, None, 0, 1, Some(&[])), None);
    }

    #[test]
    fn what_waits_comes_first() {
        let all = [p("a", None), p("b", None), p("c", None)];
        let next = next_up(&all, Some("/a"), |path| (path == "/c").then_some(Why::Pull(2)));
        assert_eq!(next.iter().map(|(r, w)| (r.name.as_str(), *w)).collect::<Vec<_>>(), [("c", Why::Pull(2)), ("b", Why::Recent)]);
        assert_eq!(next_up(&all[..1], Some("/a"), |_| None).len(), 1);
    }

    #[test]
    fn days_end_today() {
        let d = per_day([0, 0, 27, 28, -1]);
        assert_eq!((d[27], d[0], d.iter().sum::<u32>()), (2, 1, 3));
    }
}
