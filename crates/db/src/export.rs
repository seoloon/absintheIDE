//! Results out to a file: CSV (RFC 4180), JSON, Markdown, written row by row (a big result never sits in memory twice).
use std::io::{self, Write};

use crate::result::{Cell, Column, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
    Markdown,
}

fn text(c: &Cell) -> Option<&str> {
    match c {
        Cell::Null => None,
        Cell::Text { text } => Some(text.as_str()),
        Cell::Truncated { head, .. } => Some(head.as_str()),
    }
}

/// `null`: what an SQL NULL becomes in CSV and Markdown (an empty field, or `\N`).
pub fn write<'a>(columns: &[Column], rows: impl IntoIterator<Item = &'a Row>, format: Format, null: &str, out: &mut impl Write) -> io::Result<()> {
    match format {
        Format::Csv => {
            let field = |s: &str| if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
            write!(out, "{}\r\n", columns.iter().map(|c| field(&c.name)).collect::<Vec<_>>().join(","))?;
            for row in rows {
                write!(out, "{}\r\n", row.iter().map(|c| text(c).map_or_else(|| null.to_string(), field)).collect::<Vec<_>>().join(","))?;
            }
        }
        Format::Json => {
            out.write_all(b"[")?;
            for (n, row) in rows.into_iter().enumerate() {
                let obj: serde_json::Map<String, serde_json::Value> = columns.iter().zip(row).map(|(c, v)| (c.name.clone(), text(v).map_or(serde_json::Value::Null, |t| t.into()))).collect();
                write!(out, "{}{}", if n == 0 { "" } else { "," }, serde_json::Value::Object(obj))?;
            }
            out.write_all(b"]\n")?;
        }
        Format::Markdown => {
            let cell = |s: &str| s.replace('|', "\\|").replace('\n', " ");
            writeln!(out, "| {} |", columns.iter().map(|c| cell(&c.name)).collect::<Vec<_>>().join(" | "))?;
            writeln!(out, "|{}|", columns.iter().map(|_| " --- ").collect::<Vec<_>>().join("|"))?;
            for row in rows {
                writeln!(out, "| {} |", row.iter().map(|c| text(c).map_or_else(|| null.to_string(), cell)).collect::<Vec<_>>().join(" | "))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Vec<Column>, Vec<Row>) {
        let col = |n: &str| Column { name: n.into(), ty: String::new() };
        (vec![col("a"), col("b")], vec![vec![Cell::text("x,y"), Cell::Null], vec![Cell::text("say \"hi\"\nthere"), Cell::text("1")]])
    }
    fn out(f: Format, null: &str) -> String {
        let (c, r) = sample();
        let mut v = Vec::new();
        write(&c, &r, f, null, &mut v).unwrap();
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn csv_quotes_and_nulls() {
        assert_eq!(out(Format::Csv, ""), "a,b\r\n\"x,y\",\r\n\"say \"\"hi\"\"\nthere\",1\r\n");
        assert!(out(Format::Csv, "\\N").contains("\"x,y\",\\N"));
    }

    #[test]
    fn json_and_markdown() {
        assert_eq!(out(Format::Json, ""), "[{\"a\":\"x,y\",\"b\":null},{\"a\":\"say \\\"hi\\\"\\nthere\",\"b\":\"1\"}]\n");
        assert!(out(Format::Markdown, "NULL").starts_with("| a | b |\n| --- | --- |\n| x,y | NULL |"));
    }
}
