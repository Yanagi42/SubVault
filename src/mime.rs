//! Bounded pure-Rust RFC 5322 & MIME parser for `.eml` and `.mhtml` / `.mht` email exports.
//!
//! Zero external network calls, zero new crate dependencies (uses existing `base64` and
//! `encoding_rs`), bounded recursion/part count/memory caps:
//! - Unfolds RFC 5322 headers (`From`, `To`, `Delivered-To`, `Subject`, `Date`, `Content-Type`)
//!   and decodes RFC 2047 encoded-words (`=?charset?B?...?=` / `=?charset?Q?...?=`).
//! - Recursively walks `multipart/alternative`, `multipart/mixed`, `multipart/related`,
//!   `multipart/signed`, and nested `message/rfc822`.
//! - Decodes `quoted-printable` (soft line breaks `=\r\n` / `=\n` and `=XX` hex escapes)
//!   and `base64` payloads with per-part charset decoding.
//! - For `.mhtml` (`multipart/related`, e.g., QQ Mail / 163 Mail / Gmail single-file browser
//!   saves), selects the highest-content receipt HTML part (including embedded `<iframe>` parts).
//! - Detects attached `application/pdf` invoice parts and records attachment names/hint.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;

use crate::html_dom;

const MAX_MIME_DEPTH: usize = 8;
const MAX_MIME_PARTS: usize = 64;
const MAX_PART_DECODED_BYTES: usize = 8 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, Default)]
pub struct EmailHeaders {
    pub from: Option<String>,
    pub to: Option<String>,
    pub delivered_to: Option<String>,
    pub subject: Option<String>,
    pub date: Option<String>,
    pub message_id: Option<String>,
    pub content_type: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ParsedEmail {
    pub is_mhtml: bool,
    pub headers: EmailHeaders,
    pub html_body: Option<String>,
    pub text_body: Option<String>,
    pub has_pdf_attachment: bool,
    pub pdf_attachment_names: Vec<String>,
    pub first_pdf_attachment: Option<Vec<u8>>,
    pdf_parts: Vec<(String, Vec<u8>)>,
}

impl ParsedEmail {
    /// Returns all valid `%PDF-` attachments (up to `MAX_PART_DECODED_BYTES` = 8 MiB each).
    pub fn pdf_attachments(&self) -> Vec<(String, Vec<u8>)> {
        self.pdf_parts.clone()
    }
}

fn has_pdf_magic(bytes: &[u8]) -> bool {
    let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = rest
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(rest.len());
    rest[start..].starts_with(b"%PDF-")
}

/// Sniffs raw file bytes to determine whether they are an `.mhtml` (`multipart/related`)
/// or `.eml` (`message/rfc822`) container.
pub fn looks_like_eml_or_mhtml(bytes: &[u8]) -> Option<&'static str> {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if body.is_empty() || body.starts_with(b"%PDF-") || body.starts_with(b"PK\x03\x04") {
        return None;
    }
    let first_non_ws = body.iter().find(|&&b| !b.is_ascii_whitespace()).copied()?;
    if first_non_ws == b'<' {
        return None;
    }
    // Reject obvious binary files in header region
    let probe_end = body.len().min(MAX_HEADER_BYTES);
    let head_slice = &body[..probe_end];
    let (hdr_bytes, _) = split_headers_body(head_slice);
    if hdr_bytes.is_empty() || hdr_bytes.contains(&0) {
        return None;
    }
    let headers = parse_header_list(hdr_bytes);
    if headers.is_empty() {
        return None;
    }

    let mut has_from = false;
    let mut has_to = false;
    let mut has_subject = false;
    let mut has_date = false;
    let mut has_mime_ver = false;
    let mut has_received = false;
    let mut has_snapshot = false;
    let mut ct_lower = String::new();

    for (k, v) in &headers {
        match k.as_str() {
            "from" => has_from = true,
            "to" | "delivered-to" => has_to = true,
            "subject" => has_subject = true,
            "date" => has_date = true,
            "mime-version" => has_mime_ver = true,
            "received" | "return-path" | "message-id" => has_received = true,
            "snapshot-content-location" => has_snapshot = true,
            "content-type" => ct_lower = v.to_ascii_lowercase(),
            _ => {}
        }
    }

    let is_multipart_related = ct_lower.contains("multipart/related");
    if is_multipart_related && (has_snapshot || (has_mime_ver && !has_to && !has_received)) {
        return Some("multipart/related");
    }
    let mail_score = usize::from(has_from)
        + usize::from(has_to)
        + usize::from(has_subject)
        + usize::from(has_date)
        + usize::from(has_mime_ver)
        + usize::from(has_received)
        + usize::from(!ct_lower.is_empty());
    if mail_score >= 2 && (has_from || has_subject || has_received || has_mime_ver) {
        if is_multipart_related && has_snapshot {
            Some("multipart/related")
        } else {
            Some("message/rfc822")
        }
    } else {
        None
    }
}

