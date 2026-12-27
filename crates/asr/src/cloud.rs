use crate::align::Token;
use crate::text::tokens_of;
use crate::{to_chars, Char};
use serde_json::Value;

pub fn chars_of_transcript(v: &Value) -> Vec<Char> {
    let mut out: Vec<Token> = vec![];
    let none = vec![];
    let sentences = v["transcripts"][0]["sentences"].as_array().unwrap_or(&none);
    for w in sentences.iter().flat_map(|s| s["words"].as_array().unwrap_or(&none)) {
        let (a, b) = (w["begin_time"].as_f64().unwrap_or(0.0) / 1000.0, w["end_time"].as_f64().unwrap_or(0.0) / 1000.0);
        let text = format!("{}{}", w["text"].as_str().unwrap_or(""), w["punctuation"].as_str().unwrap_or(""));
        let toks = tokens_of(&text);
        if toks.is_empty() {
            let mark = tokens_of(&format!("字{text}")).pop().map(|t| t.1).unwrap_or_default();
            if let Some(last) = out.last_mut().filter(|l| l.mark.is_empty()) {
                last.mark = mark;
            }
            continue;
        }
        let n = toks.len() as f64;
        for (i, (t, mark)) in toks.into_iter().enumerate() {
            let mut tk = Token::new(&t, &mark);
            tk.s = a + (b - a) * i as f64 / n;
            tk.e = a + (b - a) * (i + 1) as f64 / n;
            out.push(tk);
        }
    }
    to_chars(out)
}
