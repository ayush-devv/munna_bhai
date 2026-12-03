//! Minimal Server-Sent Events framing.
//!
//! Buffers raw bytes and only decodes complete events, so a UTF-8 character
//! split across two network chunks is never corrupted.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some((end, sep_len)) = find_boundary(&self.buf) {
            let block: Vec<u8> = self.buf.drain(..end + sep_len).take(end).collect();
            if let Some(ev) = parse_block(&String::from_utf8_lossy(&block)) {
                out.push(ev);
            }
        }
        out
    }
}

/// Finds the first blank line (`\n\n` or `\r\n\r\n`); returns (block_end, separator_len).
fn find_boundary(buf: &[u8]) -> Option<(usize, usize)> {
    let lf = buf.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

fn parse_block(block: &str) -> Option<SseEvent> {
    let mut event = None;
    let mut data: Vec<&str> = Vec::new();
    for line in block.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => event = Some(value.to_string()),
            "data" => data.push(value),
            _ => {}
        }
    }
    if event.is_none() && data.is_empty() {
        return None;
    }
    Some(SseEvent {
        event,
        data: data.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_events_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"event: ping\nda").is_empty());
        let evs = p.push(b"ta: {}\n\nevent: x\ndata: 1\n\n");
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].event.as_deref(), Some("ping"));
        assert_eq!(evs[0].data, "{}");
        assert_eq!(evs[1].data, "1");
    }

    #[test]
    fn multibyte_char_split_across_chunks() {
        let full = "data: {\"t\":\"héllo — ✓\"}\n\n".as_bytes();
        // split inside the 3-byte '✓'
        let cut = full.len() - 6;
        let mut p = SseParser::default();
        assert!(p.push(&full[..cut]).is_empty());
        let evs = p.push(&full[cut..]);
        assert_eq!(evs[0].data, "{\"t\":\"héllo — ✓\"}");
    }

    #[test]
    fn crlf_and_comments() {
        let mut p = SseParser::default();
        let evs = p.push(b": keepalive\r\n\r\nevent: a\r\ndata: b\r\n\r\n");
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].event.as_deref(), Some("a"));
        assert_eq!(evs[0].data, "b");
    }
}