/// Parses an `.eml` or `.mhtml`/`.mht` byte stream into headers, decoded HTML/plain body,
/// and PDF attachment metadata.
pub fn parse_email_or_mhtml(bytes: &[u8]) -> Option<ParsedEmail> {
    let detected = looks_like_eml_or_mhtml(bytes)?;
    let raw = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let (hdr_bytes, body_bytes) = split_headers_body(raw);
    let raw_headers = parse_header_list(hdr_bytes);
    if raw_headers.is_empty() {
        return None;
    }

    let mut headers = EmailHeaders::default();
    let mut has_snapshot = false;
    for (k, v) in &raw_headers {
        match k.as_str() {
            "from" if headers.from.is_none() => headers.from = Some(decode_rfc2047(v)),
            "to" if headers.to.is_none() => headers.to = Some(decode_rfc2047(v)),
            "delivered-to" if headers.delivered_to.is_none() => {
                headers.delivered_to = Some(decode_rfc2047(v));
            }
            "subject" if headers.subject.is_none() => headers.subject = Some(decode_rfc2047(v)),
            "date" if headers.date.is_none() => headers.date = Some(v.trim().to_string()),
            "message-id" if headers.message_id.is_none() => {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    headers.message_id = Some(trimmed.to_string());
                }
            }
            "content-type" if headers.content_type.is_none() => {
                headers.content_type = Some(v.trim().to_string());
            }
            "snapshot-content-location" => has_snapshot = true,
            _ => {}
        }
    }

    let is_mhtml = detected == "multipart/related" || has_snapshot;
    let mut collector = PartCollector::default();
    walk_mime_entity(&raw_headers, body_bytes, 0, &mut collector);

    let html_body = select_best_html_part(&collector.html_parts, is_mhtml);
    let text_body = collector
        .text_parts
        .into_iter()
        .max_by_key(|s| s.len())
        .filter(|s| !s.trim().is_empty());

    Some(ParsedEmail {
        is_mhtml,
        headers,
        html_body,
        text_body,
        has_pdf_attachment: !collector.pdf_names.is_empty()
            || collector.first_pdf.is_some()
            || !collector.pdf_parts.is_empty(),
        pdf_attachment_names: collector.pdf_names,
        first_pdf_attachment: collector.first_pdf,
        pdf_parts: collector.pdf_parts,
    })
}

#[derive(Default)]
struct PartCollector {
    parts_seen: usize,
    html_parts: Vec<String>,
    text_parts: Vec<String>,
    pdf_names: Vec<String>,
    first_pdf: Option<Vec<u8>>,
    pdf_parts: Vec<(String, Vec<u8>)>,
    pdf_total_bytes: usize,
}

