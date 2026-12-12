use std::fmt;
use std::io;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_io::Timer;
use async_net::TcpStream;
use futures_rustls::TlsConnector;
use futures_util::{
    AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, FutureExt as _,
    future::Either,
    io::{AsyncBufRead, AsyncRead, AsyncWrite, BufReader},
    pin_mut, select_biased,
};
use hermes_proto::{
    ConfigModelAliases, MEDIA_MAX_BYTES, MediaBytes, RoutineDetail, RoutineDraft, RoutineRunsReply,
    SessionSearchReply, SkillContent, SkillsList, decode_http_json,
};
use rustls::pki_types::ServerName;
use rustls_platform_verifier::ConfigVerifierExt as _;
use thiserror::Error;
use url::{Position, Url};

use crate::endpoint::Endpoint;

pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 36 * 1024 * 1024;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_CHUNK_LINE_BYTES: usize = 1024;
const SESSION_TOKEN_HEADER: &str = "X-Hermes-Session-Token";
static TLS_CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, HttpError>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HttpError {
    #[error("routine changed")]
    StaleRoutine,
    #[error("invalid request")]
    Invalid,
    #[error("request refused")]
    Refused,
    #[error("resource not found")]
    NotFound,
    #[error("response too large")]
    TooLarge,
    #[error("server offline")]
    Offline,
    #[error("malformed response")]
    Malformed,
}

#[derive(Clone)]
pub struct HttpClient {
    endpoint: Endpoint,
    max_bytes: usize,
    timeout: Duration,
}

impl HttpClient {
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            max_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub async fn skills(&self, profile: &str) -> Result<SkillsList, HttpError> {
        let path = build_request_target(&["api", "skills"], &[("profile", profile)])?;
        let body = self.get_bytes(&path).await?;
        decode_http_json(&body).map_err(|_| HttpError::Malformed)
    }

    pub async fn skill_content(
        &self,
        profile: &str,
        name: &str,
    ) -> Result<SkillContent, HttpError> {
        let path = build_request_target(
            &["api", "skills", "content"],
            &[("name", name), ("profile", profile)],
        )?;
        let body = self.get_bytes(&path).await?;
        decode_http_json(&body).map_err(|_| HttpError::Malformed)
    }

    pub async fn session_search(
        &self,
        profile: &str,
        query: &str,
        limit: u32,
    ) -> Result<SessionSearchReply, HttpError> {
        let limit_str = limit.to_string();
        let path = build_request_target(
            &["api", "sessions", "search"],
            &[("q", query), ("profile", profile), ("limit", &limit_str)],
        )?;
        let body = self.get_bytes(&path).await?;
        decode_http_json(&body).map_err(|_| HttpError::Malformed)
    }

    pub async fn routine_detail(
        &self,
        profile: &str,
        job: &str,
    ) -> Result<RoutineDetail, HttpError> {
        let path = build_request_target(&["api", "cron", "jobs", job], &[("profile", profile)])?;
        let body = self.get_bytes(&path).await?;
        checked_detail(&body, profile, Some(job))
    }

    pub async fn save_routine(
        &self,
        profile: &str,
        original: Option<&RoutineDetail>,
        draft: &RoutineDraft,
    ) -> Result<RoutineDetail, HttpError> {
        let mut segments = vec!["api", "cron", "jobs"];
        let method = if let Some(old) = original {
            if old.profile != profile || self.routine_detail(profile, &old.id).await? != *old {
                return Err(HttpError::StaleRoutine);
            }
            segments.push(&old.id);
            "PUT"
        } else {
            "POST"
        };
        let path = build_request_target(&segments, &[("profile", profile)])?;
        let body = draft.request_body(original);
        let result = self.request_body(method, &path, &body).await?;
        checked_detail(&result, profile, original.map(|old| old.id.as_str()))
    }

    pub async fn routine_job(
        &self,
        profile: &str,
        job_id: &str,
    ) -> Result<hermes_proto::RoutineTrigger, HttpError> {
        let path = build_request_target(&["api", "cron", "jobs", job_id], &[("profile", profile)])?;
        let body = self.get_bytes(&path).await?;
        routine_owner(&body, profile, job_id)
    }

