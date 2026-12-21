//! In-memory conversation state. Images live only in `current` (the latest capture);
//! earlier captures are kept as short text summaries.

use std::collections::VecDeque;

use crate::assist_mode::AssistMode;
use crate::preprocess::Prepared;

pub const MAX_PRIOR: usize = 3;
pub const MAX_EXCHANGES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorSummary {
    pub read_line: String,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone)]
pub struct Capture {
    pub hash: u64,
    /// `None` after a cache hit (nothing was encoded); filled lazily before a follow-up.
    pub prepared: Option<Prepared>,
    pub exchanges: Vec<Exchange>,
}

#[derive(Debug)]
pub struct Session {
    prior: VecDeque<PriorSummary>,
    current: Option<Capture>,
    active_mode: AssistMode,
}

/// Everything the prompt builder needs for one request.
#[derive(Debug, Clone)]
pub struct PromptContext {
    pub prior: Vec<PriorSummary>,
    pub prepared: Prepared,
    /// Exchanges before the one being asked now.
    pub exchanges: Vec<Exchange>,
    pub question: String,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            prior: VecDeque::new(),
            current: None,
            active_mode: AssistMode::Default,
        }
    }
}

impl Session {
    /// A new capture becomes current; the previous one is summarised — unless it is the same
    /// screen, which would only duplicate the current context.
    pub fn start_capture(&mut self, hash: u64, prepared: Option<Prepared>, mode: AssistMode) {
        if let Some(old) = self.current.take() {
            if old.hash == hash {
                self.current = Some(Capture {
                    hash,
                    prepared: prepared.or(old.prepared),
                    exchanges: Vec::new(),
                });
                self.active_mode = mode;
                return;
            }
            if let Some(last) = old.exchanges.last() {
                let first = &old.exchanges[0].answer;
                self.prior.push_back(PriorSummary {
                    read_line: read_line(first),
                    answer: last.answer.clone(),
                });
                while self.prior.len() > MAX_PRIOR {
                    self.prior.pop_front();
                }
            }
        }
        self.current = Some(Capture {
            hash,
            prepared,
            exchanges: Vec::new(),
        });
        self.active_mode = mode;
    }

    pub fn capture_mode(&self) -> AssistMode {
        self.active_mode
    }

    pub fn current_hash(&self) -> Option<u64> {
        self.current.as_ref().map(|c| c.hash)
    }

    pub fn current_prepared(&self) -> Option<&Prepared> {
        self.current.as_ref().and_then(|c| c.prepared.as_ref())
    }

    /// Attaches a lazily-prepared image to the current capture (if it still matches).
    pub fn set_prepared(&mut self, p: Prepared) {
        if let Some(cur) = self.current.as_mut().filter(|c| c.hash == p.hash) {
            cur.prepared = Some(p);
        }
    }

    /// Index the next answer will occupy for the current capture.
    pub fn next_index(&self) -> Option<usize> {
        self.current
            .as_ref()
            .map(|c| c.exchanges.len().min(MAX_EXCHANGES))
    }

    /// Context for answering `question` as exchange `index` of the current capture.
    pub fn context(&self, index: usize, question: &str) -> Option<PromptContext> {
        let cur = self.current.as_ref()?;
        let upto = index.min(cur.exchanges.len());
        Some(PromptContext {
            prior: self.prior.iter().cloned().collect(),
            prepared: cur.prepared.clone()?,
            exchanges: cur.exchanges[..upto].to_vec(),
            question: question.to_string(),
        })
    }

    /// Records (or, for an escalation, replaces) the answer at `index`.
    /// Returns the slot the answer now occupies — which differs from `index` once the capture
    /// is full and an old exchange was dropped — or `None` if the capture changed in the
    /// meantime (hash mismatch) and nothing was recorded.
    pub fn record(
        &mut self,
        capture_hash: u64,
        index: usize,
        question: String,
        answer: String,
    ) -> Option<usize> {
        let cur = self.current.as_mut().filter(|c| c.hash == capture_hash)?;
        let ex = Exchange { question, answer };
        if index < cur.exchanges.len() {
            cur.exchanges[index] = ex;
            cur.exchanges.truncate(index + 1);
            Some(index)
        } else {
            if cur.exchanges.len() >= MAX_EXCHANGES {
                cur.exchanges.remove(1.min(cur.exchanges.len() - 1));
            }
            cur.exchanges.push(ex);
            Some(cur.exchanges.len() - 1)
        }
    }

    /// History list for the panel (oldest first).
    pub fn current_exchanges(&self) -> &[Exchange] {
        self.current
            .as_ref()
            .map(|c| c.exchanges.as_slice())
            .unwrap_or(&[])
    }
}

