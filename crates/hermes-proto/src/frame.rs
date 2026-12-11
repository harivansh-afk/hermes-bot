use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::event::Envelope;

const EVENT_METHOD: &str = "event";

#[derive(Debug, Clone, PartialEq)]
pub enum Inbound {
    Event(Box<Envelope>),
    Reply {
        id: String,
        outcome: Result<Value, RpcError>,
    },
    ServerRequest {
        id: String,
        method: String,
        params: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Error)]
#[error("rpc error {code}: {message}")]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn reason(&self) -> Option<&str> {
        self.data.as_ref()?["reason"].as_str()
    }

    pub fn stale_generation(&self) -> Option<(u64, u64)> {
        let reason = self.reason()?;
        if reason != "stale_generation" && reason != "revision_conflict" {
            return None;
        }
        let data = self.data.as_ref()?;
        let revision = data["revision"].as_u64()?;
        let generation = data["execution_generation"].as_u64()?;
        Some((revision, generation))
    }
}

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("frame is not valid JSON-RPC: {0}")]
    Json(#[from] serde_json::Error),
    #[error("frame has neither a method nor an id")]
    Shapeless,
}

#[derive(Deserialize)]
struct RawFrame {
    id: Option<String>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Value,
    error: Option<RpcError>,
}

pub fn decode(text: &str) -> Result<Inbound, DecodeError> {
    let raw: RawFrame = serde_json::from_str(text)?;
    match (raw.method, raw.id) {
        (Some(method), None) if method == EVENT_METHOD => {
            Ok(Inbound::Event(Box::new(Envelope::from_params(raw.params)?)))
        }
        (Some(method), Some(id)) => Ok(Inbound::ServerRequest {
            id,
            method,
            params: raw.params,
        }),
        (None, Some(id)) => Ok(Inbound::Reply {
            id,
            outcome: raw.error.map_or(Ok(raw.result), Err),
        }),
        (Some(_), None) | (None, None) => Err(DecodeError::Shapeless),
    }
}