    pub async fn trigger_routine(
        &self,
        profile: &str,
        job_id: &str,
    ) -> Result<hermes_proto::RoutineTrigger, HttpError> {
        let current = self.routine_job(profile, job_id).await?;
        if current.fire_claim.is_some() || current.state == "paused" {
            return Err(HttpError::Malformed);
        }
        let path = build_request_target(
            &["api", "cron", "jobs", job_id, "trigger"],
            &[("profile", profile)],
        )?;
        let body = self.request_bytes("POST", &path).await?;
        routine_owner(&body, profile, job_id)
    }

    pub async fn cancel_routine(
        &self,
        profile: &str,
        job_id: &str,
        claim: &str,
    ) -> Result<bool, HttpError> {
        let current = self.routine_job(profile, job_id).await?;
        if current.fire_claim.is_none_or(|owner| owner.by != claim) {
            return Ok(false);
        }
        let path = build_request_target(
            &["api", "cron", "jobs", job_id, "cancel"],
            &[("profile", profile)],
        )?;
        let body = self.request_bytes("POST", &path).await?;
        let reply: hermes_proto::RoutineCancellation =
            decode_http_json(&body).map_err(|_| HttpError::Malformed)?;
        Ok(reply.profile == profile && reply.job_id == job_id && reply.cancelled)
    }

    pub async fn routine_runs(
        &self,
        profile: &str,
        job_id: &str,
        limit: u32,
    ) -> Result<RoutineRunsReply, HttpError> {
        let limit_str = limit.to_string();
        let path = build_request_target(
            &["api", "cron", "jobs", job_id, "runs"],
            &[("profile", profile), ("limit", &limit_str)],
        )?;
        let body = self.get_bytes(&path).await?;
        decode_http_json(&body).map_err(|_| HttpError::Malformed)
    }

    pub async fn media(&self, profile: &str, path: &str) -> Result<MediaBytes, HttpError> {
        let req_path =
            build_request_target(&["api", "media"], &[("path", path), ("profile", profile)])?;
        let body = self.get_bytes(&req_path).await?;
        let media: MediaBytes = decode_http_json(&body).map_err(|_| HttpError::Malformed)?;
        if media.bytes.len() > MEDIA_MAX_BYTES {
            return Err(HttpError::TooLarge);
        }
        Ok(media)
    }

    pub async fn download(
        &self,
        profile: &str,
        session: &str,
        path: &str,
    ) -> Result<Vec<u8>, HttpError> {
        let target = build_request_target(
            &["api", "fs", "download"],
            &[
                ("profile", profile),
                ("session_id", session),
                ("path", path),
            ],
        )?;
        self.get_bytes(&target).await
    }

    pub async fn config_model_aliases(&self) -> Result<ConfigModelAliases, HttpError> {
        let req_path = build_request_target(&["api", "config"], &[])?;
        let body = self.get_bytes(&req_path).await?;
        decode_http_json(&body).map_err(|_| HttpError::Malformed)
    }

    pub async fn delete_profile(&self, name: &str) -> Result<(), HttpError> {
        let req_path = build_request_target(&["api", "profiles", name], &[])?;
        let _ = self.request_bytes("DELETE", &req_path).await?;
        Ok(())
    }

    async fn get_bytes(&self, request_target: &str) -> Result<Vec<u8>, HttpError> {
        self.request_bytes("GET", request_target).await
    }

    async fn request_bytes(
        &self,
        method: &str,
        request_target: &str,
    ) -> Result<Vec<u8>, HttpError> {
        self.request_body(method, request_target, "").await
    }

    async fn request_body(
        &self,
        method: &str,
        request_target: &str,
        body: &str,
    ) -> Result<Vec<u8>, HttpError> {
        let req_fut = self.perform_request(method, request_target, body).fuse();
        let timer = Timer::after(self.timeout).fuse();
        pin_mut!(req_fut, timer);
        select_biased! {
            res = req_fut => res,
            _ = timer => Err(HttpError::Offline),
        }
    }

