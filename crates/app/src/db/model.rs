//! The pure part of the databases UI (`dbModel.ts`, `gridModel.ts`, `sqlCompletion.ts`): a connection's badges, the
//! explorer's flat rows, what a result cell shows and copies, the local sort, and the SQL completion from the schema.
use std::collections::{BTreeMap, HashMap, HashSet};

use absinthe_db::driver::{Node, NodeKind};
use absinthe_db::profile::{Engine, Profile};
use absinthe_db::result::{Cell, Column, Row};
use absinthe_i18n::tr;

pub const ENGINES: [Engine; 5] = [Engine::Postgres, Engine::Mysql, Engine::Mariadb, Engine::Sqlite, Engine::Redis];

pub fn engine_label(e: Engine) -> &'static str {
    match e {
        Engine::Postgres => "PostgreSQL",
        Engine::Mysql => "MySQL",
        Engine::Mariadb => "MariaDB",
        Engine::Sqlite => "SQLite",
        Engine::Redis => "Redis",
    }
}

fn engine_badge(e: Engine) -> &'static str {
    match e {
        Engine::Postgres => "PG",
        Engine::Mysql => "MYSQL",
        Engine::Mariadb => "MARIADB",
        Engine::Sqlite => "SQLITE",
        Engine::Redis => "REDIS",
    }
}

pub fn engine_port(e: Engine) -> Option<u16> {
    match e {
        Engine::Postgres => Some(5432),
        Engine::Mysql | Engine::Mariadb => Some(3306),
        Engine::Sqlite => None,
        Engine::Redis => Some(6379),
    }
}

/// The small caps next to a connection: `PG`, `REDIS`, `SSH · LECTURE`, `PRODUCTION`; `true` for the warning ones.
pub fn badges(p: &Profile) -> Vec<(String, bool)> {
    let mut out = vec![(engine_badge(p.engine).to_string(), false)];
    if p.container.is_some() {
        out.push(("DOCKER".into(), false));
    }
    if p.temporary {
        out.push(("TEST".into(), false));
    }
    match (&p.ssh, p.read_only) {
        (Some(_), true) => out.push((tr!("db.badge_ssh_read_only").into(), true)),
        (Some(_), false) => out.push(("SSH".into(), true)),
        (None, true) => out.push((tr!("db.badge_read_only").into(), true)),
        _ => {}
    }
    if p.production {
        out.push(("PRODUCTION".into(), true));
    }
    out
}

/// The URL-free line under a connection's name.
pub fn target(p: &Profile) -> String {
    if p.engine == Engine::Sqlite {
        return p.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    }
    format!("{}{}{}", p.host.as_deref().unwrap_or("localhost"), p.port.map(|p| format!(":{p}")).unwrap_or_default(), p.database.as_ref().map(|d| format!("/{d}")).unwrap_or_default())
}

pub fn node_key(id: &str, path: &[String]) -> String {
    std::iter::once(id).chain(path.iter().map(String::as_str)).collect::<Vec<_>>().join("\u{1}")
}

/// Whether a node has something to open (columns are leaves).
pub fn expandable(n: &Node) -> bool {
    !matches!(n.kind, NodeKind::Column | NodeKind::Function | NodeKind::Sequence | NodeKind::Trigger)
}

pub fn is_table(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Table | NodeKind::View)
}

pub enum TreeRow<'a> {
    Connection { key: String, profile: &'a Profile },
    Node { key: String, depth: usize, id: &'a str, node: &'a Node },
}