fn walk_mime_entity(
    headers: &[(String, String)],
    body: &[u8],
    depth: usize,
    out: &mut PartCollector,
) {
    if depth >= MAX_MIME_DEPTH || out.parts_seen >= MAX_MIME_PARTS {
        return;
    }
    out.parts_seen += 1;

    let ct_raw = header_val(headers, "content-type").unwrap_or("text/plain; charset=utf-8");
    let (mime_type, params) = parse_content_type(ct_raw);
    let cte = header_val(headers, "content-transfer-encoding")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let cd_raw = header_val(headers, "content-disposition").unwrap_or("");
    let filename = extract_filename_param(cd_raw)
        .or_else(|| param_val(&params, "name").map(|s| decode_rfc2047(&s)));

    if mime_type.starts_with("multipart/") {
        if let Some(boundary) = param_val(&params, "boundary") {
            if !boundary.is_empty() {
                for part_bytes in split_multipart_parts(body, &boundary) {
                    if out.parts_seen >= MAX_MIME_PARTS {
                        break;
                    }
                    let (p_hdr_bytes, p_body) = split_headers_body(part_bytes);
                    let p_hdrs = parse_header_list(p_hdr_bytes);
                    walk_mime_entity(&p_hdrs, p_body, depth + 1, out);
                }
            }
        }
        return;
    }

    if mime_type == "message/rfc822" {
        let decoded = decode_transfer_encoding(body, &cte);
        let (p_hdr_bytes, p_body) = split_headers_body(&decoded);
        let p_hdrs = parse_header_list(p_hdr_bytes);
        walk_mime_entity(&p_hdrs, p_body, depth + 1, out);
        return;
    }

    let is_pdf = mime_type == "application/pdf"
        || filename
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".pdf"));
    if is_pdf {
        let att_name = filename
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                if out.pdf_names.is_empty() {
                    "attachment.pdf".to_string()
                } else {
                    format!("attachment-{}.pdf", out.pdf_names.len() + 1)
                }
            });
        if out.pdf_names.len() < 16 {
            out.pdf_names.push(att_name.clone());
        }
        let within_raw_cap = if cte == "base64" {
            let b64_chars = body
                .iter()
                .filter(|&&b| !b.is_ascii_whitespace() && b != b'=')
                .count();
            (b64_chars * 3) / 4 <= MAX_PART_DECODED_BYTES
        } else if cte == "quoted-printable" {
            true
        } else {
            body.len() <= MAX_PART_DECODED_BYTES
        };
        if within_raw_cap && out.pdf_parts.len() < 16 {
            let decoded = decode_transfer_encoding(body, &cte);
            if has_pdf_magic(&decoded) && decoded.len() <= MAX_PART_DECODED_BYTES {
                if out.first_pdf.is_none() {
                    out.first_pdf = Some(decoded.clone());
                }
                if out.pdf_total_bytes.saturating_add(decoded.len()) <= MAX_PART_DECODED_BYTES * 4 {
                    out.pdf_total_bytes += decoded.len();
                    out.pdf_parts.push((att_name, decoded));
                }
            }
        }
        return;
    }

    // Ignore binary attachments/images/CSS/JS
    if !matches!(
        mime_type.as_str(),
        "text/html" | "text/plain" | "application/xhtml+xml"
    ) {
        return;
    }
    let is_attachment = cd_raw
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("attachment");
    if is_attachment && mime_type == "text/plain" {
        return;
    }

    let decoded_bytes = decode_transfer_encoding(body, &cte);
    let charset = param_val(&params, "charset");
    let Some(text) = html_dom::decode_bytes_with_charset(&decoded_bytes, charset.as_deref()) else {
        return;
    };
    if text.trim().is_empty() {
        return;
    }

    if mime_type == "text/html" || mime_type == "application/xhtml+xml" {
        out.html_parts.push(text);
    } else {
        out.text_parts.push(text);
    }
}

