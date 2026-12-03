use crate::preprocess::{OcrText, Prepared};
use bytes::Bytes;

const MAX_TURNS: usize = 3;

#[derive(Debug, Clone)]
pub struct Turn {
    pub read_line: String,
    pub ocr_text: String,
    pub answer: String,
    pub image_webp: Option<Bytes>,
}

#[derive(Debug, Default)]
pub struct Session {
    turns: Vec<Turn>,
    last_prepared: Option<Prepared>,
    last_follow_up_note: String,
}

impl Session {
    pub fn set_last_prepared(&mut self, p: Prepared) {
        self.last_prepared = Some(p);
    }

    pub fn last_prepared(&self) -> Option<&Prepared> {
        self.last_prepared.as_ref()
    }

    pub fn set_follow_up_note(&mut self, note: String) {
        self.last_follow_up_note = note;
    }

    pub fn follow_up_note(&self) -> &str {
        &self.last_follow_up_note
    }

    pub fn push_turn(&mut self, read_line: String, ocr: Option<OcrText>, answer: String, webp: Bytes) {
        if self.turns.len() >= MAX_TURNS {
            self.turns.remove(0);
        }
        // Strip images from older turns — only the latest keeps None until next push strips current
        for t in self.turns.iter_mut() {
            t.image_webp = None;
        }
        self.turns.push(Turn {
            read_line: read_line.clone(),
            ocr_text: ocr.map(|OcrText(s)| s).unwrap_or_default(),
            answer,
            image_webp: Some(webp),
        });
        self.last_follow_up_note.clear();
    }

    pub fn turns_for_prompt(&self) -> Vec<Turn> {
        self.turns
            .iter()
            .map(|t| Turn {
                read_line: t.read_line.clone(),
                ocr_text: t.ocr_text.clone(),
                answer: t.answer.clone(),
                image_webp: None,
            })
            .collect()
    }
}