/// The visible rows: a connection, then (when it is expanded and loaded) its nodes, depth first.
pub fn rows<'a>(profiles: &'a [Profile], children: &'a HashMap<String, Vec<Node>>, expanded: &HashSet<String>) -> Vec<TreeRow<'a>> {
    fn walk<'a>(id: &'a str, path: &[String], depth: usize, children: &'a HashMap<String, Vec<Node>>, expanded: &HashSet<String>, out: &mut Vec<TreeRow<'a>>) {
        for node in children.get(&node_key(id, path)).into_iter().flatten() {
            let key = node_key(id, &node.path);
            let open = expanded.contains(&key);
            out.push(TreeRow::Node { key, depth, id, node });
            if open {
                walk(id, &node.path, depth + 1, children, expanded, out);
            }
        }
    }
    let mut out = Vec::new();
    for profile in profiles {
        let key = node_key(&profile.id, &[]);
        let open = expanded.contains(&key);
        out.push(TreeRow::Connection { key, profile });
        if open {
            walk(&profile.id, &[], 1, children, expanded, &mut out);
        }
    }
    out
}

// ---- Results grid ----

/// What the cell shows as text; `None` for SQL NULL.
pub fn cell_text(c: &Cell) -> Option<&str> {
    match c {
        Cell::Null => None,
        Cell::Text { text } => Some(text),
        Cell::Truncated { head, .. } => Some(head),
    }
}

const CHAR: f32 = 8.2;

/// Column widths in pixels from the header and the first 200 rows (a long value does not widen one past 360).
pub fn column_widths(columns: &[Column], rows: &[Row]) -> Vec<f32> {
    columns
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut longest = c.name.chars().count() + 2;
            for r in rows.iter().take(200) {
                let shown = r.get(i).map_or("", |c| cell_text(c).unwrap_or("NULL"));
                longest = longest.max(shown.split('\n').next().unwrap_or_default().chars().count());
            }
            (longest as f32 * CHAR + 32.).clamp(72., 360.).round()
        })
        .collect()
}

/// A rectangle of cells, corners included, in any order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub r0: usize,
    pub c0: usize,
    pub r1: usize,
    pub c1: usize,
}

impl Selection {
    pub fn cell(r: usize, c: usize) -> Self {
        Selection { r0: r, c0: c, r1: r, c1: c }
    }

    pub fn normalize(self) -> Self {
        Selection { r0: self.r0.min(self.r1), r1: self.r0.max(self.r1), c0: self.c0.min(self.c1), c1: self.c0.max(self.c1) }
    }

    pub fn contains(&self, r: usize, c: usize) -> bool {
        let n = self.normalize();
        (n.r0..=n.r1).contains(&r) && (n.c0..=n.c1).contains(&c)
    }

    pub fn whole_row(r: usize, columns: usize) -> Self {
        Selection { r0: r, r1: r, c0: 0, c1: columns.saturating_sub(1) }
    }

