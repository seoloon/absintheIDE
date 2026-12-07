//! Redis: keys browsed with `SCAN` (never `KEYS`, which blocks the server), values read by type (the first 1 000
//! elements), commands typed by the user classified before they run.
use absinthe_i18n::tr;
use redis::aio::MultiplexedConnection;
use serde::Serialize;

use crate::driver::DbError;
use crate::profile::{Profile, SslMode};
use crate::result::MAX_CELL;
use crate::tls::default_ssl;

/// What a loaded key holds at most.
const FIRST: usize = 1000;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Resp {
    Nil,
    Int { value: i64 },
    Text { text: String },
    Array { items: Vec<Resp> },
    Error { message: String },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RedisData {
    String { value: String },
    Hash { fields: Vec<(String, String)> },
    List { items: Vec<String> },
    Set { members: Vec<String> },
    #[serde(rename = "zset")]
    ZSet { members: Vec<(String, String)> },
    Stream { entries: Vec<Resp> },
    None,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RedisValue {
    pub key: String,
    pub data: RedisData,
    /// Milliseconds left, `None`: no expiry.
    pub ttl_ms: Option<i64>,
    /// Elements (characters of a string).
    pub size: u64,
    /// More elements than the first `FIRST` shown.
    pub truncated: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Class {
    Read,
    Write,
    Destructive { reason: String },
}

pub struct RedisSession {
    conn: MultiplexedConnection,
    read_only: bool,
}

fn fail(e: redis::RedisError) -> DbError {
    DbError::new(e.to_string())
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub async fn connect(p: &Profile, password: Option<&str>) -> Result<RedisSession, DbError> {
    let host = p.host.clone().unwrap_or_else(|| "localhost".into());
    let ssl = if p.ssl == SslMode::Prefer { default_ssl(&host, p.ssh.is_some()) } else { p.ssl };
    // `prefer` on this computer is plain: Redis does not negotiate TLS on its port.
    let (scheme, tail) = match ssl {
        SslMode::Disable | SslMode::Prefer => ("redis", ""),
        SslMode::Require => ("rediss", "#insecure"),
        SslMode::VerifyFull => ("rediss", ""),
    };
    let auth = match (&p.user, password) {
        (Some(u), Some(pw)) => format!("{}:{}@", encode(u), encode(pw)),
        (None, Some(pw)) => format!(":{}@", encode(pw)),
        _ => String::new(),
    };
    let url = format!("{scheme}://{auth}{host}:{}/{}{tail}", p.port.unwrap_or(6379), p.redis_db.unwrap_or(0));
    let client = redis::Client::open(url).map_err(fail)?;
    let conn = client.get_multiplexed_async_connection().await.map_err(fail)?;
    Ok(RedisSession { conn, read_only: p.read_only })
}

fn resp(v: redis::Value) -> Resp {
    use redis::Value::*;
    match v {
        Nil => Resp::Nil,
        Int(i) => Resp::Int { value: i },
        BulkString(b) => Resp::Text { text: lossy(&b) },
        SimpleString(s) => Resp::Text { text: s },
        Okay => Resp::Text { text: "OK".into() },
        Array(items) | Set(items) => Resp::Array { items: items.into_iter().map(resp).collect() },
        Map(pairs) => Resp::Array { items: pairs.into_iter().flat_map(|(k, v)| [resp(k), resp(v)]).collect() },
        Double(d) => Resp::Text { text: d.to_string() },
        Boolean(b) => Resp::Text { text: b.to_string() },
        VerbatimString { text, .. } => Resp::Text { text },
        BigNumber(n) => Resp::Text { text: lossy(&n) },
        ServerError(e) => Resp::Error { message: format!("{e:?}") },
        other => Resp::Text { text: format!("{other:?}") },
    }
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.len().min(MAX_CELL)]).into_owned()
}

/// The command line split like a shell would: words, `"double"` and `'single'` quotes, `\` escapes inside double quotes.
pub fn split_args(line: &str) -> Result<Vec<String>, String> {
    let (mut out, mut cur, mut quote, mut in_word) = (Vec::new(), String::new(), None::<char>, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            (None, '"' | '\'') => (quote, in_word) = (Some(c), true),
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some('n') => cur.push('\n'),
                Some('t') => cur.push('\t'),
                Some(o) => cur.push(o),
                None => return Err(tr!("rs.db.redis_kv.backslash_at_end_of_line").into()),
            },
            (_, c) => (cur.push(c), in_word = true).1,
        }
    }
    if quote.is_some() {
        return Err(tr!("rs.db.redis_kv.unclosed_quote").into());
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

const READS: [&str; 52] = [
    "GET", "MGET", "STRLEN", "GETRANGE", "EXISTS", "TYPE", "TTL", "PTTL", "EXPIRETIME", "PEXPIRETIME", "SCAN", "HSCAN", "SSCAN", "ZSCAN", "HGET", "HMGET", "HGETALL", "HKEYS", "HVALS", "HLEN",
    "HEXISTS", "LRANGE", "LLEN", "LINDEX", "LPOS", "SMEMBERS", "SCARD", "SISMEMBER", "SMISMEMBER", "SRANDMEMBER", "ZRANGE", "ZCARD", "ZSCORE", "ZRANK", "ZREVRANK", "ZCOUNT", "ZRANGEBYSCORE",
    "XRANGE", "XREVRANGE", "XLEN", "DBSIZE", "RANDOMKEY", "PING", "ECHO", "TIME", "INFO", "BITCOUNT", "GETBIT", "OBJECT", "MEMORY", "COMMAND", "LASTSAVE",
];

/// Reads, writes and what cannot be undone. An unknown command is a write.
pub fn classify(argv: &[String]) -> Class {
    let Some(name) = argv.first().map(|c| c.to_ascii_uppercase()) else { return Class::Read };
    let sub = argv.get(1).map(|c| c.to_ascii_uppercase()).unwrap_or_default();
    let destructive = |r: &str| Class::Destructive { reason: r.to_string() };
    match name.as_str() {
        "FLUSHALL" => destructive(tr!("rs.db.redis_kv.flushall_all_the_servers_databases")),
        "FLUSHDB" => destructive(tr!("rs.db.redis_kv.flushdb_the_database_will_be")),
        "DEL" | "UNLINK" if argv.len() > 11 => destructive(&tr!("rs.db.redis_kv.of_keys", name = name, a0 = argv.len() - 1)),
        "CONFIG" if sub == "SET" || sub == "REWRITE" || sub == "RESETSTAT" => destructive(tr!("rs.db.redis_kv.config_the_server_configuration_will")),
        "SHUTDOWN" => destructive(tr!("rs.db.redis_kv.shutdown_the_server_will_be")),
        "SCRIPT" if sub == "FLUSH" => destructive(tr!("rs.db.redis_kv.script_flush_cached_scripts_will")),
        "DEBUG" | "REPLICAOF" | "SLAVEOF" | "ACL" | "MIGRATE" => destructive(&tr!("rs.db.redis_kv.administration_command", name = name)),
        "CONFIG" | "CLIENT" if sub == "GET" || sub == "LIST" || sub == "INFO" => Class::Read,
        "XREAD" if !argv.iter().any(|a| a.eq_ignore_ascii_case("BLOCK")) => Class::Read,
        n if READS.contains(&n) => Class::Read,
        _ => Class::Write,
    }
}

impl RedisSession {
    /// Keys matching `pattern` from `cursor` (`0`: the start); the cursor to continue with, `0` when it is over.
    pub async fn scan(&mut self, pattern: &str, cursor: u64, count: usize) -> Result<(u64, Vec<String>), DbError> {
        let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN").arg(cursor).arg("MATCH").arg(pattern).arg("COUNT").arg(count).query_async(&mut self.conn).await.map_err(fail)?;
        Ok((next, keys))
    }

    pub async fn value(&mut self, key: &str) -> Result<RedisValue, DbError> {
        let c = &mut self.conn;
        let ty: String = redis::cmd("TYPE").arg(key).query_async(c).await.map_err(fail)?;
        let ttl: i64 = redis::cmd("PTTL").arg(key).query_async(c).await.map_err(fail)?;
        let ttl_ms = (ttl >= 0).then_some(ttl);
        let to_pairs = |items: Vec<String>| items.chunks(2).map(|p| (p[0].clone(), p.get(1).cloned().unwrap_or_default())).collect::<Vec<_>>();
        let (data, size) = match ty.as_str() {
            "string" => {
                let v: Vec<u8> = redis::cmd("GET").arg(key).query_async(c).await.map_err(fail)?;
                let len = v.len() as u64;
                (RedisData::String { value: lossy(&v) }, len)
            }
            "hash" => {
                let n: u64 = redis::cmd("HLEN").arg(key).query_async(c).await.map_err(fail)?;
                let (_, flat): (u64, Vec<String>) = redis::cmd("HSCAN").arg(key).arg(0).arg("COUNT").arg(FIRST).query_async(c).await.map_err(fail)?;
                (RedisData::Hash { fields: to_pairs(flat) }, n)
            }
            "list" => {
                let n: u64 = redis::cmd("LLEN").arg(key).query_async(c).await.map_err(fail)?;
                let items: Vec<String> = redis::cmd("LRANGE").arg(key).arg(0).arg(FIRST - 1).query_async(c).await.map_err(fail)?;
                (RedisData::List { items }, n)
            }
            "set" => {
                let n: u64 = redis::cmd("SCARD").arg(key).query_async(c).await.map_err(fail)?;
                let (_, members): (u64, Vec<String>) = redis::cmd("SSCAN").arg(key).arg(0).arg("COUNT").arg(FIRST).query_async(c).await.map_err(fail)?;
                (RedisData::Set { members }, n)
            }
            "zset" => {
                let n: u64 = redis::cmd("ZCARD").arg(key).query_async(c).await.map_err(fail)?;
                let flat: Vec<String> = redis::cmd("ZRANGE").arg(key).arg(0).arg(FIRST - 1).arg("WITHSCORES").query_async(c).await.map_err(fail)?;
                (RedisData::ZSet { members: to_pairs(flat) }, n)
            }
            "stream" => {
                let n: u64 = redis::cmd("XLEN").arg(key).query_async(c).await.map_err(fail)?;
                let v: redis::Value = redis::cmd("XRANGE").arg(key).arg("-").arg("+").arg("COUNT").arg(FIRST).query_async(c).await.map_err(fail)?;
                let Resp::Array { items } = resp(v) else { return Err(DbError::new(tr!("rs.db.redis_kv.unexpected_xrange_answer"))) };
                (RedisData::Stream { entries: items }, n)
            }
            _ => (RedisData::None, 0),
        };
        let shown = match &data {
            RedisData::Hash { fields } => fields.len() as u64,
            RedisData::List { items } => items.len() as u64,
            RedisData::Set { members } => members.len() as u64,
            RedisData::ZSet { members } => members.len() as u64,
            RedisData::Stream { entries } => entries.len() as u64,
            _ => size,
        };
        Ok(RedisValue { key: key.to_string(), data, ttl_ms, size, truncated: shown < size })
    }

    /// Runs one command. `KEYS` is refused; a connection set read-only refuses everything that is not a read. The caller
    /// asks the user first for anything `classify` calls destructive.
    pub async fn command(&mut self, argv: &[String]) -> Result<Resp, DbError> {
        let Some(name) = argv.first() else { return Err(DbError::new(tr!("rs.db.redis_kv.empty_command"))) };
        if name.eq_ignore_ascii_case("KEYS") {
            return Err(DbError::new(tr!("rs.db.redis_kv.keys_blocks_the_server_on")));
        }
        if self.read_only && classify(argv) != Class::Read {
            return Err(DbError::new(tr!("rs.db.redis_kv.read_only_connection_only_reads")));
        }
        let mut cmd = redis::cmd(name);
        for a in &argv[1..] {
            cmd.arg(a.as_str());
        }
        let v: redis::Value = cmd.query_async(&mut self.conn).await.map_err(fail)?;
        Ok(resp(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(line: &str) -> Vec<String> {
        split_args(line).unwrap()
    }

    #[test]
    fn classify_destructive_commands() {
        for line in ["FLUSHALL", "flushdb", "CONFIG SET maxmemory 1", "SHUTDOWN NOSAVE", "SCRIPT FLUSH", "DEL a b c d e f g h i j k"] {
            assert!(matches!(classify(&argv(line)), Class::Destructive { .. }), "{line}");
        }
        for line in ["GET a", "hgetall h", "SCAN 0", "CONFIG GET *", "XREAD COUNT 2 STREAMS s 0", "INFO"] {
            assert_eq!(classify(&argv(line)), Class::Read, "{line}");
        }
        for line in ["SET a 1", "DEL a b", "HSET h f v", "XREAD BLOCK 0 STREAMS s $", "SOMETHINGNEW x"] {
            assert_eq!(classify(&argv(line)), Class::Write, "{line}");
        }
    }

    #[test]
    fn arguments_split_like_a_shell() {
        assert_eq!(argv(r#"SET "a b" 'c d' e\f"#), ["SET", "a b", "c d", r"e\f"]);
        assert_eq!(argv(r#"SET k "say \"hi\"""#), ["SET", "k", "say \"hi\""]);
        assert_eq!(argv(r#"SET k """#), ["SET", "k", ""]);
        assert!(split_args("SET 'oops").is_err());
    }
}
