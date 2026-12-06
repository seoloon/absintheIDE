//! Against real servers in Docker: `cargo test -p absinthe-db --test servers -- --ignored` with the engine running.
mod support;

use std::time::{Duration, Instant};

use absinthe_db::driver::DbSession;
use absinthe_db::postgres;
use absinthe_db::profile::{Engine, Profile, SslMode};
use absinthe_db::result::{Cell, QueryState};

fn text(c: &Cell) -> String {
    match c {
        Cell::Text { text } => text.clone(),
        Cell::Null => "NULL".into(),
        Cell::Truncated { head, .. } => head.clone(),
    }
}

async fn pg(read_only: bool) -> (support::Server, postgres::PgSession) {
    let s = support::start("postgres:17-alpine", 5432, &["POSTGRES_PASSWORD=test"], &[]);
    let mut p = Profile::new("t", "test", Engine::Postgres);
    (p.host, p.port, p.user, p.database, p.ssl) = (Some("127.0.0.1".into()), Some(s.port), Some("postgres".into()), Some("postgres".into()), SslMode::Prefer);
    // The server restarts once while initialising: wait for the second start.
    let admin = support::wait(90, || postgres::connect(&p, Some("test"))).await;
    support::wait(30, || async { admin.execute("select 1").await.map(|_| ()) }).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    p.read_only = read_only;
    let session = support::wait(60, || postgres::connect(&p, Some("test"))).await;
    (s, session)
}

async fn run(s: &impl DbSession, sql: &str) -> absinthe_db::result::QueryHandle {
    let mut q = s.execute(sql).await.unwrap();
    q.all(1000).await;
    q
}

#[tokio::test]
#[ignore]
async fn postgres_large_result_is_streamed_and_cancellable() {
    let (_s, s) = pg(false).await;
    let mut q = s.execute("select i, repeat('x', 50) from generate_series(1, 10000000) i").await.unwrap();
    q.more(1000).await;
    assert_eq!((q.rows.len(), q.state.clone()), (1000, QueryState::Paused { rows: 1000 }));
    let t = Instant::now();
    q.cancel();
    assert_eq!(q.state, QueryState::Cancelled);
    let next = run(&s, "select 42").await;
    assert_eq!(text(&next.rows[0][0]), "42");
    assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
}

#[tokio::test]
#[ignore]
async fn postgres_read_only_enforced_by_server() {
    let (_s, s) = pg(true).await;
    assert_eq!(text(&run(&s, "select 1").await.rows[0][0]), "1");
    // Sent anyway, as a modified client would: the server refuses.
    let q = run(&s, "create table nope(a int)").await;
    assert!(matches!(&q.state, QueryState::Failed { message, .. } if message.contains("read-only")), "{:?}", q.state);
}

#[tokio::test]
#[ignore]
async fn postgres_any_type_displays_as_server_text() {
    let (_s, s) = pg(false).await;
    run(&s, "create type mood as enum ('ok', 'sad')").await;
    let q = run(&s, "select 'sad'::mood, array[1,2], 1.50::numeric, '{\"a\": 1}'::jsonb, interval '1 day 2 hours', timestamptz '2026-12-06 10:00:00+00', null::int").await;
    let row: Vec<String> = q.rows[0].iter().map(text).collect();
    assert_eq!(&row[..5], ["sad", "{1,2}", "1.50", "{\"a\": 1}", "1 day 02:00:00"]);
    assert!(row[5].starts_with("2026-12-06 "), "{}", row[5]);
    assert_eq!(row[6], "NULL");
    // Several statements in one send are one stream here; the caller splits them.
    assert_eq!(q.columns.len(), 7);
}

#[tokio::test]
#[ignore]
async fn postgres_introspection_matches_fixture() {
    let (_s, s) = pg(false).await;
    let setup = "create table owner(id serial primary key, name text not null unique); create table pet(id int primary key, owner_id int references owner(id), nick text default 'rex'); create view pets as select * from pet; create sequence extra_seq;";
    for st in absinthe_db::sql::split(absinthe_db::Dialect::Postgres, setup) {
        let state = run(&s, &setup[st.range.clone()]).await.state.clone();
        assert!(matches!(state, QueryState::Done { .. }), "{}: {state:?}", &setup[st.range]);
    }
    let schemas = s.children(&[]).await.unwrap();
    assert!(schemas.iter().any(|n| n.label == "public") && !schemas.iter().any(|n| n.label == "information_schema" || n.label.starts_with("pg_")));
    let folders = s.children(&["public".into()]).await.unwrap();
    assert_eq!(folders.iter().map(|n| (n.label.as_str(), n.count)).collect::<Vec<_>>()[..2], [("Tables", Some(2)), ("Views", Some(1))]);
    let tables = s.children(&["public".into(), "Tables".into()]).await.unwrap();
    assert_eq!(tables.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["owner", "pet"]);
    let info = s.table(&["public".into(), "Tables".into(), "pet".into()]).await.unwrap();
    assert_eq!(info.columns.iter().map(|c| (c.name.as_str(), c.ty.as_str(), c.pk)).collect::<Vec<_>>(), [("id", "integer", true), ("owner_id", "integer", false), ("nick", "text", false)]);
    assert_eq!(info.columns[2].default.as_deref(), Some("'rex'::text"));
    assert_eq!((info.foreign_keys[0].columns.clone(), info.foreign_keys[0].target.as_str(), info.foreign_keys[0].target_columns.clone()), (vec!["owner_id".to_string()], "owner", vec!["id".to_string()]));
    assert!(info.indexes.iter().any(|i| i.name == "pet_pkey" && i.columns == ["id"]));
    assert!(info.ddl.contains("create table \"public\".\"pet\"") && info.ddl.to_lowercase().contains("foreign key"), "{}", info.ddl);
    let cols = s.children(&["public".into(), "Tables".into(), "pet".into()]).await.unwrap();
    assert_eq!(cols.len(), 3);
}

