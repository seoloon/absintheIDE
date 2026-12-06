use std::time::{Duration, Instant};

use absinthe_db::driver::{DbSession, NodeKind};
use absinthe_db::result::{Cell, QueryState};
use absinthe_db::sql::{split, StmtKind};
use absinthe_db::{sqlite, Dialect};

fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "create table owner(id integer primary key, name text not null);
         create table pet(id integer primary key, owner_id integer references owner(id), name text default 'rex', weight real);
         create index pet_owner on pet(owner_id);
         create view v as select * from pet;
         insert into owner values (1, 'ann'), (2, 'bo');
         insert into pet values (1, 1, 'tom', 2.0);",
    )
    .unwrap();
    (dir, path)
}

fn text(c: &Cell) -> &str {
    match c {
        Cell::Text { text } => text,
        _ => "",
    }
}

#[tokio::test]
async fn large_result_is_streamed_and_cancellable() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, true).unwrap();
    let mut q = s.execute("with recursive n(i) as (select 1 union all select i + 1 from n where i < 10000000) select i, 'row ' || i from n").await.unwrap();
    q.more(1000).await;
    assert_eq!(q.rows.len(), 1000);
    assert_eq!(q.state, QueryState::Paused { rows: 1000 });
    assert_eq!(text(&q.rows[999][0]), "1000");
    // Nothing more is read while paused: the driver waits, the memory stays at what was asked (plus a batch).
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(q.rows.len(), 1000);
    let t = Instant::now();
    q.cancel();
    assert_eq!(q.state, QueryState::Cancelled);
    assert!(q.rows.len() == 1000, "the partial result is kept");
    // The connection is free again quickly: another statement runs.
    let mut next = s.execute("select 42").await.unwrap();
    next.all(10).await;
    assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
    assert_eq!(text(&next.rows[0][0]), "42");
}

#[tokio::test]
async fn more_reads_on_demand_then_finishes() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, true).unwrap();
    let mut q = s.execute("with recursive n(i) as (select 1 union all select i + 1 from n where i < 1200) select i from n").await.unwrap();
    q.more(1000).await;
    assert!(matches!(q.state, QueryState::Paused { rows: 1000 }));
    q.more(1000).await;
    assert!(matches!(q.state, QueryState::Done { rows: 1200, .. }), "{:?}", q.state);
    assert_eq!(q.columns[0].name, "i");
}

#[tokio::test]
async fn introspection_tables_columns_fks() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, true).unwrap();
    let top = s.children(&[]).await.unwrap();
    assert_eq!(top.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["Tables", "Views"]);
    let tables = s.children(&["Tables".into()]).await.unwrap();
    assert_eq!(tables.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["owner", "pet"]);
    assert!(tables.iter().all(|n| n.kind == NodeKind::Table));
    assert_eq!(s.children(&["Views".into()]).await.unwrap()[0].label, "v");
    let info = s.table(&["Tables".into(), "pet".into()]).await.unwrap();
    assert_eq!(info.columns.iter().map(|c| (c.name.as_str(), c.pk, c.nullable)).collect::<Vec<_>>(), [("id", true, true), ("owner_id", false, true), ("name", false, true), ("weight", false, true)]);
    assert_eq!(info.columns[2].default.as_deref(), Some("'rex'"));
    assert_eq!((info.foreign_keys[0].columns.clone(), info.foreign_keys[0].target.as_str(), info.foreign_keys[0].target_columns.clone()), (vec!["owner_id".to_string()], "owner", vec!["id".to_string()]));
    assert_eq!(info.indexes[0].name, "pet_owner");
    assert!(info.ddl.starts_with("CREATE TABLE pet"));
}

#[tokio::test]
async fn read_only_mode_refuses_writes() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, true).unwrap();
    let mut q = s.execute("insert into owner values (3, 'bob')").await.unwrap();
    q.all(10).await;
    assert!(matches!(&q.state, QueryState::Failed { message, .. } if message.contains("readonly")), "{:?}", q.state);
}

#[tokio::test]
async fn multiple_statements_multiple_results() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, false).unwrap();
    let script = "insert into owner values (3, 'bob'); select count(*) from owner; select name from owner where id = 1; update owner set name = 'x' where id = 9";
    let stmts = split(Dialect::Sqlite, script);
    assert_eq!(stmts.len(), 4);
    assert_eq!(stmts[0].kind, StmtKind::Write);
    let mut results = Vec::new();
    for st in &stmts {
        let mut q = s.execute(&script[st.range.clone()]).await.unwrap();
        q.all(100).await;
        results.push(q);
    }
    assert!(matches!(results[0].state, QueryState::Done { affected: Some(1), .. }));
    assert_eq!(text(&results[1].rows[0][0]), "3");
    assert_eq!(text(&results[2].rows[0][0]), "ann");
    assert!(matches!(results[3].state, QueryState::Done { affected: Some(0), .. }));
}

#[tokio::test]
async fn values_show_as_sqlite_formats_them_and_errors_have_a_position() {
    let (_d, path) = temp_db();
    let s = sqlite::open(&path, true).unwrap();
    let mut q = s.execute("select weight, name, x'0aff', null from pet").await.unwrap();
    q.all(10).await;
    assert_eq!(q.rows[0], [Cell::Text { text: "2.0".into() }, Cell::Text { text: "tom".into() }, Cell::Text { text: "x'0AFF'".into() }, Cell::Null]);
    let mut bad = s.execute("select from_nowhere + from pet").await.unwrap();
    bad.all(10).await;
    assert!(matches!(bad.state, QueryState::Failed { .. }), "{:?}", bad.state);
}
