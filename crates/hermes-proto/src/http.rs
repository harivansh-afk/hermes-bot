use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::frame::DecodeError;

pub const MEDIA_MAX_BYTES: usize = 25 * 1024 * 1024;
const DATA_URL_PREFIX: &str = "data:";
const BASE64_MARKER: &str = ";base64,";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillProvenance {
    Agent,
    External,
    Bundled,
    Hub,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SkillRow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub category: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub usage: u64,
    pub provenance: SkillProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct SkillsList {
    pub skills: Vec<SkillRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SkillContent {
    pub name: String,
    pub content: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionSearchHit {
    pub session_id: String,
    #[serde(default)]
    pub lineage_root: String,
    #[serde(default)]
    pub snippet: String,
    pub title: Option<String>,
    pub role: Option<String>,
    pub source: Option<String>,
    pub model: Option<String>,
    pub preview: Option<String>,
    pub profile: Option<String>,
    #[serde(default)]
    pub is_default_profile: bool,
    pub started_at: Option<f64>,
    pub ended_at: Option<f64>,
    pub session_started: Option<f64>,
    pub last_active: Option<f64>,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub message_count: u64,
    #[serde(default)]
    pub tool_call_count: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionSearchReply {
    #[serde(default)]
    pub results: Vec<SessionSearchHit>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RoutineRun {
    pub id: String,
    #[serde(default)]
    pub source: String,
    pub title: Option<String>,
    pub preview: Option<String>,
    pub model: Option<String>,
    pub profile: Option<String>,
    pub cron_job_id: Option<String>,
    pub cron_execution_id: Option<String>,
    pub started_at: Option<f64>,
    pub ended_at: Option<f64>,
    pub end_reason: Option<String>,
    pub last_active: Option<f64>,
    #[serde(default)]
    pub message_count: u64,
    #[serde(default)]
    pub tool_call_count: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub is_active: bool,
    pub scheduler_owned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RoutineRunsReply {
    #[serde(default)]
    pub runs: Vec<RoutineRun>,
    #[serde(default)]
    pub limit: u64,
}

#[derive(Debug, Error)]
enum MediaDecodeError {
    #[error("media payload is not a base64 data URL")]
    InvalidDataUrl,
    #[error("media payload contains invalid base64")]
    InvalidBase64,
}

#[derive(Deserialize)]
struct RawMediaReply {
    data_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawMediaReply")]
pub struct MediaBytes {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl TryFrom<RawMediaReply> for MediaBytes {
    type Error = MediaDecodeError;

    fn try_from(raw: RawMediaReply) -> Result<Self, Self::Error> {
        let rest = raw
            .data_url
            .strip_prefix(DATA_URL_PREFIX)
            .ok_or(MediaDecodeError::InvalidDataUrl)?;
        let (mime, encoded) = rest
            .split_once(BASE64_MARKER)
            .ok_or(MediaDecodeError::InvalidDataUrl)?;
        if mime.is_empty() {
            return Err(MediaDecodeError::InvalidDataUrl);
        }
        let bytes = decode_base64(encoded.as_bytes()).ok_or(MediaDecodeError::InvalidBase64)?;
        Ok(Self {
            mime: mime.to_owned(),
            bytes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelAliasEntry {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ConfigModelAliases {
    #[serde(default)]
    pub model_aliases: BTreeMap<String, ModelAliasEntry>,
}

impl ConfigModelAliases {
    pub fn into_map(self) -> BTreeMap<String, (String, String)> {
        self.model_aliases
            .into_iter()
            .filter(|(_, entry)| !entry.model.trim().is_empty())
            .map(|(alias, entry)| {
                (
                    alias,
                    (
                        entry.provider.trim().to_owned(),
                        entry.model.trim().to_owned(),
                    ),
                )
            })
            .collect()
    }
}

pub fn decode_http_json<T: DeserializeOwned>(body: &[u8]) -> Result<T, DecodeError> {
    Ok(serde_json::from_slice(body)?)
}

fn decode_base64(input: &[u8]) -> Option<Vec<u8>> {
    let (chunks, rem) = input.as_chunks::<4>();
    if !rem.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(chunks.len() * 3);
    let total = chunks.len();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == total;
        decode_base64_quad(chunk, is_last, &mut out)?;
    }
    Some(out)
}

fn decode_base64_quad(chunk: &[u8; 4], is_last: bool, out: &mut Vec<u8>) -> Option<()> {
    let a = b64_val(chunk[0])?;
    let b = b64_val(chunk[1])?;
    out.push((a << 2) | (b >> 4));
    match (chunk[2], chunk[3]) {
        (b'=', b'=') if is_last => Some(()),
        (c_byte, b'=') if is_last => {
            let c = b64_val(c_byte)?;
            out.push((b << 4) | (c >> 2));
            Some(())
        }
        (c_byte, d_byte) => {
            let c = b64_val(c_byte)?;
            let d = b64_val(d_byte)?;
            out.push((b << 4) | (c >> 2));
            out.push((c << 6) | d);
            Some(())
        }
    }
}

fn b64_val(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provenance_accepts_all_four_variants_and_rejects_unknown() {
        let cases = [
            ("\"agent\"", SkillProvenance::Agent),
            ("\"external\"", SkillProvenance::External),
            ("\"bundled\"", SkillProvenance::Bundled),
            ("\"hub\"", SkillProvenance::Hub),
        ];
        for (raw, expected) in cases {
            let parsed: SkillProvenance = decode_http_json(raw.as_bytes()).unwrap();
            assert_eq!(parsed, expected);
        }
        assert!(decode_http_json::<SkillProvenance>(b"\"unknown\"").is_err());
    }

    #[test]
    fn media_decodes_base64_padding_and_rejects_malformed() {
        let one: MediaBytes =
            decode_http_json(br#"{"data_url":"data:image/png;base64,YQ=="}"#).unwrap();
        assert_eq!(one.bytes, b"a");
        let two: MediaBytes =
            decode_http_json(br#"{"data_url":"data:image/png;base64,YWI="}"#).unwrap();
        assert_eq!(two.bytes, b"ab");
        let three: MediaBytes =
            decode_http_json(br#"{"data_url":"data:image/png;base64,YWJj"}"#).unwrap();
        assert_eq!(three.bytes, b"abc");

        for bad in [
            br#"{"data_url":"https://example.com/a.png"}"#.as_slice(),
            br#"{"data_url":"data:;base64,YWJj"}"#.as_slice(),
            br#"{"data_url":"data:image/png;base64,YWJ"}"#.as_slice(),
            br#"{"data_url":"data:image/png;base64,YQ==YWJj"}"#.as_slice(),
            br#"{"data_url":"data:image/png;base64,YW!j"}"#.as_slice(),
        ] {
            assert!(decode_http_json::<MediaBytes>(bad).is_err());
        }
    }
}
