//! Bounded CSV/TSV parsing for the table preview.

/// Default streaming cap: only the first 1 MiB of a CSV file is previewed.
pub const CSV_STREAM_CAP: usize = 1024 * 1024;

/// A parsed (possibly truncated) table. Every row has exactly
/// `headers.len()` cells (short rows are padded with empty strings).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CsvTable {
    /// Column names: the first row when it looks like a header, otherwise
    /// synthesized `Column 1..N`.
    pub headers: Vec<String>,
    /// Data rows.
    pub rows: Vec<Vec<String>>,
    /// The input exceeded `max_bytes`; only a prefix was parsed.
    pub truncated: bool,
}

/// Pick the delimiter that occurs most often in the first line (outside
/// quotes) among `,`, tab, `;` and `|`; ties and no hits favour `,`.
fn sniff_delimiter(data: &[u8]) -> u8 {
    let mut counts = [0usize; 4];
    const CANDIDATES: [u8; 4] = *b",\t;|";
    let mut quoted = false;
    for &b in data.iter().take(64 * 1024) {
        match b {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => break,
            _ if !quoted => {
                if let Some(i) = CANDIDATES.iter().position(|&c| c == b) {
                    counts[i] += 1;
                }
            }
            _ => {}
        }
    }
    let mut best = 0;
    for i in 1..CANDIDATES.len() {
        if counts[i] > counts[best] {
            best = i;
        }
    }
    CANDIDATES[best]
}

/// Header heuristic (same as the upstream preview): the first row is a header
/// when the file starts with a letter or a quote.
fn looks_like_header(data: &[u8]) -> bool {
    let s = String::from_utf8_lossy(&data[..data.len().min(8)]);
    s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '"')
}

/// Parse at most `max_bytes` of `bytes` as CSV (delimiter sniffed, ragged rows
/// tolerated, invalid UTF-8 replaced). When truncating, the prefix is cut back
/// to the last line break so no half row is shown.
pub fn parse_csv(bytes: &[u8], max_bytes: usize) -> CsvTable {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let truncated = bytes.len() > max_bytes;
    let mut data = &bytes[..bytes.len().min(max_bytes)];
    if truncated && let Some(nl) = data.iter().rposition(|&b| b == b'\n') {
        data = &data[..=nl];
    }
    let has_header = looks_like_header(data);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(sniff_delimiter(data))
        .from_reader(data);
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut rec = csv::ByteRecord::new();
    loop {
        match reader.read_byte_record(&mut rec) {
            Ok(true) => records.push(
                rec.iter()
                    .map(|f| String::from_utf8_lossy(f).into_owned())
                    .collect(),
            ),
            Ok(false) => break,
            Err(e) => {
                tracing::debug!(error = %e, "csv parse stopped");
                break;
            }
        }
    }
    let mut headers = if has_header && !records.is_empty() {
        records.remove(0)
    } else {
        Vec::new()
    };
    let width = records.iter().map(Vec::len).max().unwrap_or(0).max(headers.len());
    for i in headers.len()..width {
        headers.push(format!("Column {}", i + 1));
    }
    for r in &mut records {
        r.resize(width, String::new());
    }
    CsvTable {
        headers,
        rows: records,
        truncated,
    }
}

/// Parse a cell as a number only when it round-trips exactly (so `007`,
/// `1e3` and `1.50` stay text and sort as strings), mirroring the upstream view.
pub fn cell_number(cell: &str) -> Option<f64> {
    let v: f64 = cell.parse().ok()?;
    (v.is_finite() && v.to_string() == cell).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_quotes_and_padding() {
        let t = parse_csv(b"name,size\nzenterm,1\n\"q,uoted\",2\nshort\n", CSV_STREAM_CAP);
        assert_eq!(t.headers, vec!["name", "size"]);
        assert_eq!(t.rows[1], vec!["q,uoted", "2"]);
        assert_eq!(t.rows[2], vec!["short", ""]);
        assert!(!t.truncated);
    }

    #[test]
    fn headerless_gets_synthesized_columns() {
        let t = parse_csv(b"1,2,3\n4,5\n", CSV_STREAM_CAP);
        assert_eq!(t.headers, vec!["Column 1", "Column 2", "Column 3"]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1], vec!["4", "5", ""]);
    }

    #[test]
    fn tsv_and_semicolons() {
        assert_eq!(parse_csv(b"a\tb\n1\t2\n", 100).rows[0], vec!["1", "2"]);
        assert_eq!(parse_csv(b"a;b\n1;2\n", 100).rows[0], vec!["1", "2"]);
    }

    #[test]
    fn truncation_cuts_at_line_break() {
        let mut data = b"h\n".to_vec();
        for i in 0..1000 {
            data.extend_from_slice(format!("row{i}\n").as_bytes());
        }
        let t = parse_csv(&data, 100);
        assert!(t.truncated);
        assert!(t.rows.iter().all(|r| r[0].starts_with("row") && r[0].len() > 3));
        assert!(parse_csv(&vec![b'a'; 3 << 20], 1 << 20).truncated);
    }

    #[test]
    fn bom_and_invalid_utf8() {
        let t = parse_csv(b"\xEF\xBB\xBFx,y\n\xff,2\n", 100);
        assert_eq!(t.headers, vec!["x", "y"]);
        assert_eq!(t.rows[0][0], "\u{FFFD}");
    }

    #[test]
    fn numbers_round_trip_only() {
        assert_eq!(cell_number("42"), Some(42.0));
        assert_eq!(cell_number("1.5"), Some(1.5));
        assert_eq!(cell_number("007"), None);
        assert_eq!(cell_number("1e3"), None);
        assert_eq!(cell_number("NaN"), None);
    }
}
