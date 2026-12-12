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