    async fn perform_request(
        &self,
        method: &str,
        request_target: &str,
        body: &str,
    ) -> Result<Vec<u8>, HttpError> {
        let base = &self.endpoint.base;
        let host_header = &base[Position::BeforeHost..Position::AfterPort];
        let request = format_http_request(
            method,
            request_target,
            host_header,
            &self.endpoint.token,
            body,
        )?;
        let mut transport = connect(base).await?;
        transport
            .write_all(request.as_bytes())
            .await
            .map_err(|_| HttpError::Offline)?;
        transport.flush().await.map_err(|_| HttpError::Offline)?;
        read_response(&mut BufReader::new(transport), self.max_bytes).await
    }
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClient")
            .field("endpoint", &self.endpoint)
            .field("max_bytes", &self.max_bytes)
            .field("timeout", &self.timeout)
            .finish()
    }
}

fn checked_detail(
    body: &[u8],
    profile: &str,
    job: Option<&str>,
) -> Result<RoutineDetail, HttpError> {
    let detail: RoutineDetail = decode_http_json(body).map_err(|_| HttpError::Malformed)?;
    if detail.profile != profile || detail.id.is_empty() || job.is_some_and(|id| id != detail.id) {
        return Err(HttpError::StaleRoutine);
    }
    Ok(detail)
}

fn routine_owner(
    body: &[u8],
    profile: &str,
    job_id: &str,
) -> Result<hermes_proto::RoutineTrigger, HttpError> {
    let job: hermes_proto::RoutineTrigger =
        decode_http_json(body).map_err(|_| HttpError::Malformed)?;
    if job.profile != profile || job.id != job_id {
        return Err(HttpError::Malformed);
    }
    Ok(job)
}

fn build_request_target(segments: &[&str], query: &[(&str, &str)]) -> Result<String, HttpError> {
    let mut url = Url::parse("http://localhost").map_err(|_| HttpError::Malformed)?;
    if segments.iter().any(|s| matches!(*s, "" | "." | "..")) {
        return Err(HttpError::Malformed);
    }
    url.path_segments_mut()
        .map_err(|()| HttpError::Malformed)?
        .extend(segments);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url[Position::BeforePath..].to_owned())
}

fn format_http_request(
    method: &str,
    request_target: &str,
    host_header: &str,
    token: &str,
    body: &str,
) -> Result<String, HttpError> {
    if has_crlf(method) || has_crlf(request_target) || has_crlf(host_header) || has_crlf(token) {
        return Err(HttpError::Malformed);
    }
    let headers = if body.is_empty() {
        String::new()
    } else {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        )
    };
    Ok(format!(
        "{method} {request_target} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         {SESSION_TOKEN_HEADER}: {token}\r\n\
         Accept: application/json\r\n\
         Accept-Encoding: identity\r\n\
         Connection: close\r\n{headers}\r\n{body}"
    ))
}

fn has_crlf(value: &str) -> bool {
    value.bytes().any(|b| b == b'\r' || b == b'\n')
}

