//! ACP framing: one JSON-RPC message per line (UTF-8, `\n`), empty lines ignored.

use absinthe_i18n::tr;
use std::io;

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Longer lines are refused: a misbehaving agent must not make the core allocate without bound.
pub const MAX_LINE: usize = 64 << 20;

/// The next non-empty line, without its end; `None` at the end of the stream.
pub async fn read_line<R: AsyncBufRead + Unpin>(r: &mut R) -> io::Result<Option<String>> {
    read_line_max(r, MAX_LINE).await
}

async fn read_line_max<R: AsyncBufRead + Unpin>(r: &mut R, max: usize) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut *r).take(max as u64 + 1).read_until(b'\n', &mut buf).await?;
        if n == 0 {
            return Ok(None);
        }
        if buf.last() != Some(&b'\n') && buf.len() > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, tr!("rs.agents.framing.line_over_bytes", max = max)));
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim_end_matches(['\r', '\n']);
        if !line.trim().is_empty() {
            return Ok(Some(line.to_string()));
        }
    }
}

/// `msg` on one line (serde never writes a raw newline inside JSON).
pub async fn write_message<W: AsyncWrite + Unpin>(w: &mut W, msg: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(msg)?;
    line.push(b'\n');
    w.write_all(&line).await?;
    w.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn split_and_partial_lines() {
        let mut bytes = Vec::new();
        write_message(&mut bytes, &json!({"jsonrpc": "2.0", "id": 1, "method": "a", "params": {"t": "é😀\nx"}})).await.unwrap();
        bytes.extend_from_slice(b"\n  \r\n{\"b\":2}\r\n{\"c\"");
        bytes.extend_from_slice(b":3}");
        // A 3-byte buffer: every line arrives in pieces, cut inside the multi-byte characters too.
        let mut r = BufReader::with_capacity(3, &bytes[..]);
        let first = read_line(&mut r).await.unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&first).unwrap()["params"]["t"], "é😀\nx");
        assert_eq!(read_line(&mut r).await.unwrap().as_deref(), Some("{\"b\":2}"));
        // The last line may end without a newline.
        assert_eq!(read_line(&mut r).await.unwrap().as_deref(), Some("{\"c\":3}"));
        assert_eq!(read_line(&mut r).await.unwrap(), None);

        let mut long = BufReader::with_capacity(4, &b"0123456789\nok\n"[..]);
        assert_eq!(read_line_max(&mut long, 8).await.unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut exact = BufReader::new(&b"01234567\n"[..]);
        assert_eq!(read_line_max(&mut exact, 8).await.unwrap().as_deref(), Some("01234567"));
    }
}
