use std::fmt;
use std::io::{self, Read as _, Write as _};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs as _};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use async_channel::bounded;
use async_io::{Async, Timer};
use futures_util::{FutureExt as _, pin_mut, select_biased};
use hermes_proto::{
    MEDIA_MAX_BYTES, MediaBytes, RoutineRunsReply, SessionSearchReply, SkillContent, SkillsList,
    decode_http_json,
};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use thiserror::Error;
use url::Url;

use crate::endpoint::Endpoint;

pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 36 * 1024 * 1024;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_CHUNK_LINE_BYTES: usize = 1024;
const READ_CHUNK_SIZE: usize = 8 * 1024;
const INITIAL_BODY_CAP: usize = 64 * 1024;
const SESSION_TOKEN_HEADER: &str = "X-Hermes-Session-Token";
const SYSTEM_CA_PATHS: [&str; 4] = [
    "/etc/ssl/cert.pem",
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
];

static DEFAULT_TLS_CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, HttpError>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HttpError {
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
    tls_config: Option<Arc<rustls::ClientConfig>>,
}

impl HttpClient {
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            max_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            timeout: DEFAULT_TIMEOUT,
            tls_config: None,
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

    pub fn with_tls_config(mut self, tls_config: Arc<rustls::ClientConfig>) -> Self {
        self.tls_config = Some(tls_config);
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

    async fn get_bytes(&self, request_target: &str) -> Result<Vec<u8>, HttpError> {
        let target = parse_target(&self.endpoint)?;
        let req_fut = self.perform_get(&target, request_target).fuse();
        let timer = Timer::after(self.timeout).fuse();
        pin_mut!(req_fut, timer);
        select_biased! {
            res = req_fut => res,
            _ = timer => Err(HttpError::Offline),
        }
    }

    async fn perform_get(
        &self,
        target: &Target,
        request_target: &str,
    ) -> Result<Vec<u8>, HttpError> {
        let mut transport = Transport::connect(target, self.tls_config.as_ref()).await?;
        let request = format_get_request(request_target, &target.host_header, &target.token)?;
        transport.write_all(request.as_bytes()).await?;
        let mut reader = BufferedReader::new(&mut transport);
        let head = read_head(&mut reader).await?;
        map_status(head.status)?;
        read_body(&mut reader, head.framing, self.max_bytes).await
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

struct Target {
    https: bool,
    host: String,
    host_header: String,
    port: u16,
    token: String,
}

fn parse_target(endpoint: &Endpoint) -> Result<Target, HttpError> {
    let parsed = Url::parse(&endpoint.ws_url()).map_err(|_| HttpError::Malformed)?;
    let https = match parsed.scheme() {
        "ws" => false,
        "wss" => true,
        _ => return Err(HttpError::Malformed),
    };
    let raw_host = parsed.host_str().ok_or(HttpError::Malformed)?;
    let default_port = if https { 443 } else { 80 };
    let port = parsed.port().unwrap_or(default_port);
    let host_header = if port == default_port {
        raw_host.to_owned()
    } else {
        format!("{raw_host}:{port}")
    };
    let host = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host)
        .to_owned();
    let token = parsed
        .query_pairs()
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v.into_owned())
        .ok_or(HttpError::Malformed)?;
    Ok(Target {
        https,
        host,
        host_header,
        port,
        token,
    })
}

fn build_request_target(segments: &[&str], query: &[(&str, &str)]) -> Result<String, HttpError> {
    let mut url = Url::parse("http://localhost").map_err(|_| HttpError::Malformed)?;
    {
        let mut path = url.path_segments_mut().map_err(|()| HttpError::Malformed)?;
        for seg in segments {
            path.push(seg);
        }
    }
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }
    Ok(url[url::Position::BeforePath..].to_owned())
}

fn format_get_request(
    request_target: &str,
    host_header: &str,
    token: &str,
) -> Result<String, HttpError> {
    if has_crlf(request_target) || has_crlf(host_header) || has_crlf(token) {
        return Err(HttpError::Malformed);
    }
    Ok(format!(
        "GET {request_target} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         {SESSION_TOKEN_HEADER}: {token}\r\n\
         Accept: application/json\r\n\
         Accept-Encoding: identity\r\n\
         Connection: close\r\n\r\n"
    ))
}