/// First line of an answer, with a leading "READ:" label stripped.
pub fn read_line(answer: &str) -> String {
    let first = answer
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let stripped = first
        .trim_start_matches(|c: char| c == '*' || c == '#' || c.is_whitespace())
        .trim_start_matches("1.")
        .trim();
    let stripped = stripped
        .strip_prefix("READ:")
        .or_else(|| stripped.strip_prefix("READ**:"))
        .unwrap_or(stripped)
        .trim_start_matches('*')
        .trim();
    stripped.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    fn prep(hash: u64) -> Prepared {
        Prepared {
            image: Bytes::from_static(b"img"),
            media_type: "image/webp",
            ocr: None,
            hash,
            dims: (10, 10),
        }
    }

    #[test]
    fn followups_accumulate_and_new_capture_summarises() {
        let mut s = Session::default();
        s.start_capture(1, Some(prep(1)), AssistMode::Default);
        s.record(1, 0, String::new(), "READ: an IDE\nANSWER: 42".into());
        assert_eq!(s.next_index(), Some(1));
        s.record(1, 1, "why?".into(), "because".into());
        let ctx = s.context(2, "and?").unwrap();
        assert_eq!(ctx.exchanges.len(), 2);

        s.start_capture(2, Some(prep(2)), AssistMode::Default);
        let ctx = s.context(0, "").unwrap();
        assert_eq!(
            ctx.prior,
            vec![PriorSummary {
                read_line: "an IDE".into(),
                answer: "because".into()
            }]
        );
        assert!(ctx.exchanges.is_empty());
    }

    #[test]
    fn escalation_replaces_answer_and_stale_capture_is_ignored() {
        let mut s = Session::default();
        s.start_capture(1, Some(prep(1)), AssistMode::Default);
        s.record(1, 0, String::new(), "weak".into());
        s.record(1, 0, String::new(), "strong".into());
        assert_eq!(s.current_exchanges().len(), 1);
        assert_eq!(s.current_exchanges()[0].answer, "strong");
        s.record(99, 1, "q".into(), "from an old capture".into());
        assert_eq!(s.current_exchanges().len(), 1);
    }

    #[test]
    fn record_reports_the_slot_used_once_full() {
        let mut s = Session::default();
        s.start_capture(1, Some(prep(1)), crate::assist_mode::AssistMode::Default);
        for i in 0..MAX_EXCHANGES {
            assert_eq!(s.record(1, i, format!("q{i}"), format!("a{i}")), Some(i));
        }
        // Full: the next answer is requested at MAX_EXCHANGES but lands in the last slot.
        let slot = s.record(1, MAX_EXCHANGES, "q8".into(), "weak".into());
        assert_eq!(slot, Some(MAX_EXCHANGES - 1));
        // Replacing that slot (an escalation) must not drop yet another exchange.
        assert_eq!(
            s.record(1, slot.unwrap(), "q8".into(), "strong".into()),
            slot
        );
        let ex = s.current_exchanges();
        assert_eq!(ex.len(), MAX_EXCHANGES);
        assert_eq!(ex.last().unwrap().answer, "strong");
        assert!(ex.iter().all(|e| e.answer != "weak"));
        // Context for re-asking that slot excludes the rejected answer.
        let ctx = s.context(slot.unwrap(), "q8").unwrap();
        assert!(ctx
            .exchanges
            .iter()
            .all(|e| e.answer != "weak" && e.answer != "strong"));
        assert_eq!(s.record(99, 0, String::new(), "stale".into()), None);
    }

    #[test]
    fn recapturing_same_screen_does_not_summarise_itself() {
        let mut s = Session::default();
        s.start_capture(5, Some(prep(5)), AssistMode::Default);
        s.record(5, 0, String::new(), "READ: x".into());
        s.start_capture(5, None, AssistMode::Default); // cache hit on the same screen: image kept
        let ctx = s.context(0, "").unwrap();
        assert!(ctx.prior.is_empty());
        assert_eq!(ctx.prepared.hash, 5);
    }

    #[test]
    fn prior_is_bounded() {
        let mut s = Session::default();
        for h in 0..6 {
            s.start_capture(h, Some(prep(h)), AssistMode::Default);
            s.record(h, 0, String::new(), format!("READ: screen {h}"));
        }
        s.start_capture(100, Some(prep(100)), AssistMode::Default);
        assert_eq!(s.context(0, "").unwrap().prior.len(), MAX_PRIOR);
    }

    #[test]
    fn read_line_variants() {
        assert_eq!(read_line("READ: a terminal\nmore"), "a terminal");
        assert_eq!(read_line("1. READ: a page"), "a page");
        assert_eq!(read_line("**READ:** a doc"), "a doc");
        assert_eq!(read_line("\n\nplain"), "plain");
    }
}
