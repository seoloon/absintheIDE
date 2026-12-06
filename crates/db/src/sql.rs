//! Statements as the IDE sees them: where each one starts and ends (strings, comments, `$$…$$` and backticks respected),
//! what it does (`classify`: read, write, definition, destructive), and the text with its secrets masked.
use std::ops::Range;

use serde::Serialize;

use crate::Dialect;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StmtKind {
    Read,
    Write,
    Ddl,
    /// Asks for a confirmation on every connection, with no « don't ask again »: `reason` is shown with the statement.
    Destructive { reason: String },
    Transaction,
    Other,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Stmt {
    /// From the first token to the last, without the `;`.
    pub range: Range<usize>,
    pub kind: StmtKind,
    /// Past the `;` (or the end of the text): the statement « under the cursor » runs up to here.
    #[serde(skip)]
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    Word,
    Str,
    /// A quoted identifier: never a keyword.
    Ident,
    Punct(u8),
}

struct Token {
    kind: Tok,
    range: Range<usize>,
    depth: usize,
}

impl Token {
    fn is(&self, text: &str, word: &str) -> bool {
        self.kind == Tok::Word && text[self.range.clone()].eq_ignore_ascii_case(word)
    }
}

/// Tokens with the comments dropped. A quote that never closes runs to the end of the text.
// shortcut: `BEGIN … END` bodies (triggers, procedures) are cut at their inner `;`: run them as a selection.
fn tokens(dialect: Dialect, text: &str) -> Vec<Token> {
    let b = text.as_bytes();
    let (mut i, mut depth, mut out) = (0, 0usize, Vec::new());
    let word_byte = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'-' && b.get(i + 1) == Some(&b'-') || c == b'#' && dialect == Dialect::MySql {
            i = text[i..].find('\n').map_or(b.len(), |n| i + n);
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            // Postgres nests block comments.
            let (mut level, mut j) = (1, i + 2);
            while j < b.len() && level > 0 {
                if b[j] == b'/' && b.get(j + 1) == Some(&b'*') && dialect == Dialect::Postgres {
                    level += 1;
                    j += 2;
                } else if b[j] == b'*' && b.get(j + 1) == Some(&b'/') {
                    level -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            i = j;
        } else if c == b'\'' || (c == b'"' && dialect == Dialect::MySql) || c == b'"' || c == b'`' {
            let backslash = dialect == Dialect::MySql && c != b'`';
            let mut j = i + 1;
            while j < b.len() {
                if backslash && b[j] == b'\\' {
                    j += 2;
                } else if b[j] == c {
                    if b.get(j + 1) == Some(&c) {
                        j += 2; // a doubled quote
                    } else {
                        j += 1;
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            i = j.min(b.len());
            let kind = if c == b'\'' || (c == b'"' && dialect == Dialect::MySql) { Tok::Str } else { Tok::Ident };
            out.push(Token { kind, range: start..i, depth });
        } else if c == b'$' && dialect == Dialect::Postgres && (i == 0 || !word_byte(b[i - 1])) && dollar_tag(&text[i..]).is_some() {
            let tag = dollar_tag(&text[i..]).unwrap();
            i = text[i + tag.len()..].find(tag).map_or(b.len(), |n| i + tag.len() + n + tag.len());
            out.push(Token { kind: Tok::Str, range: start..i, depth });
        } else if word_byte(c) {
            while i < b.len() && word_byte(b[i]) {
                i += 1;
            }
            out.push(Token { kind: Tok::Word, range: start..i, depth });
        } else {
            i += 1;
            if c == b'(' {
                depth += 1;
            }
            if c == b')' {
                depth = depth.saturating_sub(1);
            }
            // A `)` belongs to the level it closes; a `(` to the level it opens.
            let d = if c == b')' { depth } else { depth.saturating_sub((c == b'(') as usize) };
            out.push(Token { kind: Tok::Punct(c), range: start..i, depth: d });
        }
    }
    out
}

/// `$tag$` (or `$$`) at the start of `s`, with the dollars.
fn dollar_tag(s: &str) -> Option<&str> {
    let rest = &s[1..];
    let end = rest.find('$')?;
    let tag = &rest[..end];
    let ok = tag.chars().next().is_none_or(|c| c.is_ascii_alphabetic() || c == '_') && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then(|| &s[..end + 2])
}

pub fn split(dialect: Dialect, text: &str) -> Vec<Stmt> {
    let toks = tokens(dialect, text);
    let mut out = Vec::new();
    let mut from = 0;
    let finish = |slice: &[Token], end: usize, out: &mut Vec<Stmt>| {
        if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
            out.push(Stmt { range: first.range.start..last.range.end, kind: classify_tokens(dialect, text, slice), end });
        }
    };
    for (n, t) in toks.iter().enumerate() {
        if t.kind == Tok::Punct(b';') && t.depth == 0 {
            finish(&toks[from..n], t.range.end, &mut out);
            from = n + 1;
        }
    }
    finish(&toks[from..], text.len(), &mut out);
    out
}

/// The statement the cursor (a byte offset) is in or right after; the last one when the cursor is past them all.
pub fn statement_at(stmts: &[Stmt], cursor: usize) -> Option<&Stmt> {
    stmts.iter().find(|s| cursor <= s.end).or(stmts.last())
}

pub fn classify(dialect: Dialect, text: &str) -> StmtKind {
    classify_tokens(dialect, text, &tokens(dialect, text))
}

fn classify_tokens(dialect: Dialect, text: &str, toks: &[Token]) -> StmtKind {
    let word = |t: &Token| text[t.range.clone()].to_ascii_uppercase();
    let top = |w: &str| toks.iter().any(|t| t.depth == 0 && t.is(text, w));
    let any_depth = |w: &str| toks.iter().any(|t| t.is(text, w));
    const VERBS: [&str; 6] = ["SELECT", "INSERT", "UPDATE", "DELETE", "MERGE", "VALUES"];
    let Some(first) = toks.iter().find(|t| t.kind == Tok::Word) else { return StmtKind::Other };
    let mut verb = word(first);
    let mut at = toks.iter().position(|t| std::ptr::eq(t, first)).unwrap_or(0);
    if verb == "WITH" {
        // `WITH name AS (…) DELETE …`: the statement is what follows the definitions.
        match toks.iter().enumerate().find(|(_, t)| t.depth == 0 && t.kind == Tok::Word && VERBS.contains(&word(t).as_str())) {
            Some((n, t)) => (verb, at) = (word(t), n),
            None => return StmtKind::Read,
        }
    }
    if verb == "EXPLAIN" {
        // `EXPLAIN ANALYZE` runs what follows; plain `EXPLAIN` only plans it.
        if !any_depth("ANALYZE") && !any_depth("ANALYSE") {
            return StmtKind::Read;
        }
        match toks.iter().enumerate().skip(at + 1).find(|(_, t)| t.depth == 0 && t.kind == Tok::Word && VERBS.contains(&word(t).as_str())) {
            Some((n, t)) => (verb, at) = (word(t), n),
            None => return StmtKind::Read,
        }
    }
    let toks = &toks[at..];
    let top = |w: &str| if at == 0 { top(w) } else { toks.iter().any(|t| t.depth == 0 && t.is(text, w)) };
    let destructive = |reason: &str| StmtKind::Destructive { reason: reason.to_string() };
    match verb.as_str() {
        "SELECT" | "VALUES" | "TABLE" if top("INTO") => StmtKind::Write,
        "SELECT" | "VALUES" | "TABLE" | "SHOW" | "DESCRIBE" | "DESC" | "USE" => StmtKind::Read,
        "PRAGMA" => {
            if toks.iter().any(|t| t.kind == Tok::Punct(b'=')) { StmtKind::Write } else { StmtKind::Read }
        }
        "INSERT" | "REPLACE" | "MERGE" | "COPY" | "LOAD" | "IMPORT" | "CALL" | "DO" | "EXEC" | "EXECUTE" | "LOCK" | "REFRESH" | "COMMENT" => StmtKind::Write,
        "UPDATE" if !top("WHERE") => destructive("UPDATE sans WHERE : toutes les lignes seront modifiées"),
        "DELETE" if !top("WHERE") => destructive("DELETE sans WHERE : toutes les lignes seront supprimées"),
        "UPDATE" | "DELETE" => StmtKind::Write,
        "DROP" => destructive("DROP : l’objet et ses données seront supprimés"),
        "TRUNCATE" => destructive("TRUNCATE : toutes les lignes seront supprimées"),
        "ALTER" if top("DROP") => destructive("ALTER … DROP : une colonne ou une contrainte sera supprimée"),
        "CREATE" | "ALTER" | "RENAME" | "GRANT" | "REVOKE" | "VACUUM" | "ANALYZE" | "REINDEX" | "CLUSTER" | "OPTIMIZE" => StmtKind::Ddl,
        "BEGIN" | "START" | "COMMIT" | "END" | "ROLLBACK" | "SAVEPOINT" | "RELEASE" => StmtKind::Transaction,
        "SET" | "RESET" => StmtKind::Other,
        _ => {
            // Unknown (a function call, an engine's own command): it may write.
            let _ = dialect;
            StmtKind::Write
        }
    }
}

/// `stmt` with what looks like a password replaced by `***`: the literal after `PASSWORD` or `IDENTIFIED BY`, the rest
/// of an `AUTH` command, and the password of a `scheme://user:password@host` address. For the history and the logs.
pub fn mask_secrets(dialect: Dialect, stmt: &str) -> String {
    let toks = tokens(dialect, stmt);
    let mut edits: Vec<Range<usize>> = Vec::new();
    for (n, t) in toks.iter().enumerate() {
        let secret_keyword = t.is(stmt, "PASSWORD") || t.is(stmt, "SECRET") || (t.is(stmt, "BY") && n > 0 && toks[n - 1].is(stmt, "IDENTIFIED"));
        if secret_keyword {
            // `PASSWORD 'x'`, `PASSWORD = 'x'`, `PASSWORD('x')`, `BY 'x'`.
            if let Some(s) = toks[n + 1..].iter().take(3).find(|s| s.kind == Tok::Str) {
                edits.push(s.range.clone());
            }
        } else if t.is(stmt, "AUTH") && n == 0 && let Some(next) = toks.get(1) {
            edits.push(next.range.start..stmt.len());
        }
    }
    let mut out = stmt.to_string();
    for r in edits.into_iter().rev() {
        let replacement = if stmt[r.clone()].starts_with('\'') { "'***'" } else { "***" };
        out.replace_range(r, replacement);
    }
    // Addresses: `://user:password@` anywhere (inside a string too).
    let mut from = 0;
    while let Some(p) = out[from..].find("://") {
        let auth_start = from + p + 3;
        let auth_end = out[auth_start..].find(|c: char| c.is_whitespace() || c == '/' || c == '\'' || c == '"').map_or(out.len(), |n| auth_start + n);
        from = auth_start;
        if let Some(at) = out[auth_start..auth_end].rfind('@')
            && let Some(colon) = out[auth_start..auth_start + at].find(':')
        {
            out.replace_range(auth_start + colon + 1..auth_start + at, "***");
            from = auth_start + colon + 4;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Dialect::*;

    fn kinds(d: Dialect, sql: &str) -> Vec<StmtKind> {
        split(d, sql).into_iter().map(|s| s.kind).collect()
    }
    fn destructive(d: Dialect, sql: &str) -> bool {
        matches!(classify(d, sql), StmtKind::Destructive { .. })
    }

    #[test]
    fn split_respects_strings_comments_dollar_quotes() {
        let sql = "select 'a;b'; -- c; d\nselect \"x;y\" /* ; */ from t; do $$ begin perform 1; end $$; select `a;b` from t";
        let parts: Vec<&str> = split(Postgres, sql).iter().map(|s| &sql[s.range.clone()]).collect();
        assert_eq!(parts.len(), 4, "{parts:?}");
        assert_eq!(parts[0], "select 'a;b'");
        assert!(parts[2].starts_with("do $$") && parts[2].ends_with("$$"));
        // A tag, a `$1` parameter that opens nothing, a doubled quote, a MySQL backslash.
        assert_eq!(split(Postgres, "select $f$ ; $f$; select $1; select 2").len(), 3);
        assert_eq!(split(Postgres, "select 'it''s;'; select 2").len(), 2);
        assert_eq!(split(MySql, r"select 'it\'s;'; select 2").len(), 2);
        assert_eq!(split(MySql, "select 1 # ; no\n; select 2").len(), 2);
        assert!(split(Sqlite, "  ;; \n").is_empty());
    }

    #[test]
    fn classifies_destructive_statements() {
        for sql in ["DELETE FROM t;", "UPDATE t SET a=1;", "DROP TABLE t", "TRUNCATE t", "ALTER TABLE t DROP COLUMN a", "/* where */ DELETE FROM t", "-- where\nDELETE FROM t", "WITH x AS (SELECT 1 WHERE true) DELETE FROM t", "EXPLAIN ANALYZE DELETE FROM t", "delete from t where_note"] {
            assert!(destructive(Postgres, sql), "{sql}");
        }
        for sql in ["DELETE FROM t WHERE id = 1", "UPDATE t SET a = 1 WHERE id = 2", "DELETE FROM t USING u WHERE t.id = u.id"] {
            assert_eq!(classify(Postgres, sql), StmtKind::Write, "{sql}");
        }
        assert_eq!(classify(Postgres, "my_unknown_command()"), StmtKind::Write, "unknown: may write");
        assert_eq!(classify(Postgres, "select * into t2 from t"), StmtKind::Write);
        assert_eq!(classify(Postgres, "select 1"), StmtKind::Read);
        assert_eq!(classify(Postgres, "EXPLAIN DELETE FROM t"), StmtKind::Read, "only planned");
        assert_eq!(classify(Postgres, "WITH x AS (SELECT 1) SELECT * FROM x"), StmtKind::Read);
        assert_eq!(classify(Postgres, "create table t(a int)"), StmtKind::Ddl);
        assert_eq!(classify(Postgres, "alter table t add column b int"), StmtKind::Ddl);
        assert_eq!(classify(Postgres, "BEGIN"), StmtKind::Transaction);
        assert_eq!(classify(Sqlite, "pragma table_info(t)"), StmtKind::Read);
        assert_eq!(classify(Sqlite, "pragma foreign_keys = on"), StmtKind::Write);
        // A hidden one in a script.
        assert_eq!(kinds(Postgres, "select 1; delete from t; select 2")[1], StmtKind::Destructive { reason: "DELETE sans WHERE : toutes les lignes seront supprimées".into() });
    }

    #[test]
    fn statement_at_cursor() {
        let sql = "select 1;\nselect 2;\n\nselect 3";
        let stmts = split(Sqlite, sql);
        let at = |c| &sql[statement_at(&stmts, c).unwrap().range.clone()];
        assert_eq!((at(0), at(9), at(10), at(15), at(sql.len())), ("select 1", "select 1", "select 2", "select 2", "select 3"));
        assert!(statement_at(&[], 3).is_none());
    }

    #[test]
    fn secrets_are_masked() {
        assert_eq!(mask_secrets(Postgres, "ALTER USER u WITH PASSWORD 'hunter2'"), "ALTER USER u WITH PASSWORD '***'");
        assert_eq!(mask_secrets(MySql, "CREATE USER u IDENTIFIED BY 'hunter2'"), "CREATE USER u IDENTIFIED BY '***'");
        assert_eq!(mask_secrets(MySql, "SET PASSWORD FOR u = PASSWORD('hunter2')"), "SET PASSWORD FOR u = PASSWORD('***')");
        assert_eq!(mask_secrets(Postgres, "AUTH default hunter2"), "AUTH ***");
        assert_eq!(mask_secrets(Postgres, "select 'postgres://me:hunter2@host/db'"), "select 'postgres://me:***@host/db'");
        assert_eq!(mask_secrets(Postgres, "select 'a' where password_hint = 1"), "select 'a' where password_hint = 1");
    }
}
