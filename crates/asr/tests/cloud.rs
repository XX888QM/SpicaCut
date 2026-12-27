use asr::chars_of_transcript;
use serde_json::json;

#[test]
fn punctuation_only_word_goes_to_previous_char() {
    let v = json!({ "transcripts": [{ "sentences": [{ "words": [
        { "begin_time": 0, "end_time": 300, "text": "好", "punctuation": "" },
        { "begin_time": 300, "end_time": 300, "text": "", "punctuation": "？" } ] }] }] });
    let c = chars_of_transcript(&v);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].3, "？");
    assert!(chars_of_transcript(&json!({})).is_empty());
}
