
pub mod asr_text;
pub mod captions;
pub mod marks;
pub mod plan;
pub mod script;
pub mod transcript;
pub mod two;
pub mod voice;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Char(pub String, pub f64, pub f64, pub String);

impl Char {
    pub fn new(text: &str, start: f64, end: f64, punct: &str) -> Self {
        Char(text.into(), start, end, punct.into())
    }
    pub fn mid(&self) -> f64 {
        (self.1 + self.2) / 2.0
    }
}

pub type Range = (f64, f64);

pub(crate) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub(crate) fn r3(s: f64) -> f64 {
    js_round(s * 1000.0) / 1000.0
}

pub(crate) fn is_han(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2FDF | 0x3005 | 0x3007 | 0x3021..=0x3029 | 0x3038..=0x303B
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3134F)
}

pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}