fn select_best_html_part(parts: &[String], is_mhtml: bool) -> Option<String> {
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        return Some(parts[0].clone());
    }
    if !is_mhtml {
        return parts.iter().max_by_key(|p| p.len()).cloned();
    }
    // For `.mhtml` (`multipart/related`, e.g., QQ Mail / 163 Mail single-file save with
    // outer webmail shell + inner iframe HTML part), prefer a non-shell HTML part that
    // contains real receipt/billing text over the outer iframe wrapper.
    let mut best_idx = 0usize;
    let mut best_score = i64::MIN;
    for (idx, html) in parts.iter().enumerate() {
        let doc = html_dom::parse_html_doc(html);
        let mut score: i64 = 0;
        if doc.webmail_shell_iframe_only {
            score -= 500;
        } else if doc.has_external_iframe {
            score -= 100;
        }
        let line_count = doc.lines.len() as i64;
        score += line_count.min(200) * 2;
        if doc.lines.iter().any(|l| {
            l.text.contains('$')
                || l.text.contains('¥')
                || l.text.contains('￥')
                || l.text.contains('€')
                || l.text.contains('£')
                || l.text.contains('₩')
                || l.text.contains('₺')
        }) {
            score += 300;
        }
        if !doc.tables.is_empty() {
            score += 100;
        }
        if score > best_score {
            best_score = score;
            best_idx = idx;
        }
    }
    Some(parts[best_idx].clone())
}

fn split_headers_body(raw: &[u8]) -> (&[u8], &[u8]) {
    let limit = raw.len().min(MAX_HEADER_BYTES);
    let head = &raw[..limit];
    for i in 0..head.len() {
        if i + 3 < head.len()
            && head[i] == b'\r'
            && head[i + 1] == b'\n'
            && head[i + 2] == b'\r'
            && head[i + 3] == b'\n'
        {
            return (&raw[..i], &raw[i + 4..]);
        }
        if i + 1 < head.len() && head[i] == b'\n' && head[i + 1] == b'\n' {
            return (&raw[..i], &raw[i + 2..]);
        }
    }
    (head, &[])
}

fn parse_header_list(hdr_bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(hdr_bytes);
    let mut out: Vec<(String, String)> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, val)) = out.last_mut() {
                if val.len() < 8192 {
                    val.push(' ');
                    val.push_str(line.trim());
                }
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            if !key.is_empty()
                && key.len() <= 64
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                out.push((key, v.trim().to_string()));
            }
        }
    }
    out
}

fn header_val<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn parse_content_type(raw: &str) -> (String, Vec<(String, String)>) {
    let mut parts = split_semicolon_params(raw);
    let main = parts
        .first()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "text/plain".to_string());
    let mut params = Vec::new();
    for seg in parts.drain(..).skip(1) {
        if let Some((k, v)) = seg.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = unquote_param(v.trim());
            params.push((key, val));
        }
    }
    (main, params)
}