async fn connect(base: &Url) -> Result<impl AsyncRead + AsyncWrite + Unpin, HttpError> {
    let host = base
        .host_str()
        .ok_or(HttpError::Malformed)?
        .trim_matches(['[', ']']);
    let port = base.port_or_known_default().ok_or(HttpError::Malformed)?;
    let tcp = TcpStream::connect((host, port))
        .await
        .map_err(|_| HttpError::Offline)?;
    if base.scheme() == "ws" {
        return Ok(Either::Left(tcp));
    }
    let name = ServerName::try_from(host.to_owned()).map_err(|_| HttpError::Malformed)?;
    let tls = TlsConnector::from(tls_config()?)
        .connect(name, tcp)
        .await
        .map_err(|_| HttpError::Offline)?;
    Ok(Either::Right(Box::new(tls)))
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, HttpError> {
    TLS_CONFIG
        .get_or_init(|| {
            rustls::ClientConfig::with_platform_verifier()
                .map(Arc::new)
                .map_err(|_| HttpError::Offline)
        })
        .clone()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyFraming {
    Chunked,
    ContentLength(usize),
    CloseDelimited,
}

fn read_error(error: io::Error) -> HttpError {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => HttpError::Malformed,
        _ => HttpError::Offline,
    }
}

async fn read_headers(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> Result<(Vec<u8>, usize), HttpError> {
    let mut limited = reader.take((MAX_HEADER_BYTES + 4) as u64);
    let mut raw = Vec::new();
    let mut count = 0;
    loop {
        let n = limited
            .read_until(b'\n', &mut raw)
            .await
            .map_err(read_error)?;
        if n < 2 || !raw.ends_with(b"\r\n") {
            return Err(HttpError::Malformed);
        }
        if n == 2 {
            return Ok((raw, count));
        }
        count += 1;
    }
}

async fn read_head(reader: &mut (impl AsyncBufRead + Unpin)) -> Result<BodyFraming, HttpError> {
    if reader
        .fill_buf()
        .await
        .map_err(|_| HttpError::Offline)?
        .is_empty()
    {
        return Err(HttpError::Offline);
    }
    let (raw, count) = read_headers(reader).await?;
    let mut headers = vec![httparse::EMPTY_HEADER; count];
    let mut response = httparse::Response::new(&mut headers);
    if response.parse(&raw) != Ok(httparse::Status::Complete(raw.len())) {
        return Err(HttpError::Malformed);
    }
    let framing = parse_framing(response.headers)?;
    map_status(response.code.ok_or(HttpError::Malformed)?)?;
    Ok(framing)
}

fn parse_framing(headers: &[httparse::Header<'_>]) -> Result<BodyFraming, HttpError> {
    use BodyFraming::*;
    let mut framing = CloseDelimited;
    for header in headers {
        if header.name.eq_ignore_ascii_case("transfer-encoding") {
            if framing != CloseDelimited || !header.value.eq_ignore_ascii_case(b"chunked") {
                return Err(HttpError::Malformed);
            }
            framing = Chunked;
        }
        if !header.name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        let value = std::str::from_utf8(header.value).map_err(|_| HttpError::Malformed)?;
        let len = value.parse().map_err(|_| HttpError::Malformed)?;
        if value.starts_with('+') || ![CloseDelimited, ContentLength(len)].contains(&framing) {
            return Err(HttpError::Malformed);
        }
        framing = ContentLength(len);
    }
    Ok(framing)
}

fn map_status(status: u16) -> Result<(), HttpError> {
    match status {
        200 => Ok(()),
        400 | 422 => Err(HttpError::Invalid),
        401 | 403 => Err(HttpError::Refused),
        404 => Err(HttpError::NotFound),
        413 => Err(HttpError::TooLarge),
        502..=504 => Err(HttpError::Offline),
        _ => Err(HttpError::Malformed),
    }
}

async fn read_response(
    reader: &mut (impl AsyncBufRead + Unpin),
    max_bytes: usize,
) -> Result<Vec<u8>, HttpError> {
    let framing = read_head(reader).await?;
    let mut out = Vec::new();
    match framing {
        BodyFraming::ContentLength(len) => {
            append_body(reader, &mut out, len, max_bytes).await?;
        }
        BodyFraming::Chunked => read_chunked_body(reader, &mut out, max_bytes).await?,
        BodyFraming::CloseDelimited => {
            let mut limited = reader.take(max_bytes.saturating_add(1) as u64);
            if let Err(error) = limited.read_to_end(&mut out).await
                && error.kind() != io::ErrorKind::UnexpectedEof
            {
                return Err(HttpError::Offline);
            }
            if out.len() > max_bytes {
                return Err(HttpError::TooLarge);
            }
        }
    }
    Ok(out)
}

async fn append_body(
    reader: &mut (impl AsyncRead + Unpin),
    out: &mut Vec<u8>,
    len: usize,
    max_bytes: usize,
) -> Result<(), HttpError> {
    if len > max_bytes - out.len() {
        return Err(HttpError::TooLarge);
    }
    if reader
        .take(len as u64)
        .read_to_end(out)
        .await
        .map_err(read_error)?
        != len
    {
        return Err(HttpError::Malformed);
    }
    Ok(())
}

async fn read_chunked_body(
    reader: &mut (impl AsyncBufRead + Unpin),
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> Result<(), HttpError> {
    let mut line = Vec::new();
    loop {
        line.clear();
        reader
            .take((MAX_CHUNK_LINE_BYTES + 2) as u64)
            .read_until(b'\n', &mut line)
            .await
            .map_err(read_error)?;
        if !line.first().is_some_and(u8::is_ascii_hexdigit) {
            return Err(HttpError::Malformed);
        }
        let Ok(httparse::Status::Complete((_, size))) = httparse::parse_chunk_size(&line) else {
            return Err(HttpError::Malformed);
        };
        if size == 0 {
            return read_trailers(reader).await;
        }
        let len = usize::try_from(size).map_err(|_| HttpError::TooLarge)?;
        append_body(reader, out, len, max_bytes).await?;
        let mut crlf = [0; 2];
        reader.read_exact(&mut crlf).await.map_err(read_error)?;
        if crlf != *b"\r\n" {
            return Err(HttpError::Malformed);
        }
    }
}

async fn read_trailers(reader: &mut (impl AsyncBufRead + Unpin)) -> Result<(), HttpError> {
    let (raw, count) = read_headers(reader).await?;
    let mut headers = vec![httparse::EMPTY_HEADER; count];
    let Ok(httparse::Status::Complete((_, trailers))) = httparse::parse_headers(&raw, &mut headers)
    else {
        return Err(HttpError::Malformed);
    };
    if parse_framing(trailers)? != BodyFraming::CloseDelimited {
        return Err(HttpError::Malformed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    use async_channel::bounded;
    use async_net::TcpListener;
    use futures_lite::future::{block_on, race};

    #[test]
    fn rejects_ambiguous_or_malformed_framing() {
        for headers in [
            "Content-Length: +1",
            "Content-Length: 1\r\nContent-Length: 2",
            "Content-Length : 1",
            "Transfer-Encoding: gzip",
            "Transfer-Encoding: chunked, gzip",
            "Transfer-Encoding: chunked\r\nContent-Length: 1",
            "Content-Length: 1\r\nTransfer-Encoding: chunked",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
        ] {
            let raw = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\n1\r\nx\r\n0\r\n\r\n");
            assert_eq!(
                block_on(read_response(&mut raw.as_bytes(), 8)),
                Err(HttpError::Malformed),
                "{headers}"
            );
        }
        for body in [
            "\r\n\r\n",
            ";ext\r\n\r\n",
            "+1\r\nx\r\n0\r\n\r\n",
            "0\r\n",
            "1\r\nx!!0\r\n\r\n",
            "0\r\nContent-Length: 1\r\n\r\n",
            "0\r\nbad\r\n\r\n",
        ] {
            let raw = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{body}");
            assert_eq!(
                block_on(read_response(&mut raw.as_bytes(), 8)),
                Err(HttpError::Malformed),
                "{body:?}"
            );
        }
    }

    #[test]
    fn framing_survives_fragmentation_and_rejects_every_truncation() {
        for raw in [
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;ext=yes\r\na\r\n2\r\nbc\r\n0\r\nX-End: ok\r\n\r\n",
        ] {
            for n in 1..=raw.len() {
                let mut reader = BufReader::with_capacity(n, raw.as_bytes());
                assert_eq!(block_on(read_response(&mut reader, 3)).unwrap(), b"abc");
                assert_eq!(
                    block_on(read_response(&mut &raw.as_bytes()[..n], 3)).is_ok(),
                    n == raw.len()
                );
            }
        }
    }

    #[test]
    fn header_and_chunk_limits_exclude_the_terminator() {
        for (prefix, suffix, limit) in [
            ("HTTP/1.1 200 OK\r\nX: ", "\r\n\r\n", MAX_HEADER_BYTES),
            ("0;", "\r\n\r\n", MAX_CHUNK_LINE_BYTES),
        ] {
            let head = if prefix == "0;" {
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
            } else {
                ""
            };
            for extra in 0..=1 {
                let padding = "x".repeat(limit - prefix.len() + extra);
                let raw = format!("{head}{prefix}{padding}{suffix}");
                let result = block_on(read_response(&mut raw.as_bytes(), 0));
                assert_eq!(
                    result,
                    if extra == 0 {
                        Ok(vec![])
                    } else {
                        Err(HttpError::Malformed)
                    }
                );
            }
        }
    }

    #[test]
    fn fuzz_bounded_replies() {
        let mut rng = fastrand::Rng::with_seed(0x5ece02b);
        for _ in 0..4096 {
            let mut raw = rng
                .choice([
                    "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc",
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
                    "HTTP/1.0 200 OK\r\n\r\nabc",
                ])
                .unwrap()
                .as_bytes()
                .to_vec();
            for _ in 0..rng.usize(1..=5) {
                let i = rng.usize(0..raw.len());
                raw[i] = rng.u8(..);
            }
            let cap = rng.usize(0..=4);
            let mut reader = BufReader::with_capacity(rng.usize(1..=16), raw.as_slice());
            if let Ok(bytes) = block_on(read_response(&mut reader, cap)) {
                assert!(bytes.len() <= cap);
            }
        }
    }

    fn spawn_single_response_server(response: Vec<u8>) -> (u16, async_channel::Receiver<String>) {
        let listener = block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = bounded(1);
        thread::spawn(move || {
            block_on(async move {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = tx.try_send(String::from_utf8_lossy(&req).into_owned());
                let _ = stream.write_all(&response).await;
                let _ = stream.flush().await;
            });
        });
        (port, rx)
    }

    #[test]
    fn token_never_appears_in_debug_or_any_error() {
        let secret = "super-secret-http-token-987654";
        let (port, req_rx) = spawn_single_response_server(
            b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".to_vec(),
        );
        let endpoint =
            Endpoint::new(&format!("http://127.0.0.1:{port}"), secret.to_owned()).unwrap();
        let client = HttpClient::new(endpoint);

        assert!(!format!("{client:?}").contains(secret));
        for err in [
            HttpError::Refused,
            HttpError::NotFound,
            HttpError::TooLarge,
            HttpError::Offline,
            HttpError::Malformed,
        ] {
            assert!(!format!("{err}").contains(secret));
            assert!(!format!("{err:?}").contains(secret));
        }

        let res = block_on(client.skills("default"));
        assert_eq!(res, Err(HttpError::Refused));
        let err = res.unwrap_err();
        assert!(!format!("{err}").contains(secret));
        assert!(!format!("{err:?}").contains(secret));

        let sent = block_on(req_rx.recv()).unwrap();
        assert!(sent.contains(&format!("{SESSION_TOKEN_HEADER}: {secret}\r\n")));
        let request_line = sent.lines().next().unwrap();
        assert!(!request_line.contains(secret));
    }

    #[test]
    fn enforces_size_cap_for_content_length_chunked_and_close_delimited() {
        let payload = br#"{"results":[]}"#;

        let (port, _) = spawn_single_response_server(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                payload.len(),
                std::str::from_utf8(payload).unwrap()
            )
            .into_bytes(),
        );
        let client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        )
        .with_max_bytes(4);
        assert_eq!(
            block_on(client.session_search("default", "q", 5)),
            Err(HttpError::TooLarge)
        );

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            6\r\n{\"resu\r\n8\r\nlts\":[]}\r\n0\r\n\r\n"
            .to_vec();
        let (port, _) = spawn_single_response_server(chunked.clone());
        let ok_client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        )
        .with_max_bytes(64);
        assert_eq!(
            block_on(ok_client.session_search("default", "q", 5))
                .unwrap()
                .results,
            vec![]
        );

        let (port, _) = spawn_single_response_server(chunked);
        let capped_chunked = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        )
        .with_max_bytes(8);
        assert_eq!(
            block_on(capped_chunked.session_search("default", "q", 5)),
            Err(HttpError::TooLarge)
        );

        let close_delimited =
            b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"results\":[]}".to_vec();
        let (port, _) = spawn_single_response_server(close_delimited);
        let capped_close = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        )
        .with_max_bytes(5);
        assert_eq!(
            block_on(capped_close.session_search("default", "q", 5)),
            Err(HttpError::TooLarge)
        );
    }

    #[test]
    fn dropping_future_cancels_in_flight_request() {
        let listener = block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (closed_tx, closed_rx) = bounded(1);
        thread::spawn(move || {
            block_on(async move {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = [0u8; 256];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                }
                let _ = closed_tx.try_send(());
            });
        });

        let client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        let cancelled = block_on(race(
            async {
                let _ = client.skills("default").await;
                false
            },
            async {
                Timer::after(Duration::from_millis(50)).await;
                true
            },
        ));
        assert!(cancelled);
        let peer_closed = block_on(race(async { closed_rx.recv().await.is_ok() }, async {
            Timer::after(Duration::from_secs(2)).await;
            false
        }));
        assert!(peer_closed);
    }

    #[test]
    fn maps_offline_timeout_not_found_and_malformed() {
        let listener = block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);
        let offline_client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{closed_port}"), "tok".to_owned()).unwrap(),
        );
        assert_eq!(
            block_on(offline_client.skills("default")),
            Err(HttpError::Offline)
        );

        let (port, _) = spawn_single_response_server(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
        );
        let not_found = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        assert_eq!(
            block_on(not_found.skill_content("default", "missing")),
            Err(HttpError::NotFound)
        );

        let (port, _) = spawn_single_response_server(
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\ntruncated".to_vec(),
        );
        let truncated = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        assert_eq!(
            block_on(truncated.skills("default")),
            Err(HttpError::Malformed)
        );

        let (port, _) = spawn_single_response_server(
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nnot-json!!!".to_vec(),
        );
        let bad_json = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        assert_eq!(
            block_on(bad_json.skills("default")),
            Err(HttpError::Malformed)
        );

        let (port, _) = spawn_single_response_server(b"NOT HTTP AT ALL\r\n\r\n".to_vec());
        let garbage = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        assert_eq!(
            block_on(garbage.skills("default")),
            Err(HttpError::Malformed)
        );

        let listener = block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let hang_port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            block_on(async move {
                let Ok((_stream, _)) = listener.accept().await else {
                    return;
                };
                Timer::after(Duration::from_secs(5)).await;
            });
        });
        let timed_out = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{hang_port}"), "tok".to_owned()).unwrap(),
        )
        .with_timeout(Duration::from_millis(50));
        assert_eq!(
            block_on(timed_out.skills("default")),
            Err(HttpError::Offline)
        );
    }

    #[test]
    fn https_verifies_with_the_platform_and_sends_tls_client_hello() {
        assert!(tls_config().is_ok());

        let listener = block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (first_bytes_tx, first_bytes_rx) = bounded(1);
        thread::spawn(move || {
            block_on(async move {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = [0u8; 64];
                if let Ok(n) = stream.read(&mut buf).await {
                    let _ = first_bytes_tx.try_send(buf[..n].to_vec());
                }
                let _ = stream.write_all(b"not-tls").await;
            });
        });

        let secret = "https-secret-token-xyz";
        let client = HttpClient::new(
            Endpoint::new(&format!("https://127.0.0.1:{port}"), secret.to_owned()).unwrap(),
        );
        let res = block_on(client.skills("default"));
        assert_eq!(res, Err(HttpError::Offline));
        let err = res.unwrap_err();
        assert!(!format!("{err}").contains(secret));
        assert!(!format!("{err:?}").contains(secret));

        let hello = block_on(first_bytes_rx.recv()).unwrap();
        assert!(hello.len() >= 2 && hello[0] == 0x16 && hello[1] == 0x03);
    }

    #[test]
    fn percent_encodes_query_and_job_id_path_segment() {
        let path = build_request_target(
            &["api", "cron", "jobs", "a/b?c#d", "runs"],
            &[("profile", "my profile"), ("limit", "10")],
        )
        .unwrap();
        assert_eq!(
            path,
            "/api/cron/jobs/a%2Fb%3Fc%23d/runs?profile=my+profile&limit=10"
        );
    }

    #[test]
    fn config_model_aliases_parses_recorded_shape() {
        let body = r#"{"model":"fake-model","model_aliases":{"a1":{"provider":"custom:agents-alpha","model":"alpha-1"}}}"#;
        let (port, req_rx) = spawn_single_response_server(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
        );
        let client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
        );
        let aliases = block_on(client.config_model_aliases())
            .expect("aliases load")
            .into_map();
        assert_eq!(
            aliases.get("a1"),
            Some(&("custom:agents-alpha".to_owned(), "alpha-1".to_owned()))
        );
        let sent = block_on(req_rx.recv()).unwrap();
        assert!(sent.starts_with("GET /api/config HTTP/1.1\r\n"));
    }

    #[test]
    fn routine_edits_match_recorded_bodies_and_leave_unchanged_fields_alone() {
        let frames: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/http/cron_editor.json")).unwrap();
        let old: RoutineDetail = serde_json::from_value(frames[1]["result"].clone()).unwrap();
        for (index, original) in [(0, None), (2, Some(&old))] {
            let frame = &frames[index];
            let result: RoutineDetail = serde_json::from_value(frame["result"].clone()).unwrap();
            let mut draft = RoutineDraft {
                name: result.name,
                prompt: result.prompt,
                schedule: result.schedule_display,
            };
            let body = draft.request_body(original);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&body).unwrap(),
                frame["body"]
            );
            if original.is_some() {
                draft.schedule.clone_from(&old.schedule_display);
                draft.prompt.clone_from(&old.prompt);
                let patch: serde_json::Value =
                    serde_json::from_str(&draft.request_body(original)).unwrap();
                assert_eq!(patch, serde_json::json!({"updates": {"name": draft.name}}));
            }
        }
    }

    #[test]
    fn routine_edits_preflight_redirected_or_changed_jobs_before_put() {
        let frames: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/http/cron_editor.json")).unwrap();
        let body = frames[1]["result"].to_string();
        for profile in ["helper", "default"] {
            let mut old: RoutineDetail = decode_http_json(body.as_bytes()).unwrap();
            old.profile = profile.into();
            old.prompt = "Before a concurrent edit".into();
            let (port, requests) = spawn_single_response_server(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes(),
            );
            let client = HttpClient::new(
                Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".into()).unwrap(),
            );
            assert_eq!(
                block_on(client.save_routine(profile, Some(&old), &RoutineDraft::default())),
                Err(HttpError::StaleRoutine)
            );
            let sent = block_on(requests.recv()).unwrap();
            assert!(sent.starts_with(&format!("GET /api/cron/jobs/{}?profile={profile} ", old.id)));
        }
    }

    #[test]
    fn routine_actions_refuse_redirected_profiles_and_replaced_claims_before_posting() {
        let body = include_str!("../../../fixtures/http/cron_trigger.json");
        for profile in ["default", "helper"] {
            let (port, requests) = spawn_single_response_server(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes(),
            );
            let client = HttpClient::new(
                Endpoint::new(&format!("http://127.0.0.1:{port}"), "tok".to_owned()).unwrap(),
            );
            let id = "b0a1c802a0aa";
            if profile == "helper" {
                assert_eq!(
                    block_on(client.cancel_routine(profile, id, "old-claim")),
                    Ok(false)
                );
            } else {
                assert_eq!(
                    block_on(client.trigger_routine(profile, id)),
                    Err(HttpError::Malformed)
                );
            }
            let sent = block_on(requests.recv()).unwrap();
            assert!(sent.starts_with(&format!(
                "GET /api/cron/jobs/{id}?profile={profile} HTTP/1.1\r\n"
            )));
        }
    }

    #[test]
    fn delete_profile_sends_delete_with_token_header() {
        let (port, req_rx) = spawn_single_response_server(
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}".to_vec(),
        );
        let client = HttpClient::new(
            Endpoint::new(&format!("http://127.0.0.1:{port}"), "del-secret".to_owned()).unwrap(),
        );
        assert_eq!(block_on(client.delete_profile("helper")), Ok(()));
        let req = block_on(req_rx.recv()).unwrap();
        assert!(req.starts_with("DELETE /api/profiles/helper HTTP/1.1\r\n"));
        assert!(req.contains("X-Hermes-Session-Token: del-secret\r\n"));
    }
}