#[tokio::test]
#[ignore]
async fn postgres_error_position_reported() {
    let (_s, s) = pg(false).await;
    let sql = "select 1 from nowhere";
    let q = run(&s, sql).await;
    let QueryState::Failed { message, position } = &q.state else { panic!("{:?}", q.state) };
    assert!(message.contains("nowhere"));
    assert_eq!(*position, sql.find("nowhere"));
}

// ---- MySQL and MariaDB ----

use absinthe_db::mysql;

async fn my(image: &str, root_env: &str, read_only: bool) -> (support::Server, mysql::MySqlSession) {
    let s = support::start(image, 3306, &[root_env], &[]);
    let mut p = Profile::new("t", "test", Engine::Mysql);
    (p.host, p.port, p.user, p.ssl) = (Some("127.0.0.1".into()), Some(s.port), Some("root".into()), SslMode::Prefer);
    // The image starts a temporary server first: wait until the real one answers a query.
    support::wait(120, || async {
        let c = mysql::connect(&p, Some("test")).await?;
        let mut q = c.execute("select 1").await?;
        q.all(10).await;
        if matches!(q.state, QueryState::Done { .. }) { Ok(()) } else { Err(absinthe_db::driver::DbError::new("not ready")) }
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let admin = support::wait(60, || mysql::connect(&p, Some("test"))).await;
    run(&admin, "create database if not exists app").await;
    run(&admin, "create table if not exists app.t(a int)").await;
    p.read_only = read_only;
    let session = support::wait(60, || mysql::connect(&p, Some("test"))).await;
    (s, session)
}

const DIGITS: &str = "with d as (select 0 x union all select 1 union all select 2 union all select 3 union all select 4 union all select 5 union all select 6 union all select 7 union all select 8 union all select 9)";

const ENGINES: [(&str, &str); 2] = [("mariadb:latest", "MARIADB_ROOT_PASSWORD=test"), ("mysql:8.4", "MYSQL_ROOT_PASSWORD=test")];

#[tokio::test]
#[ignore]
async fn mysql_large_result_is_streamed_and_cancellable() {
    for (image, env) in ENGINES {
        let (_s, s) = my(image, env, false).await;
        let sql = format!("{DIGITS} select a.x + b.x*10 + c.x*100 + d.x*1000 + e.x*10000 + f.x*100000 + g.x*1000000 from d a, d b, d c, d d, d e, d f, d g");
        let mut q = s.execute(&sql).await.unwrap();
        q.more(1000).await;
        assert_eq!((q.rows.len(), q.state.clone()), (1000, QueryState::Paused { rows: 1000 }), "{image}");
        let t = Instant::now();
        q.cancel();
        assert_eq!(q.state, QueryState::Cancelled);
        let cancelled_in = t.elapsed();
        // The connection is read to its end first (the killed query's leftovers): the next statement follows, a moment later.
        let next = run(&s, "select 42").await;
        assert!(t.elapsed() < Duration::from_secs(15), "{image}: next statement after {:?}", t.elapsed());
        assert!(!next.rows.is_empty(), "{image}: {:?}", next.state);
        assert_eq!(text(&next.rows[0][0]), "42", "{image}");
        assert!(cancelled_in < Duration::from_millis(500), "{image}: {cancelled_in:?}");
    }
}

#[tokio::test]
#[ignore]
async fn mysql_read_only_enforced_by_server() {
    for (image, env) in ENGINES {
        let (_s, s) = my(image, env, true).await;
        assert_eq!(text(&run(&s, "select 1").await.rows[0][0]), "1");
        let q = run(&s, "insert into app.t values (1)").await;
        assert!(matches!(&q.state, QueryState::Failed { message, .. } if message.to_lowercase().contains("read only")), "{image}: {:?}", q.state);
    }
}

#[tokio::test]
#[ignore]
async fn mysql_any_type_displays_as_server_text_and_dialect_is_detected() {
    for (image, env) in ENGINES {
        let (_s, s) = my(image, env, false).await;
        assert_eq!(s.dialect(), if image.starts_with("maria") { absinthe_db::Dialect::MariaDb } else { absinthe_db::Dialect::MySql });
        let q = run(&s, "select cast('2026-12-06 10:00:00' as datetime), 1.50, 7, cast('x' as char), null").await;
        let row: Vec<String> = q.rows[0].iter().map(text).collect();
        assert_eq!(row, ["2026-12-06 10:00:00", "1.50", "7", "x", "NULL"], "{image}");
    }
}

#[tokio::test]
#[ignore]
async fn mysql_introspection_matches_fixture() {
    for (image, env) in ENGINES {
        let (_s, s) = my(image, env, false).await;
        for st in ["create table app.owner(id int primary key auto_increment, name varchar(40) not null, unique key owner_name (name))", "create table app.pet(id int primary key, owner_id int, nick varchar(20) default 'rex', foreign key (owner_id) references app.owner(id))", "create view app.pets as select * from app.pet"] {
            let q = run(&s, st).await;
            assert!(matches!(q.state, QueryState::Done { .. }), "{image}: {st}: {:?}", q.state);
        }
        assert!(s.children(&[]).await.unwrap().iter().any(|n| n.label == "app"));
        let folders = s.children(&["app".into()]).await.unwrap();
        assert_eq!(folders.iter().map(|n| (n.label.as_str(), n.count)).collect::<Vec<_>>()[..2], [("Tables", Some(3)), ("Views", Some(1))], "{image}");
        let info = s.table(&["app".into(), "Tables".into(), "pet".into()]).await.unwrap();
        assert_eq!(info.columns.iter().map(|c| (c.name.as_str(), c.pk)).collect::<Vec<_>>(), [("id", true), ("owner_id", false), ("nick", false)]);
        assert_eq!(info.columns[1].ty, "int(11)".to_string().replace("(11)", "").as_str().to_string().replace("int", if image.starts_with("maria") { "int(11)" } else { "int" }));
        assert_eq!((info.foreign_keys[0].target.as_str(), info.foreign_keys[0].columns.clone()), ("owner", vec!["owner_id".to_string()]), "{image}");
        assert!(info.ddl.to_lowercase().starts_with("create table"), "{image}: {}", info.ddl);
    }
}

// ---- Redis ----

use absinthe_db::redis_kv::{self, Class, RedisData, Resp};

#[tokio::test]
#[ignore]
async fn redis_scan_and_typed_values() {
    let s = support::start("redis:7-alpine", 6379, &[], &["redis-server", "--requirepass", "test"]);
    let mut p = Profile::new("r", "redis", Engine::Redis);
    (p.host, p.port, p.ssl) = (Some("127.0.0.1".into()), Some(s.port), SslMode::Prefer);
    let mut r = support::wait(60, || redis_kv::connect(&p, Some("test"))).await;
    let a = |line: &str| redis_kv::split_args(line).unwrap();
    for line in ["SET greeting hello", "HSET user:1 name ann age 30", "RPUSH jobs a b c", "SADD tags x y", "ZADD board 1 ann 2 bob", "XADD events * kind login", "EXPIRE greeting 1000"] {
        r.command(&a(line)).await.unwrap();
    }
    for i in 0..30 {
        r.command(&a(&format!("SET bulk:{i} v"))).await.unwrap();
    }
    // SCAN pages through, never KEYS.
    let (mut cursor, mut seen) = (0, Vec::new());
    loop {
        let (next, keys) = r.scan("bulk:*", cursor, 10).await.unwrap();
        seen.extend(keys);
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 30);
    let err = r.command(&a("KEYS *")).await.unwrap_err();
    assert!(err.message.contains("SCAN"), "{err}");
    let v = r.value("greeting").await.unwrap();
    assert_eq!((v.data, v.size, v.ttl_ms.is_some()), (RedisData::String { value: "hello".into() }, 5, true));
    let h = r.value("user:1").await.unwrap();
    assert!(matches!(&h.data, RedisData::Hash { fields } if fields.len() == 2 && fields.contains(&("name".into(), "ann".into()))), "{:?}", h.data);
    assert!(matches!(r.value("jobs").await.unwrap().data, RedisData::List { items } if items == ["a", "b", "c"]));
    assert!(matches!(r.value("tags").await.unwrap().data, RedisData::Set { members } if members.len() == 2));
    assert!(matches!(r.value("board").await.unwrap().data, RedisData::ZSet { members } if members[0] == ("ann".into(), "1".into())));
    assert!(matches!(r.value("events").await.unwrap().data, RedisData::Stream { entries } if entries.len() == 1));
    assert_eq!(r.value("missing").await.unwrap().data, RedisData::None);
    assert_eq!(r.command(&a("GET greeting")).await.unwrap(), Resp::Text { text: "hello".into() });
    assert_eq!(redis_kv::classify(&a("FLUSHALL")), Class::Destructive { reason: "FLUSHALL : toutes les bases du serveur seront vidées".into() });
    // A read-only connection refuses writes before sending them.
    let mut ro = p.clone();
    ro.read_only = true;
    let mut ro = redis_kv::connect(&ro, Some("test")).await.unwrap();
    assert!(ro.command(&a("SET x 1")).await.is_err());
    assert_eq!(ro.command(&a("GET greeting")).await.unwrap(), Resp::Text { text: "hello".into() });
}
