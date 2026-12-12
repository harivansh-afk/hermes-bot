use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchOutcome {
    Submitted,
    TimedOut,
    Cancelled,
}

#[derive(Deserialize)]
pub struct BatchResult {
    pub responses: Vec<BatchResponse>,
    pub outcome: BatchOutcome,
}

#[derive(Deserialize)]
pub struct BatchResponse {
    pub question: String,
    pub choices_offered: Option<Vec<String>>,
    pub user_response: Option<BatchValue>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum BatchValue {
    One(String),
    Many(Vec<String>),
}

impl BatchResult {
    pub fn decode(result: &str) -> Option<Self> {
        serde_json::from_str(result).ok()
    }
}

pub fn encode_multi_answer(parts: &[String]) -> String {
    serde_json::to_string(parts).expect("strings serialize")
}

pub fn decode_multi_answer(value: &str) -> Vec<String> {
    serde_json::from_str(value).unwrap_or_else(|_| vec![value.to_owned()])
}

#[cfg(test)]
mod tests {
    use super::{decode_multi_answer, encode_multi_answer};

    #[test]
    fn multi_answers_preserve_literal_commas_quotes_and_json() {
        let values = ["A, B", "a\"b", "[]", "\\\n", "☃"].map(str::to_owned);
        let encoded = encode_multi_answer(&values);
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&encoded).unwrap(),
            values
        );
        assert_eq!(decode_multi_answer(&encoded), values);
        assert_eq!(decode_multi_answer("A, B"), ["A, B"]);
    }
}
