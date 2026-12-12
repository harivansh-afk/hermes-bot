use std::fmt;

use thiserror::Error;
use url::Url;

const WS_PATH: &str = "/api/ws";

#[derive(Debug, Error)]
pub enum EndpointError {
    #[error("invalid base url: {0}")]
    InvalidUrl(#[from] url::ParseError),
    #[error("unsupported scheme: {0}")]
    UnsupportedScheme(String),
    #[error("base url has no host")]
    MissingHost,
    #[error("session token must not be empty")]
    EmptyToken,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub(super) base: Url,
    pub(super) token: String,
}

impl Endpoint {
    pub fn new(base_url: &str, token: String) -> Result<Self, EndpointError> {
        if token.trim().is_empty() {
            return Err(EndpointError::EmptyToken);
        }
        Ok(Self {
            base: socket_url(base_url)?,
            token,
        })
    }

    pub fn host_of(base_url: &str) -> Result<String, EndpointError> {
        let url = socket_url(base_url)?;
        Ok(url.host_str().unwrap_or_default().to_owned())
    }

    pub fn host(&self) -> &str {
        self.base.host_str().unwrap_or_default()
    }

    pub(crate) fn ws_url(&self) -> String {
        let mut url = self.base.clone();
        url.query_pairs_mut().append_pair("token", &self.token);
        url.into()
    }
}

fn socket_url(base_url: &str) -> Result<Url, EndpointError> {
    let mut parsed = Url::parse(base_url)?;
    let ws_scheme = match parsed.scheme() {
        "http" | "ws" => "ws",
        "https" | "wss" => "wss",
        other => return Err(EndpointError::UnsupportedScheme(other.to_owned())),
    };
    if parsed.host_str().is_none() {
        return Err(EndpointError::MissingHost);
    }
    parsed
        .set_scheme(ws_scheme)
        .map_err(|()| EndpointError::UnsupportedScheme(ws_scheme.to_owned()))?;
    parsed.set_path(WS_PATH);
    let _ = parsed.set_password(None);
    let _ = parsed.set_username("");
    parsed.set_query(None);
    parsed.set_fragment(None);
    Ok(parsed)
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("url", &self.base.as_str())
            .field("token", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_token_and_normalizes_schemes() {
        let secret = "super-secret-session-token-999";
        let https = Endpoint::new("https://example.test", secret.to_owned()).unwrap();
        let debug = format!("{https:?}");
        assert!(!debug.contains(secret));
        assert!(debug.contains("wss://example.test/api/ws"));
        assert!(
            https
                .ws_url()
                .starts_with("wss://example.test/api/ws?token=")
        );

        let http = Endpoint::new("http://127.0.0.1:9120/ignored", secret.to_owned()).unwrap();
        assert_eq!(
            http.ws_url(),
            "ws://127.0.0.1:9120/api/ws?token=super-secret-session-token-999"
        );
    }

    #[test]
    fn strips_userinfo_and_query_credentials_from_base() {
        let endpoint =
            Endpoint::new("https://user:secret@[::1]:8443/?token=old", "new".into()).unwrap();
        assert_eq!(endpoint.ws_url(), "wss://[::1]:8443/api/ws?token=new");
        assert!(!format!("{endpoint:?}").contains("secret"));
    }

    #[test]
    fn rejects_empty_token_and_bad_scheme() {
        assert!(matches!(
            Endpoint::new("ws://127.0.0.1:9120", "   ".to_owned()),
            Err(EndpointError::EmptyToken)
        ));
        assert!(matches!(
            Endpoint::new("ftp://127.0.0.1:9120", "tok".to_owned()),
            Err(EndpointError::UnsupportedScheme(_))
        ));
    }
}