fn has_crlf(value: &str) -> bool {
    value.bytes().any(|b| b == b'\r' || b == b'\n')
}

enum Transport {
    Plain(Async<TcpStream>),
    Tls(Box<TlsStream>),
}

impl Transport {
    async fn connect(
        target: &Target,
        tls_config: Option<&Arc<rustls::ClientConfig>>,
    ) -> Result<Self, HttpError> {
        let addrs = resolve_addrs(&target.host, target.port).await?;
        let tcp = connect_tcp(&addrs).await?;
        if !target.https {
            return Ok(Self::Plain(tcp));
        }
        let config = match tls_config {
            Some(cfg) => Arc::clone(cfg),
            None => default_tls_config()?,
        };
        let mut tls = TlsStream::new(tcp, &target.host, config)?;
        tls.handshake().await?;
        Ok(Self::Tls(Box::new(tls)))
    }

    async fn write_all(&mut self, data: &[u8]) -> Result<(), HttpError> {
        match self {
            Self::Plain(tcp) => write_all_plain(tcp, data).await,
            Self::Tls(tls) => tls.write_all(data).await,
        }
    }

    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, HttpError> {
        match self {
            Self::Plain(tcp) => tcp
                .read_with(|mut s| s.read(buf))
                .await
                .map_err(|_| HttpError::Offline),
            Self::Tls(tls) => tls.read(buf).await,
        }
    }
}

async fn resolve_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, HttpError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let owned_host = host.to_owned();
    let (tx, rx) = bounded(1);
    thread::spawn(move || {
        let resolved = (owned_host.as_str(), port)
            .to_socket_addrs()
            .map(|iter| iter.collect::<Vec<_>>());
        let _ = tx.try_send(resolved);
    });
    let addrs = rx
        .recv()
        .await
        .map_err(|_| HttpError::Offline)?
        .map_err(|_| HttpError::Offline)?;
    if addrs.is_empty() {
        return Err(HttpError::Offline);
    }
    Ok(addrs)
}

async fn connect_tcp(addrs: &[SocketAddr]) -> Result<Async<TcpStream>, HttpError> {
    for &addr in addrs {
        if let Ok(stream) = Async::<TcpStream>::connect(addr).await {
            return Ok(stream);
        }
    }
    Err(HttpError::Offline)
}

async fn write_all_plain(tcp: &Async<TcpStream>, mut data: &[u8]) -> Result<(), HttpError> {
    while !data.is_empty() {
        let written = tcp
            .write_with(|mut s| s.write(data))
            .await
            .map_err(|_| HttpError::Offline)?;
        if written == 0 {
            return Err(HttpError::Offline);
        }
        data = &data[written..];
    }
    Ok(())
}

struct TlsStream {
    tcp: Async<TcpStream>,
    conn: rustls::ClientConnection,
}

impl TlsStream {
    fn new(
        tcp: Async<TcpStream>,
        host: &str,
        config: Arc<rustls::ClientConfig>,
    ) -> Result<Self, HttpError> {
        let server_name =
            ServerName::try_from(host.to_owned()).map_err(|_| HttpError::Malformed)?;
        let conn =
            rustls::ClientConnection::new(config, server_name).map_err(|_| HttpError::Offline)?;
        Ok(Self { tcp, conn })
    }

    async fn handshake(&mut self) -> Result<(), HttpError> {
        while self.conn.is_handshaking() {
            self.flush_tls_writes().await?;
            if self.conn.wants_read() && self.read_tls_packets().await? == 0 {
                return Err(HttpError::Offline);
            }
        }
        self.flush_tls_writes().await
    }

    async fn write_all(&mut self, data: &[u8]) -> Result<(), HttpError> {
        self.conn
            .writer()
            .write_all(data)
            .map_err(|_| HttpError::Offline)?;
        self.flush_tls_writes().await
    }

    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, HttpError> {
        loop {
            match self.conn.reader().read(buf) {
                Ok(n) => return Ok(n),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
                Err(_) => return Err(HttpError::Offline),
            }
            self.flush_tls_writes().await?;
            if self.read_tls_packets().await? == 0 {
                return Ok(0);
            }
        }
    }

    async fn flush_tls_writes(&mut self) -> Result<(), HttpError> {
        while self.conn.wants_write() {
            let written = self
                .tcp
                .write_with(|mut s| self.conn.write_tls(&mut s))
                .await
                .map_err(|_| HttpError::Offline)?;
            if written == 0 {
                return Err(HttpError::Offline);
            }
        }
        Ok(())
    }