fn split_semicolon_params(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escape = false;
    for ch in s.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escape = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            cur.push(ch);
            continue;
        }
        if ch == ';' && !in_quotes {
            out.push(std::mem::take(&mut cur));
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn unquote_param(v: &str) -> String {
    v.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

fn param_val(params: &[(String, String)], key: &str) -> Option<String> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

fn extract_filename_param(cd_raw: &str) -> Option<String> {
    let (_, params) = parse_content_type(cd_raw);
    if let Some(raw_star) = param_val(&params, "filename*") {
        // RFC 5987 / 2231 `UTF-8''encoded%20name.pdf`
        if let Some((charset, rest)) = raw_star.split_once('\'') {
            let encoded = rest.split_once('\'').map_or(rest, |(_, e)| e);
            let bytes = percent_decode_bytes(encoded);
            if let Some(s) = html_dom::decode_bytes_with_charset(&bytes, Some(charset)) {
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    param_val(&params, "filename").map(|s| decode_rfc2047(&s))
}

fn percent_decode_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(b[i + 1]), hex_nibble(b[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn split_multipart_parts<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let dash_boundary = format!("--{boundary}");
    let delim = dash_boundary.as_bytes();
    let mut positions: Vec<(usize, usize, bool)> = Vec::new();

    let mut line_start = 0usize;
    while line_start < body.len() {
        let line_end = body[line_start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(body.len(), |rel| line_start + rel);
        let content_end = if line_end > line_start && body[line_end - 1] == b'\r' {
            line_end - 1
        } else {
            line_end
        };
        let line = &body[line_start..content_end];
        if let Some(after) = line.strip_prefix(delim) {
            let trimmed = trim_ascii_end(after);
            let is_end = trimmed.starts_with(b"--");
            if trimmed.is_empty() || is_end {
                let next_start = if line_end < body.len() {
                    line_end + 1
                } else {
                    body.len()
                };
                positions.push((line_start, next_start, is_end));
                if is_end {
                    break;
                }
            }
        }
        line_start = if line_end < body.len() {
            line_end + 1
        } else {
            body.len()
        };
    }

    let mut parts = Vec::new();
    for pair in positions.windows(2) {
        let (_, part_start, was_end) = pair[0];
        let (next_delim_start, _, _) = pair[1];
        if was_end || part_start >= next_delim_start {
            continue;
        }
        let mut end = next_delim_start;
        if end > part_start && body[end - 1] == b'\n' {
            end -= 1;
            if end > part_start && body[end - 1] == b'\r' {
                end -= 1;
            }
        }
        parts.push(&body[part_start..end]);
    }
    parts
}

fn trim_ascii_end(b: &[u8]) -> &[u8] {
    let mut end = b.len();
    while end > 0 && b[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    &b[..end]
}

fn decode_transfer_encoding(body: &[u8], cte: &str) -> Vec<u8> {
    match cte {
        "quoted-printable" => decode_quoted_printable(body),
        "base64" => decode_mime_base64(body),
        _ => body[..body.len().min(MAX_PART_DECODED_BYTES)].to_vec(),
    }
}

/// Decodes MIME quoted-printable bytes (handling `=\r\n` and `=\n` soft line breaks and `=XX`).
pub fn decode_quoted_printable(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len().min(MAX_PART_DECODED_BYTES));
    let mut i = 0usize;
    while i < raw.len() && out.len() < MAX_PART_DECODED_BYTES {
        if raw[i] == b'=' {
            // Soft line break `=[ \t]*(\r\n|\n)`
            let mut k = i + 1;
            while k < raw.len() && matches!(raw[k], b' ' | b'\t') {
                k += 1;
            }
            if k < raw.len() && raw[k] == b'\r' {
                if k + 1 < raw.len() && raw[k + 1] == b'\n' {
                    i = k + 2;
                    continue;
                }
                i = k + 1;
                continue;
            }
            if k < raw.len() && raw[k] == b'\n' {
                i = k + 1;
                continue;
            }
            if i + 2 < raw.len() {
                if let (Some(hi), Some(lo)) = (hex_nibble(raw[i + 1]), hex_nibble(raw[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(raw[i]);
        i += 1;
    }
    out
}

/// Decodes MIME base64 (strips ASCII whitespace/newlines, pads missing `=`).
pub fn decode_mime_base64(raw: &[u8]) -> Vec<u8> {
    let max_b64 = (MAX_PART_DECODED_BYTES / 3) * 4 + 8;
    let mut cleaned = Vec::with_capacity(raw.len().min(max_b64));
    for &b in raw {
        if b.is_ascii_whitespace() {
            continue;
        }
        if cleaned.len() >= max_b64 {
            break;
        }
        cleaned.push(b);
    }
    while !cleaned.len().is_multiple_of(4) {
        cleaned.push(b'=');
    }
    B64.decode(&cleaned)
        .unwrap_or_else(|_| raw[..raw.len().min(MAX_PART_DECODED_BYTES)].to_vec())
}

/// Decodes RFC 2047 encoded-words (`=?charset?B?...?=` / `=?charset?Q?...?=`),
/// ignoring linear whitespace between adjacent encoded-words per RFC 2047 §6.2.
pub fn decode_rfc2047(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    let mut last_was_encoded = false;

    while i < raw.len() {
        let rest = &raw[i..];
        if let Some(rel) = rest.find("=?") {
            let gap = &rest[..rel];
            if let Some((decoded_word, word_len)) = parse_one_encoded_word(&rest[rel..]) {
                if !(last_was_encoded && gap.chars().all(char::is_whitespace)) {
                    out.push_str(gap);
                }
                out.push_str(&decoded_word);
                i += rel + word_len;
                last_was_encoded = true;
                continue;
            }
            out.push_str(&rest[..rel + 2]);
            i += rel + 2;
            last_was_encoded = false;
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

fn parse_one_encoded_word(s: &str) -> Option<(String, usize)> {
    let after = s.strip_prefix("=?")?;
    let q1 = after.find('?')?;
    let charset_raw = &after[..q1];
    // Strip optional RFC 2231 language tag `UTF-8*en`
    let charset = charset_raw.split('*').next().unwrap_or(charset_raw).trim();
    if charset.is_empty() || charset.len() > 40 {
        return None;
    }
    let after_q1 = &after[q1 + 1..];
    let enc_ch = after_q1.as_bytes().first().copied()?;
    if after_q1.as_bytes().get(1) != Some(&b'?') {
        return None;
    }
    let payload_start = &after_q1[2..];
    let end_rel = payload_start.find("?=")?;
    let payload = &payload_start[..end_rel];
    if payload.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let bytes = match enc_ch {
        b'B' | b'b' => decode_mime_base64(payload.as_bytes()),
        b'Q' | b'q' => decode_rfc2047_q(payload.as_bytes()),
        _ => return None,
    };
    let text = html_dom::decode_bytes_with_charset(&bytes, Some(charset))
        .unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
    let total_len = 2 + q1 + 1 + 2 + end_rel + 2;
    Some((text, total_len))
}

fn decode_rfc2047_q(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        if raw[i] == b'_' {
            out.push(b' ');
            i += 1;
        } else if raw[i] == b'=' && i + 2 < raw.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(raw[i + 1]), hex_nibble(raw[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(raw[i]);
            i += 1;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rfc2047_utf8_gbk_and_quoted_printable_soft_breaks() {
        let utf8_sub = "=?UTF-8?B?5oKo55qE?= =?UTF-8?B?IEdvb2dsZSBPbmUg5pS25o2u?=";
        assert_eq!(decode_rfc2047(utf8_sub), "您的 Google One 收据");

        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("阿里云账单通知");
        let gbk_b64 = format!("=?GB18030?B?{}?=", B64.encode(&gbk_bytes));
        assert_eq!(decode_rfc2047(&gbk_b64), "阿里云账单通知");

        let q_sub = "=?UTF-8?Q?Receipt_from_xAI_=2430.00?=";
        assert_eq!(decode_rfc2047(q_sub), "Receipt from xAI $30.00");

        let qp = b"Amount paid: $19.=\r\n99=20USD\r\n";
        assert_eq!(
            String::from_utf8(decode_quoted_printable(qp)).unwrap(),
            "Amount paid: $19.99 USD\r\n"
        );
    }

    #[test]
    fn parses_multipart_eml_with_qp_html_and_pdf_attachment() {
        let eml = concat!(
            "From: \"xAI Billing\" <billing@x.ai>\r\n",
            "To: Alice <alice@example.com>\r\n",
            "Date: Thu, 15 Oct 2026 10:23:14 +0800\r\n",
            "Subject: =?UTF-8?Q?Receipt_from_xAI?=\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"mix123\"\r\n",
            "\r\n",
            "--mix123\r\n",
            "Content-Type: multipart/alternative; boundary=\"alt456\"\r\n",
            "\r\n",
            "--alt456\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Amount paid: $30.00\r\n",
            "--alt456\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "<html><body><h1>Receipt from xAI</h1><p>Amount paid: $3=\r\n0.00</p></body></html>\r\n",
            "--alt456--\r\n",
            "--mix123\r\n",
            "Content-Type: application/pdf; name=\"invoice.pdf\"\r\n",
            "Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQK\r\n",
            "--mix123--\r\n"
        );
        assert_eq!(
            looks_like_eml_or_mhtml(eml.as_bytes()),
            Some("message/rfc822")
        );
        let parsed = parse_email_or_mhtml(eml.as_bytes()).unwrap();
        assert!(!parsed.is_mhtml);
        assert_eq!(
            parsed.headers.from.as_deref(),
            Some("\"xAI Billing\" <billing@x.ai>")
        );
        assert_eq!(
            parsed.headers.to.as_deref(),
            Some("Alice <alice@example.com>")
        );
        assert_eq!(parsed.headers.subject.as_deref(), Some("Receipt from xAI"));
        assert!(parsed.html_body.as_deref().unwrap().contains("$30.00"));
        assert!(parsed.has_pdf_attachment);
        assert_eq!(parsed.pdf_attachment_names, vec!["invoice.pdf"]);
    }

    #[test]
    fn parses_mhtml_preferring_embedded_iframe_receipt_over_webmail_shell() {
        let mhtml = concat!(
            "From: <Saved by Blink>\r\n",
            "Snapshot-Content-Location: https://mail.qq.com/cgi-bin/frame_html\r\n",
            "Subject: =?UTF-8?B?UVHpgq7nrrE=?=\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/related; type=\"text/html\"; boundary=\"----MHTML\"\r\n",
            "\r\n",
            "------MHTML\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "<html><head><title>QQ邮箱</title></head><body><nav>收件箱</nav><iframe id=\"mainFrame\" src=\"cid:frame-1\"></iframe></body></html>\r\n",
            "------MHTML\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "Content-ID: <frame-1>\r\n",
            "\r\n",
            "<html><body><h2>Receipt from Kestrel Cloud</h2><table><tr><td>Pro Plan</td><td>$19.=\r\n99/month</td></tr><tr><td>Total</td><td>$19.99</td></tr></table></body></html>\r\n",
            "------MHTML--\r\n"
        );
        assert_eq!(
            looks_like_eml_or_mhtml(mhtml.as_bytes()),
            Some("multipart/related")
        );
        let parsed = parse_email_or_mhtml(mhtml.as_bytes()).unwrap();
        assert!(parsed.is_mhtml);
        let html = parsed.html_body.unwrap();
        assert!(html.contains("Kestrel Cloud"), "{html}");
        assert!(html.contains("$19.99/month"), "{html}");
    }

    #[test]
    fn extracts_multiple_pdf_attachments_and_message_id() {
        let pdf1 = b"%PDF-1.4\n%%EOF\n";
        let pdf2 = b"\xEF\xBB\xBF  %PDF-1.7\n%%EOF\n";
        let eml = format!(
            concat!(
                "From: Stripe <receipts@stripe.com>\r\n",
                "To: owner@example.com\r\n",
                "Message-ID: <inv-2026-10@stripe.com>\r\n",
                "Subject: Invoice + Receipt\r\n",
                "MIME-Version: 1.0\r\n",
                "Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n",
                "--B\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSee attached.\r\n",
                "--B\r\nContent-Type: application/pdf; name=\"invoice-1.pdf\"\r\n",
                "Content-Disposition: attachment; filename=\"invoice-1.pdf\"\r\n",
                "Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                "--B\r\nContent-Type: application/octet-stream; name=\"receipt-2.pdf\"\r\n",
                "Content-Disposition: attachment; filename=\"receipt-2.pdf\"\r\n",
                "Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                "--B\r\nContent-Type: application/pdf; name=\"broken.pdf\"\r\n",
                "Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                "--B--\r\n"
            ),
            B64.encode(pdf1),
            B64.encode(pdf2),
            B64.encode(b"not a pdf")
        );
        let parsed = parse_email_or_mhtml(eml.as_bytes()).unwrap();
        assert_eq!(
            parsed.headers.message_id.as_deref(),
            Some("<inv-2026-10@stripe.com>")
        );
        let pdfs = parsed.pdf_attachments();
        assert_eq!(pdfs.len(), 2);
        assert_eq!(pdfs[0].0, "invoice-1.pdf");
        assert_eq!(pdfs[0].1, pdf1);
        assert_eq!(pdfs[1].0, "receipt-2.pdf");
        assert_eq!(pdfs[1].1, pdf2);
    }
}