    pub fn whole_column(c: usize, rows: usize) -> Self {
        Selection { r0: 0, r1: rows.saturating_sub(1), c0: c, c1: c }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum CopyFormat {
    Tsv,
    Csv,
    Json,
    Insert,
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// The selection as text. `table`: the name an `INSERT` targets. TSV and CSV leave NULL empty.
pub fn copy_text(columns: &[Column], rows: &[&Row], sel: Selection, format: CopyFormat, table: &str) -> String {
    let s = sel.normalize();
    let c1 = s.c1.min(columns.len().saturating_sub(1));
    let cols = &columns[s.c0.min(c1)..=c1];
    let picked: Vec<&[Cell]> = rows.iter().skip(s.r0).take(s.r1 + 1 - s.r0).map(|r| &r[s.c0.min(r.len())..(c1 + 1).min(r.len())]).collect();
    match format {
        CopyFormat::Tsv => picked.iter().map(|r| r.iter().map(|c| cell_text(c).unwrap_or("").replace(['\t', '\n', '\r'], " ")).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n"),
        CopyFormat::Csv => std::iter::once(cols.iter().map(|c| csv_field(&c.name)).collect::<Vec<_>>())
            .chain(picked.iter().map(|r| r.iter().map(|c| csv_field(cell_text(c).unwrap_or(""))).collect()))
            .map(|l| l.join(","))
            .collect::<Vec<_>>()
            .join("\r\n"),
        // `JSON.stringify(rows, null, 2)`, the columns in their order.
        CopyFormat::Json => {
            if picked.is_empty() {
                return "[]".into();
            }
            let json = |s: &str| serde_json::to_string(s).unwrap_or_default();
            let objects: Vec<String> = picked
                .iter()
                .map(|r| {
                    let fields: Vec<String> = cols.iter().zip(r.iter()).map(|(c, v)| format!("    {}: {}", json(&c.name), cell_text(v).map_or("null".into(), json))).collect();
                    if fields.is_empty() { "  {}".to_string() } else { format!("  {{\n{}\n  }}", fields.join(",\n")) }
                })
                .collect();
            format!("[\n{}\n]", objects.join(",\n"))
        }
        CopyFormat::Insert => {
            let names = cols.iter().map(|c| format!("\"{}\"", c.name.replace('"', "\"\""))).collect::<Vec<_>>().join(", ");
            picked
                .iter()
                .map(|r| {
                    let values = r.iter().map(|c| cell_text(c).map_or("NULL".into(), |t| format!("'{}'", t.replace('\'', "''")))).collect::<Vec<_>>().join(", ");
                    format!("INSERT INTO {table} ({names}) VALUES ({values});")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

fn number(s: &str) -> Option<f64> {
    let t = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = t.split_once('.').map_or((t, None), |(a, b)| (a, Some(b)));
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    (digits(int) && frac.is_none_or(digits)).then(|| s.parse().ok()).flatten()
}

/// Whether a value is a number (shown on the right).
pub fn is_number(s: &str) -> bool {
    number(s).is_some()
}

/// The row order for a local sort on `col`: numbers by value when both look like numbers, else text; NULL last
/// whichever the direction. Stable.
// shortcut: text compares case-insensitively, not with the locale's collation and numeric runs (`localeCompare`).
pub fn sort_order(rows: &[Row], col: usize, asc: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (rows[a].get(col).and_then(cell_text), rows[b].get(col).and_then(cell_text));
        let (x, y) = match (x, y) {
            (None, None) => return a.cmp(&b),
            (None, _) => return std::cmp::Ordering::Greater,
            (_, None) => return std::cmp::Ordering::Less,
            (Some(x), Some(y)) => (x, y),
        };
        let d = match (number(x), number(y)) {
            (Some(m), Some(n)) => m.partial_cmp(&n).unwrap_or(std::cmp::Ordering::Equal),
            _ => x.to_lowercase().cmp(&y.to_lowercase()),
        };
        (if asc { d } else { d.reverse() }).then(a.cmp(&b))
    });
    order
}

// ---- SQL completion ----

pub type Schema = BTreeMap<String, Vec<String>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub label: String,
    pub table: bool,
    pub detail: Option<String>,
}

fn word_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

#[derive(PartialEq)]
enum Tok<'a> {
    Word(&'a str),
    Dot,
    Other,
}

/// Words (their `"` dropped) and the dots between them; anything else separates.
fn tokens(sql: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut it = sql.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == '.' {
            out.push(Tok::Dot);
            continue;
        }
        let quoted = c == '"' && it.peek().is_some_and(|&(_, n)| word_start(n));
        let start = if quoted { it.peek().map_or(i, |&(j, _)| j) } else { i };
        if quoted || word_start(c) {
            let mut end = if quoted { start } else { i + c.len_utf8() };
            while let Some(&(j, n)) = it.peek() {
                if !word_char(n) {
                    break;
                }
                end = j + n.len_utf8();
                it.next();
            }
            if quoted && it.peek().is_some_and(|&(_, n)| n == '"') {
                it.next();
            }
            out.push(Tok::Word(&sql[start..end]));
        } else {
            while it.peek().is_some_and(|&(_, n)| word_char(n)) {
                it.next();
            }
            out.push(Tok::Other);
        }
    }
    out
}

const RESERVED: [&str; 21] = ["from", "where", "on", "join", "left", "right", "inner", "outer", "cross", "full", "group", "order", "limit", "having", "union", "set", "using", "natural", "returning", "values", "select"];

/// `from t a`, `join t as a`: alias (or the table's own name), lowercase → table, for the statement text.
pub fn tables_in(sql: &str, schema: &Schema) -> HashMap<String, String> {
    let known: HashMap<String, &String> = schema.keys().map(|t| (t.to_lowercase(), t)).collect();
    let toks = tokens(sql);
    let word = |i: usize| match toks.get(i) {
        Some(Tok::Word(w)) => Some(*w),
        _ => None,
    };
    let mut out = HashMap::new();
    for i in 0..toks.len() {
        let Some(k) = word(i).map(str::to_lowercase) else { continue };
        if !["from", "join", "update", "into"].contains(&k.as_str()) {
            continue;
        }
        let Some(first) = word(i + 1) else { continue };
        let (name, mut j) = match (toks.get(i + 2), word(i + 3)) {
            (Some(Tok::Dot), Some(second)) => (second, i + 4),
            _ => (first, i + 2),
        };
        let Some(table) = known.get(&name.to_lowercase()) else { continue };
        out.insert(table.to_lowercase(), (*table).clone());
        if word(j).is_some_and(|w| w.eq_ignore_ascii_case("as")) && word(j + 1).is_some() {
            j += 1;
        }
        if let Some(alias) = word(j).filter(|a| !RESERVED.contains(&a.to_lowercase().as_str())) {
            out.insert(alias.to_lowercase(), (*table).clone());
        }
    }
    out
}

/// The statement around `pos` (between the `;` before and after).
pub fn statement_around(doc: &str, pos: usize) -> &str {
    let start = doc[..pos].rfind(';').map_or(0, |i| i + 1);
    let end = doc[pos..].find(';').map_or(doc.len(), |i| pos + i);
    &doc[start..end]
}

/// The identifier ending `s` (`WORD$`), possibly empty.
fn trailing_word(s: &str) -> &str {
    let run = s.len() - s.trim_end_matches(word_char).len();
    let tail = &s[s.len() - run..];
    tail.find(word_start).map_or("", |i| &tail[i..])
}

/// What to offer at `pos` (a byte offset): where the typed word starts, and the suggestions; `None`: nothing.
pub fn complete(schema: &Schema, doc: &str, pos: usize, explicit: bool) -> Option<(usize, Vec<Suggestion>)> {
    let before = &doc[..pos];
    let scope = tables_in(statement_around(doc, pos), schema);
    // `t.col`: what follows the dot (quotes included), then the qualifier.
    let partial = &before[before.trim_end_matches(|c: char| word_char(c) || c == '"').len()..];
    if let Some(head) = before[..before.len() - partial.len()].strip_suffix('.') {
        let qualifier = trailing_word(head.strip_suffix('"').unwrap_or(head));
        if !qualifier.is_empty() {
            let q = qualifier.to_lowercase();
            let table = scope.get(&q).cloned().or_else(|| schema.keys().find(|t| t.to_lowercase() == q).cloned())?;
            return Some((pos - partial.len(), schema[&table].iter().map(|c| Suggestion { label: c.clone(), table: false, detail: Some(table.clone()) }).collect()));
        }
    }
    let word = trailing_word(before);
    if word.is_empty() && !explicit {
        return None;
    }
    let prefix = word.to_lowercase();
    let mut options = Vec::new();
    let mut seen = HashSet::new();
    let mut tables: Vec<&String> = scope.values().collect();
    tables.sort();
    tables.dedup();
    for table in tables {
        for c in schema.get(table).into_iter().flatten() {
            if seen.insert(c.clone()) {
                options.push(Suggestion { label: c.clone(), table: false, detail: Some(table.clone()) });
            }
        }
    }
    options.extend(schema.keys().map(|t| Suggestion { label: t.clone(), table: true, detail: None }));
    options.retain(|o| {
        let l = o.label.to_lowercase();
        l.starts_with(&prefix) && l != prefix
    });
    Some((pos - word.len(), options))
}

/// Where the server says an error is (a byte offset in the statement), as « ligne L, colonne C ».
pub fn where_in(sql: &str, byte: Option<usize>) -> String {
    let Some(byte) = byte else { return String::new() };
    let mut cut = byte.min(sql.len());
    while !sql.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &sql[..cut];
    let line = head.matches('\n').count() + 1;
    let column = head.rsplit('\n').next().unwrap_or_default().encode_utf16().count() + 1;
    tr!("sqlConsole.line_column", line = line, column = column).to_string()
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{badges, column_widths, complete, copy_text, node_key, rows, sort_order, tables_in, CopyFormat, Schema, Selection, TreeRow};
    use absinthe_db::driver::{Node, NodeKind};
    use absinthe_db::profile::{Engine, Profile};
    use absinthe_db::result::{Cell, Column, Row};
    use std::collections::{HashMap, HashSet};

    fn schema() -> Schema {
        [("projects", vec!["id", "name", "root"]), ("windows", vec!["id", "project_id", "updated_at"]), ("panels", vec!["id"])].into_iter().map(|(t, c)| (t.to_string(), c.into_iter().map(String::from).collect())).collect()
    }

    fn at(sql: &str) -> Option<(usize, Vec<String>)> {
        let pos = sql.find('|').unwrap();
        complete(&schema(), &sql.replace('|', ""), pos, false).map(|(from, o)| (from, o.into_iter().map(|s| s.label).collect()))
    }

    fn labels(sql: &str) -> Option<Vec<String>> {
        at(sql).map(|(_, l)| l)
    }

    #[test]
    fn tables_columns_and_aliases() {
        assert_eq!(labels("select * from pr|"), Some(vec!["projects".into()]));
        assert_eq!(labels("select w.| from projects p left join windows w on w.project_id = p.id"), Some(vec!["id".into(), "project_id".into(), "updated_at".into()]));
        assert_eq!(at("select p.na| from projects p"), Some((9, vec!["id".into(), "name".into(), "root".into()])));
        assert_eq!(labels("select projects.| from projects"), Some(vec!["id".into(), "name".into(), "root".into()]));
        assert_eq!(at("select zz.| from projects"), None);
        assert_eq!(labels("select ro| from projects p"), Some(vec!["root".into()]));
        assert_eq!(labels("select * from windows; select up| from projects"), Some(vec![]));
        assert_eq!(tables_in("select 1 from public.projects as pr join windows on true where x", &schema()).get("pr").map(String::as_str), Some("projects"));
        assert!(!tables_in("select 1 from projects where x", &schema()).contains_key("where"));
        assert_eq!(at("select | from projects"), None);
    }

    fn t(s: &str) -> Cell {
        Cell::Text { text: s.into() }
    }

    #[test]
    fn selection_copy_formats() {
        let cols = vec![Column { name: "id".into(), ty: String::new() }, Column { name: "name".into(), ty: String::new() }];
        let data: Vec<Row> = vec![vec![t("2"), t("O'Neil, \"Bob\"")], vec![t("10"), Cell::Null], vec![t("1"), t("a\tb")]];
        let rows: Vec<&Row> = data.iter().collect();
        let all = Selection { r0: 0, c0: 0, r1: 2, c1: 1 };
        assert_eq!(copy_text(&cols, &rows, all, CopyFormat::Tsv, "table"), "2\tO'Neil, \"Bob\"\n10\t\n1\ta b");
        assert_eq!(copy_text(&cols, &rows, all, CopyFormat::Csv, "table"), "id,name\r\n2,\"O'Neil, \"\"Bob\"\"\"\r\n10,\r\n1,a\tb");
        let json: serde_json::Value = serde_json::from_str(&copy_text(&cols, &rows, all, CopyFormat::Json, "table")).unwrap();
        assert_eq!(json, serde_json::json!([{ "id": "2", "name": "O'Neil, \"Bob\"" }, { "id": "10", "name": null }, { "id": "1", "name": "a\tb" }]));
        assert_eq!(copy_text(&cols, &rows, Selection { r0: 1, c0: 0, r1: 0, c1: 1 }, CopyFormat::Insert, "t"), "INSERT INTO t (\"id\", \"name\") VALUES ('2', 'O''Neil, \"Bob\"');\nINSERT INTO t (\"id\", \"name\") VALUES ('10', NULL);");
        assert_eq!(copy_text(&cols, &rows, Selection { r0: 2, c0: 0, r1: 0, c1: 0 }, CopyFormat::Tsv, "table"), "2\n10\n1");
        let long: Vec<Row> = (0..300).map(|i| vec![t(&i.to_string()), t(&if i < 200 { "ab".to_string() } else { "x".repeat(500) })]).collect();
        let w = column_widths(&cols, &long);
        assert!(w[0] >= 72. && w[0] < 120. && w[1] < 100.);
        assert_eq!(column_widths(&cols, &[vec![t("1"), t(&"y".repeat(500))]])[1], 360.);
        assert_eq!(sort_order(&data, 0, true), vec![2, 0, 1]);
        assert_eq!(sort_order(&data, 0, false), vec![1, 0, 2]);
        assert_eq!(sort_order(&data, 1, true).last(), Some(&1));
        assert_eq!(sort_order(&data, 1, false).last(), Some(&1));
    }

    #[test]
    fn tree_lazy_load_and_badges() {
        let mut pg = Profile::new("a", "absinthe-dev", Engine::Postgres);
        let redis = Profile::new("b", "cache", Engine::Redis);
        assert_eq!(badges(&pg).into_iter().map(|b| b.0).collect::<Vec<_>>(), vec!["PG"]);
        assert_eq!(badges(&redis).len(), 1);
        let mut prod = Profile::new("c", "core-prod", Engine::Postgres);
        (prod.ssh, prod.read_only, prod.production) = (Some("bastion".into()), true, true);
        assert_eq!(badges(&prod).len(), 3);
        let node = |path: &[&str], kind| Node { path: path.iter().map(|s| s.to_string()).collect(), kind, label: path.last().unwrap().to_string(), detail: None, count: None };
        let mut children = HashMap::new();
        let mut expanded: HashSet<String> = [node_key("a", &[])].into();
        assert_eq!(rows(&[pg.clone(), redis.clone()], &children, &expanded).len(), 2);
        children.insert(node_key("a", &[]), vec![node(&["public"], NodeKind::Schema)]);
        children.insert(node_key("a", &["public".into()]), vec![node(&["public", "Tables"], NodeKind::Folder)]);
        children.insert(node_key("a", &["public".into(), "Tables".into()]), vec![node(&["public", "Tables", "projects"], NodeKind::Table)]);
        pg.name = "absinthe-dev".into();
        assert_eq!(rows(std::slice::from_ref(&pg), &children, &expanded).len(), 2);
        expanded.insert(node_key("a", &["public".into()]));
        expanded.insert(node_key("a", &["public".into(), "Tables".into()]));
        let depths: Vec<usize> = rows(std::slice::from_ref(&pg), &children, &expanded).iter().map(|r| match r { TreeRow::Connection { .. } => 0, TreeRow::Node { depth, .. } => *depth }).collect();
        assert_eq!(depths, vec![0, 1, 2, 3]);
        expanded.remove(&node_key("a", &[]));
        assert_eq!(rows(std::slice::from_ref(&pg), &children, &expanded).len(), 1);
    }
}
