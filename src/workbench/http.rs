use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const MAX_HTTP_BODY: usize = 16 * 1024 * 1024; // 16 MiB (handles 8 MiB file in base64)
const MAX_REQUEST_LINE: usize = 8 * 1024;
const MAX_HEADERS_BYTES: usize = 32 * 1024;
pub(super) const REQUEST_DEADLINE: Duration = Duration::from_secs(30);

pub(super) struct HttpRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) query: BTreeMap<String, String>,
    pub(super) headers: BTreeMap<String, String>,
    pub(super) body: Vec<u8>,
}

pub(super) struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: String,
    extra_headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

impl HttpResponse {
    pub(super) fn ok_bytes(content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: content_type.to_string(),
            extra_headers: Vec::new(),
            body,
        }
    }

    pub(super) fn json(status: u16, value: Value) -> Self {
        let reason = match status {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Payload Too Large",
            423 => "Locked",
            501 => "Not Implemented",
            502 => "Bad Gateway",
            503 => "Service Unavailable",
            _ => "Internal Server Error",
        };
        let body = serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8".to_string(),
            extra_headers: Vec::new(),
            body,
        }
    }

    pub(super) fn error(status: u16, code: &str, message: &str) -> Self {
        Self::json(
            status,
            json!({
                "ok": false,
                "error": code,
                "message": message
            }),
        )
    }

    pub(super) fn with_header(mut self, k: &str, v: impl Into<String>) -> Self {
        self.extra_headers.push((k.to_string(), v.into()));
        self
    }
}

pub(super) fn is_allowed_host(host: &str, port: u16) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    lower == format!("127.0.0.1:{port}") || lower == format!("localhost:{port}")
}

pub(super) fn is_allowed_origin(origin: &str, port: u16) -> bool {
    let lower = origin.trim().to_ascii_lowercase();
    lower == format!("http://127.0.0.1:{port}") || lower == format!("http://localhost:{port}")
}

fn read_line_limited<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<String>, HttpResponse> {
    let mut buf = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|_| HttpResponse::error(400, "bad_request", "请求读取失败"))?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > max_bytes {
                return Err(HttpResponse::error(400, "header_too_large", "请求头过长"));
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            break;
        } else {
            let len = available.len();
            if buf.len() + len > max_bytes {
                return Err(HttpResponse::error(400, "header_too_large", "请求头过长"));
            }
            buf.extend_from_slice(available);
            reader.consume(len);
        }
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| HttpResponse::error(400, "bad_header", "请求头包含非法字符"))
}

pub(super) fn read_http_request(
    stream: &mut TcpStream,
) -> Result<Option<HttpRequest>, HttpResponse> {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|_| HttpResponse::error(500, "stream_error", "连接读取失败"))?,
    );
    let Some(request_line) = read_line_limited(&mut reader, MAX_REQUEST_LINE)? else {
        return Ok(None);
    };
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err(HttpResponse::error(400, "bad_request", "请求行无效"));
    }
    let method = parts[0].to_ascii_uppercase();
    let raw_target = parts[1];
    let (path, query) = split_path_query(raw_target);

    let mut headers = BTreeMap::new();
    let mut header_count = 0usize;
    let mut header_bytes = request_line.len();
    loop {
        if Instant::now() > deadline {
            return Err(HttpResponse::error(400, "request_timeout", "请求读取超时"));
        }
        let Some(line) = read_line_limited(&mut reader, MAX_REQUEST_LINE)? else {
            break;
        };
        if line == "\r\n" || line == "\n" {
            break;
        }
        header_bytes += line.len();
        header_count += 1;
        if header_count > 64 || header_bytes > MAX_HEADERS_BYTES {
            return Err(HttpResponse::error(
                400,
                "too_many_headers",
                "请求头过多或过大",
            ));
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if matches!(key.as_str(), "host" | "origin" | "content-length")
                && headers.contains_key(&key)
            {
                return Err(HttpResponse::error(
                    400,
                    "duplicate_header",
                    "存在重复的关键请求头",
                ));
            }
            headers.insert(key, val);
        }
    }

    if headers.contains_key("transfer-encoding") {
        return Err(HttpResponse::error(
            501,
            "transfer_encoding_unsupported",
            "不支持分块传输编码",
        ));
    }

    let content_len = match headers.get("content-length") {
        None => 0,
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|_| HttpResponse::error(400, "bad_content_length", "Content-Length 无效"))?,
    };
    if content_len > MAX_HTTP_BODY {
        return Err(HttpResponse::error(
            413,
            "payload_too_large",
            "上传文件超过单次 8 MiB 限制",
        ));
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| HttpResponse::error(400, "request_timeout", "请求读取超时"))?;
        let _ = reader.get_ref().set_read_timeout(Some(remaining));
        reader
            .read_exact(&mut body)
            .map_err(|_| HttpResponse::error(400, "incomplete_body", "请求体读取不完整"))?;
    }

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    }))
}

fn sanitize_header_value(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\r' && c != '\n' && c != '\0')
        .collect()
}

pub(super) fn write_http_response(stream: &mut TcpStream, resp: HttpResponse) -> io::Result<()> {
    let safe_ct = sanitize_header_value(&resp.content_type);
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        safe_ct,
        resp.body.len()
    );
    let has_custom_csp = resp
        .extra_headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-security-policy"));
    if !has_custom_csp {
        head.push_str(
            "Content-Security-Policy: default-src 'self'; img-src 'self' data: blob:; frame-src 'self' blob:; object-src 'self' blob:; style-src 'self' 'unsafe-inline'\r\n",
        );
    }
    for (k, v) in resp.extra_headers {
        let safe_k = sanitize_header_value(&k);
        let safe_v = sanitize_header_value(&v);
        if !safe_k.is_empty() {
            head.push_str(&format!("{safe_k}: {safe_v}\r\n"));
        }
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&resp.body)?;
    stream.flush()
}

fn split_path_query(raw: &str) -> (String, BTreeMap<String, String>) {
    let mut query = BTreeMap::new();
    let (path, qstr) = match raw.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw, None),
    };
    if let Some(q) = qstr {
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (url_decode(k), url_decode(v)),
                None => (url_decode(pair), String::new()),
            };
            query.insert(k, v);
        }
    }
    (path.to_string(), query)
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(super) fn check_token(req: &HttpRequest, expected: &str) -> bool {
    if let Some(header_tok) = req.headers.get("x-subvault-token") {
        if constant_time_eq(header_tok.as_bytes(), expected.as_bytes()) {
            return true;
        }
    }
    false
}

pub(super) fn parse_json_body(req: &HttpRequest) -> Result<Value, HttpResponse> {
    serde_json::from_slice(&req.body)
        .map_err(|_| HttpResponse::error(400, "invalid_json", "请求数据格式不正确"))
}

fn percent_encode_rfc5987(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        let is_attr_char = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
            );
        if is_attr_char {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

pub(super) fn content_disposition(disposition_type: &str, display_name: &str) -> String {
    let clean: String = display_name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\\' | '/' | ';'))
        .take(180)
        .collect();
    let clean = if clean.trim().is_empty() {
        "bill.bin".to_string()
    } else {
        clean.trim().to_string()
    };
    let ascii_fallback: String = clean
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | ';') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii_fallback = if ascii_fallback.trim_matches('_').is_empty() {
        "bill.bin".to_string()
    } else {
        ascii_fallback
    };
    let utf8_encoded = percent_encode_rfc5987(&clean);
    format!("{disposition_type}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{utf8_encoded}")
}