    async fn read_tls_packets(&mut self) -> Result<usize, HttpError> {
        let n = self
            .tcp
            .read_with(|mut s| self.conn.read_tls(&mut s))
            .await
            .map_err(|_| HttpError::Offline)?;
        if n > 0 {
            self.conn
                .process_new_packets()
                .map_err(|_| HttpError::Offline)?;
        }
        Ok(n)
    }
}

fn default_tls_config() -> Result<Arc<rustls::ClientConfig>, HttpError> {
    DEFAULT_TLS_CONFIG
        .get_or_init(build_default_tls_config)
        .clone()
}

fn build_default_tls_config() -> Result<Arc<rustls::ClientConfig>, HttpError> {
    let mut roots = rustls::RootCertStore::empty();
    load_system_roots(&mut roots);
    if roots.is_empty() {
        return Err(HttpError::Offline);
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn load_system_roots(roots: &mut rustls::RootCertStore) {
    for env_key in ["SSL_CERT_FILE", "NIX_SSL_CERT_FILE"] {
        if let Some(path) = std::env::var_os(env_key)
            && add_pem_file(roots, Path::new(&path)) > 0
        {
            return;
        }
    }
    for path in SYSTEM_CA_PATHS {
        if add_pem_file(roots, Path::new(path)) > 0 {
            return;
        }
    }
}

fn add_pem_file(roots: &mut rustls::RootCertStore, path: &Path) -> usize {
    let Ok(iter) = CertificateDer::pem_file_iter(path) else {
        return 0;
    };
    let certs: Vec<_> = iter.flatten().collect();
    let (added, _) = roots.add_parsable_certificates(certs);
    added
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyFraming {
    Chunked,
    ContentLength(usize),
    CloseDelimited,
}

struct ResponseHead {
    status: u16,
    framing: BodyFraming,
}

struct BufferedReader<'a> {
    transport: &'a mut Transport,
    buf: Vec<u8>,
    pos: usize,
}

impl<'a> BufferedReader<'a> {
    fn new(transport: &'a mut Transport) -> Self {
        Self {
            transport,
            buf: Vec::new(),
            pos: 0,
        }
    }

    fn buffered(&self) -> &[u8] {
        &self.buf[self.pos..]
    }

    fn consume(&mut self, count: usize) {
        self.pos += count;
        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
    }

    async fn fill(&mut self) -> Result<usize, HttpError> {
        if self.pos > 0 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let mut scratch = [0u8; READ_CHUNK_SIZE];
        let n = self.transport.read(&mut scratch).await?;
        self.buf.extend_from_slice(&scratch[..n]);
        Ok(n)
    }

    async fn read_until(&mut self, needle: &[u8], max_len: usize) -> Result<Vec<u8>, HttpError> {
        loop {
            if let Some(idx) = find_subslice(self.buffered(), needle) {
                if idx > max_len {
                    return Err(HttpError::Malformed);
                }
                let out = self.buffered()[..idx].to_vec();
                self.consume(idx + needle.len());
                return Ok(out);
            }
            if self.buffered().len() > max_len {
                return Err(HttpError::Malformed);
            }
            if self.fill().await? == 0 {
                return Err(if self.buffered().is_empty() {
                    HttpError::Offline
                } else {
                    HttpError::Malformed
                });
            }
        }
    }

    async fn read_exact(
        &mut self,
        mut remaining: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), HttpError> {
        while remaining > 0 {
            if !self.buffered().is_empty() {
                let take = remaining.min(self.buffered().len());
                out.extend_from_slice(&self.buffered()[..take]);
                self.consume(take);
                remaining -= take;
                continue;
            }
            if self.fill().await? == 0 {
                return Err(HttpError::Malformed);
            }
        }
        Ok(())
    }

    async fn read_to_eof(&mut self, max_bytes: usize) -> Result<Vec<u8>, HttpError> {
        let mut out = Vec::new();
        loop {
            if !self.buffered().is_empty() {
                let len = self.buffered().len();
                if out.len().saturating_add(len) > max_bytes {
                    return Err(HttpError::TooLarge);
                }
                out.extend_from_slice(self.buffered());
                self.consume(len);
            }
            if self.fill().await? == 0 {
                return Ok(out);
            }
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn read_head(reader: &mut BufferedReader<'_>) -> Result<ResponseHead, HttpError> {
    let raw = reader.read_until(b"\r\n\r\n", MAX_HEADER_BYTES).await?;
    let text = std::str::from_utf8(&raw).map_err(|_| HttpError::Malformed)?;
    let mut lines = text.split("\r\n");
    let status_line = lines.next().ok_or(HttpError::Malformed)?;
    let status = parse_status_line(status_line)?;
    let framing = parse_headers(lines)?;
    Ok(ResponseHead { status, framing })
}

fn parse_status_line(line: &str) -> Result<u16, HttpError> {
    let mut parts = line.split_ascii_whitespace();
    let version = parts.next().ok_or(HttpError::Malformed)?;
    if !version.starts_with("HTTP/1.") {
        return Err(HttpError::Malformed);
    }
    let code = parts.next().ok_or(HttpError::Malformed)?;
    if code.len() != 3 {
        return Err(HttpError::Malformed);
    }
    code.parse::<u16>().map_err(|_| HttpError::Malformed)
}

fn parse_headers<'a>(lines: impl Iterator<Item = &'a str>) -> Result<BodyFraming, HttpError> {
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        let (name, raw_value) = line.split_once(':').ok_or(HttpError::Malformed)?;
        let value = raw_value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked |= has_chunked_token(value);
        } else if name.eq_ignore_ascii_case("content-length") {
            content_length = Some(merge_content_length(content_length, value)?);
        }
    }
    if chunked {
        return Ok(BodyFraming::Chunked);
    }
    Ok(content_length.map_or(BodyFraming::CloseDelimited, BodyFraming::ContentLength))
}

fn has_chunked_token(value: &str) -> bool {
    value
        .split(',')
        .any(|part| part.trim().eq_ignore_ascii_case("chunked"))
}

fn merge_content_length(prev: Option<usize>, raw: &str) -> Result<usize, HttpError> {
    let parsed = raw.parse::<usize>().map_err(|_| HttpError::Malformed)?;
    match prev {
        Some(existing) if existing != parsed => Err(HttpError::Malformed),
        _ => Ok(parsed),
    }
}

fn map_status(status: u16) -> Result<(), HttpError> {
    match status {
        200 => Ok(()),
        401 | 403 => Err(HttpError::Refused),
        404 => Err(HttpError::NotFound),
        413 => Err(HttpError::TooLarge),
        502..=504 => Err(HttpError::Offline),
        _ => Err(HttpError::Malformed),
    }
}

async fn read_body(
    reader: &mut BufferedReader<'_>,
    framing: BodyFraming,
    max_bytes: usize,
) -> Result<Vec<u8>, HttpError> {
    match framing {
        BodyFraming::ContentLength(len) => {
            if len > max_bytes {
                return Err(HttpError::TooLarge);
            }
            let mut out = Vec::with_capacity(len.min(INITIAL_BODY_CAP));
            reader.read_exact(len, &mut out).await?;
            Ok(out)
        }
        BodyFraming::Chunked => read_chunked_body(reader, max_bytes).await,
        BodyFraming::CloseDelimited => reader.read_to_eof(max_bytes).await,
    }
}

async fn read_chunked_body(
    reader: &mut BufferedReader<'_>,
    max_bytes: usize,
) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    let mut crlf = Vec::with_capacity(2);
    loop {
        let line = reader.read_until(b"\r\n", MAX_CHUNK_LINE_BYTES).await?;
        let text = std::str::from_utf8(&line).map_err(|_| HttpError::Malformed)?;
        let hex = text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16).map_err(|_| HttpError::Malformed)?;
        if size == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(size) > max_bytes {
            return Err(HttpError::TooLarge);
        }
        reader.read_exact(size, &mut out).await?;
        crlf.clear();
        reader.read_exact(2, &mut crlf).await?;
        if crlf != b"\r\n" {
            return Err(HttpError::Malformed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use async_net::TcpListener;
    use futures_lite::future::{block_on, race};
    use futures_lite::io::{AsyncReadExt as _, AsyncWriteExt as _};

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
    fn https_loads_system_roots_and_sends_tls_client_hello() {
        assert!(build_default_tls_config().is_ok());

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
}
