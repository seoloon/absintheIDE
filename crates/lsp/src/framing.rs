//! JSON-RPC framing shared by LSP and DAP: `Content-Length: n\r\n` headers, an empty line, then `n`
//! bytes of JSON.

use absinthe_i18n::tr;
use std::io;

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Larger messages are refused: a misbehaving process must not make the core allocate without bound.
pub const MAX_MESSAGE: usize = 64 << 20;

/// Lines without a colon skipped before a message's headers.
const STRAY: usize = 16;

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// The next message; `None` when the stream ends cleanly between two messages.
pub async fn read_message<R: AsyncBufRead + Unpin>(r: &mut R) -> io::Result<Option<Value>> {
    let mut length = None;
    let mut line = String::new();
    let mut first = true;
    let mut stray = 0;
    loop {
        line.clear();
        // Header lines are short; a stream of non-LSP text (a crashing proxy) is cut by the length check.
        let n = (&mut *r).take(1024).read_line(&mut line).await?;
        if n == 0 {
            return if first { Ok(None) } else { Err(io::ErrorKind::UnexpectedEof.into()) };
        }
        first = false;
        let header = line.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            // A line the server printed on stdout before a message (Tailwind's « Listening for messages... »): skipped.
            // shortcut: dropped without a trace, and at most `STRAY` of them in a row; log them if a server needs diagnosing.
            if length.is_none() && stray < STRAY {
                stray += 1;
                continue;
            }
            return Err(invalid(tr!("rs.lsp.framing.invalid_header", header = format!("{:?}", header))));
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse::<usize>().map_err(|_| invalid(tr!("rs.lsp.framing.invalid_length", header = format!("{:?}", header))))?);
        }
    }
    let length = length.ok_or_else(|| invalid(tr!("rs.lsp.framing.missing_content_length_header")))?;
    if length > MAX_MESSAGE {
        return Err(invalid(tr!("rs.lsp.framing.message_too_large_bytes", length = length)));
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map(Some).map_err(|e| invalid(e.to_string()))
}

pub async fn write_message<W: AsyncWrite + Unpin>(w: &mut W, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg)?;
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(&body);
    w.write_all(&out).await?;
    w.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::BufReader;

    async fn read_all(bytes: &[u8]) -> Vec<io::Result<Option<Value>>> {
        let mut r = BufReader::new(bytes);
        let mut out = Vec::new();
        loop {
            let m = read_message(&mut r).await;
            let stop = !matches!(m, Ok(Some(_)));
            out.push(m);
            if stop {
                return out;
            }
        }
    }

    #[tokio::test]
    async fn roundtrip_several_messages() {
        let mut buf = Vec::new();
        let msgs = [json!({"jsonrpc": "2.0", "id": 1, "method": "a", "params": {"t": "é😀"}}), json!({"jsonrpc": "2.0", "method": "b"})];
        for m in &msgs {
            write_message(&mut buf, m).await.unwrap();
        }
        let got = read_all(&buf).await;
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].as_ref().unwrap().as_ref(), Some(&msgs[0]));
        assert_eq!(got[1].as_ref().unwrap().as_ref(), Some(&msgs[1]));
        assert!(matches!(got[2], Ok(None)));
    }

    #[tokio::test]
    async fn header_case_and_content_type_are_accepted() {
        let raw = b"content-length: 2\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}";
        let got = read_all(raw).await;
        assert_eq!(got[0].as_ref().unwrap(), &Some(json!({})));
    }

    #[tokio::test]
    async fn eof_between_messages_is_none() {
        assert!(matches!(read_all(b"").await[0], Ok(None)));
        // Ending inside a message is an error, not a clean end.
        assert!(read_all(b"Content-Length: 10\r\n\r\n{}").await[0].is_err());
        assert!(read_all(b"Content-Length: 2\r\n").await[0].is_err());
    }

    #[tokio::test]
    async fn missing_content_length_is_an_error() {
        // What rustup's proxy prints when the rust-analyzer component is missing.
        let raw = b"error: Unknown binary 'rust-analyzer.exe' in official toolchain\r\n\r\n";
        assert_eq!(read_all(raw).await[0].as_ref().unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn a_line_printed_before_a_message_is_skipped() {
        let raw = b"Listening for messages...\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(read_all(raw).await[0].as_ref().unwrap(), &Some(json!({})));
        let endless = "no colon here\n".repeat(40);
        assert!(read_all(endless.as_bytes()).await[0].is_err(), "not forever");
    }

    #[tokio::test]
    async fn oversized_message_is_refused() {
        let raw = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1);
        assert_eq!(read_all(raw.as_bytes()).await[0].as_ref().unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
