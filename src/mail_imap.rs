//! Bounded, protocol-level read-only pure-Rust IMAP4rev1 (`RFC 3501`) client.
//!
//! Security and operational invariants:
//! - **Protocol-level read-only**: ONLY sends `CAPABILITY`, `ID` (RFC 2971), `LOGIN`, `LIST`,
//!   `EXAMINE`, `UID SEARCH`, `UID FETCH ... BODY.PEEK[...]`, and `LOGOUT`. Never constructs
//!   or sends `SELECT`, `STORE`, `EXPUNGE`, `DELETE`, `APPEND`, `COPY`, `MOVE`, or non-`PEEK`
//!   `BODY[...]` fetches.
//! - **Strict TLS**: Uses `rustls` (`ring` provider) + `webpki-roots` Mozilla CAs with strict
//!   certificate and SNI verification for all remote hosts. Plain TCP is hard-refused unless
//!   `allow_insecure_loopback_plain == true` AND `host == "127.0.0.1"`.
//! - **Proxy tunneling**: Supports direct connections, environment proxy (`HTTPS_PROXY` /
//!   `ALL_PROXY`), HTTP `CONNECT` proxies (with optional Basic auth), and SOCKS5 / SOCKS5h
//!   proxies (RFC 1928 with ATYP `0x03` remote domain resolution + optional RFC 1929 auth).
//! - **Bounded I/O**: Enforces 15s connect timeout, 30s read/write timeout, `MAX_MAIL_BYTES`
//!   (8 MiB) message limit, and `MAX_MAIL_BYTES + 1 MiB` wire literal cap.
//! - **Zero credential/body logging**: `Debug` implementations redact secrets and raw email bytes.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD as B64_STD, STANDARD_NO_PAD as B64_NO_PAD};
use base64::Engine;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{json, Value};

use crate::mime::decode_rfc2047;

/// Hard upper bound on a single fetched email payload (8 MiB).
pub const MAX_MAIL_BYTES: usize = 8 * 1024 * 1024;

const MAX_RESPONSE_BYTES: usize = MAX_MAIL_BYTES + 1024 * 1024;
const MAX_LINE_BYTES: usize = 256 * 1024;
const MAX_PROXY_HEADER_BYTES: usize = 16 * 1024;
const MAX_PREVIEW_ITEMS: usize = 300;
const LOCAL_FILTER_SCAN_CAP: usize = 300;
const HEADER_FETCH_BATCH_SIZE: usize = 50;
const SIZE_FETCH_BATCH_SIZE: usize = 100;
const MAX_BODYSTRUCTURE_DEPTH: usize = 16;
const MAX_IMAP_UNREAD_RESPONSES: usize = 20_000;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const IO_TIMEOUT: Duration = Duration::from_secs(30);

const DEFAULT_BILL_QUERY: &str = "receipt OR invoice OR billing OR 账单 OR 发票 OR 收据 OR 续订";

/// Connection parameters for a read-only IMAP session.
#[derive(Clone)]
pub struct MailConnectConfig {
    pub provider: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub secret: String,
    pub proxy_url: Option<String>,
    pub allow_insecure_loopback_plain: bool,
}

impl fmt::Debug for MailConnectConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailConnectConfig")
            .field("provider", &self.provider)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("secret", &"<redacted>")
            .field(
                "proxy_url",
                &self.proxy_url.as_deref().map(redact_proxy_url_for_display),
            )
            .field(
                "allow_insecure_loopback_plain",
                &self.allow_insecure_loopback_plain,
            )
            .finish()
    }
}

/// Metadata for a mailbox / Gmail label returned by `LIST`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailboxInfo {
    pub name: String,
    pub selectable: bool,
    pub is_gmail_all: bool,
}

impl MailboxInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "selectable": self.selectable,
            "is_gmail_all": self.is_gmail_all,
        })
    }
}

/// Result of `test_connection_and_list`.
#[derive(Clone, Debug)]
pub struct TestConnectionResult {
    pub capabilities: Vec<String>,
    pub has_gmail_ext: bool,
    pub mailboxes: Vec<MailboxInfo>,
}

/// Filter parameters for `preview_messages`.
#[derive(Clone, Debug)]
pub struct MailPreviewRequest {
    pub mailbox: String,
    pub since_days: Option<u32>,
    pub search_query: Option<String>,
    pub max_items: usize,
}

/// Lightweight message metadata returned by `preview_messages`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailPreviewItem {
    pub uid: u32,
    pub size_bytes: u64,
    pub internal_date: String,
    pub date_iso: Option<String>,
    pub from: String,
    pub subject: String,
    pub message_id: Option<String>,
    pub has_pdf_attachment: bool,
}

/// Result of `preview_messages`.
#[derive(Clone, Debug)]
pub struct MailPreviewResult {
    pub mailbox: String,
    pub uidvalidity: u32,
    pub total_matched: usize,
    pub items: Vec<MailPreviewItem>,
}

/// Verbatim fetched RFC 5322 `.eml` message bytes for a single UID.
#[derive(Clone)]
pub struct FetchedMessage {
    pub uid: u32,
    pub size_bytes: u64,
    pub raw_eml: Vec<u8>,
}

impl fmt::Debug for FetchedMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchedMessage")
            .field("uid", &self.uid)
            .field("size_bytes", &self.size_bytes)
            .field("raw_eml_len", &self.raw_eml.len())
            .finish()
    }
}

/// Structured, actionable IMAP error with stable machine code and Chinese user guidance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailError {
    pub code: &'static str,
    pub message: String,
}

impl MailError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for MailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for MailError {}

/// Returns built-in IMAP presets for major email providers and custom servers.
pub fn provider_presets() -> Value {
    json!([
        {
            "id": "gmail",
            "name": "Gmail",
            "recommended": true,
            "host": "imap.gmail.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("gmail"),
            "secret_hint": "16 位 Google 应用专用密码（直接粘贴即可，空格会自动去除）",
            "supports_gmail_ext": true,
            "needs_proxy_hint_cn": true,
            "oauth_required": false
        },
        {
            "id": "qq",
            "name": "QQ 邮箱",
            "recommended": false,
            "host": "imap.qq.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("qq"),
            "secret_hint": "QQ 邮箱网页端「设置 → 账号」开启 IMAP 后生成的 16 位授权码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "163",
            "name": "163 邮箱",
            "recommended": false,
            "host": "imap.163.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("163"),
            "secret_hint": "网易 163 邮箱网页端开启 IMAP 后生成的客户端授权密码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "126",
            "name": "126 邮箱",
            "recommended": false,
            "host": "imap.126.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("126"),
            "secret_hint": "网易 126 邮箱网页端开启 IMAP 后生成的客户端授权密码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "icloud",
            "name": "iCloud",
            "recommended": false,
            "host": "imap.mail.me.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("icloud"),
            "secret_hint": "在 appleid.apple.com 生成的 App 专用密码（xxxx-xxxx-xxxx-xxxx）",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "tencent_exmail",
            "name": "腾讯企业邮",
            "recommended": false,
            "host": "imap.exmail.qq.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("tencent_exmail"),
            "secret_hint": "企业微信邮箱「设置 → 邮箱绑定/客户端专用密码」生成的授权密码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "ali_exmail",
            "name": "阿里企业邮",
            "recommended": false,
            "host": "imap.qiye.aliyun.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("ali_exmail"),
            "secret_hint": "阿里企业邮箱「账户与安全 → 第三方客户端安全密码」生成的专用密码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "fastmail",
            "name": "Fastmail",
            "recommended": false,
            "host": "imap.fastmail.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("fastmail"),
            "secret_hint": "在 Fastmail「Settings → Privacy & Security → App Passwords」创建的只读 IMAP 应用密码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        },
        {
            "id": "outlook",
            "name": "Outlook / Microsoft 365",
            "recommended": false,
            "host": "outlook.office365.com",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("outlook"),
            "secret_hint": "微软已停用基础 IMAP 密码登录，请使用邮件转发或手动导出 .eml 导入",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": true,
            "unsupported_notice": "Microsoft Outlook / Microsoft 365 已停用基础 IMAP 密码登录，需要 OAuth2 授权；SubVault 坚持零 OAuth，不支持直接密码同步 Outlook。建议在 Outlook 设置账单邮件自动转发至支持的邮箱，或手动导出 .eml 拖入导入。"
        },
        {
            "id": "custom",
            "name": "自定义 IMAP",
            "recommended": false,
            "host": "",
            "port": 993,
            "default_mailbox": "INBOX",
            "default_search_query": default_bill_search_query("custom"),
            "secret_hint": "邮箱服务商提供的 IMAP 密码或应用专用授权码",
            "supports_gmail_ext": false,
            "needs_proxy_hint_cn": false,
            "oauth_required": false
        }
    ])
}

/// Default bilingual receipt/invoice search query for inbox smart filtering.
pub fn default_bill_search_query(_provider: &str) -> &'static str {
    DEFAULT_BILL_QUERY
}

/// Normalizes an IMAP secret for the given provider.
///
/// Strips all whitespace for Gmail 16-character App Passwords (`xxxx xxxx xxxx xxxx`),
/// and trims leading/trailing whitespace for other providers.
pub fn normalize_secret_for_provider(provider: &str, secret: &str) -> String {
    if provider.trim().eq_ignore_ascii_case("gmail") {
        secret.chars().filter(|c| !c.is_whitespace()).collect()
    } else {
        secret.trim().to_string()
    }
}

/// Tests IMAP connectivity, TLS/proxy tunneling, authentication, and lists all mailboxes/labels.
pub fn test_connection_and_list(
    cfg: &MailConnectConfig,
) -> Result<TestConnectionResult, MailError> {
    let mut client = ImapClient::connect_and_authenticate(cfg)?;
    let mailboxes = client.list_mailboxes()?;
    let capabilities = client.capabilities.clone();
    let has_gmail_ext = client.has_gmail_ext;
    client.logout();
    Ok(TestConnectionResult {
        capabilities,
        has_gmail_ext,
        mailboxes,
    })
}

/// Previews matching messages in a read-only `EXAMINE` session without marking anything `\Seen`.
pub fn preview_messages(
    cfg: &MailConnectConfig,
    req: &MailPreviewRequest,
) -> Result<MailPreviewResult, MailError> {
    let mailbox = if req.mailbox.trim().is_empty() {
        "INBOX"
    } else {
        req.mailbox.trim()
    };
    let max_items = if req.max_items == 0 {
        50
    } else {
        req.max_items.min(MAX_PREVIEW_ITEMS)
    };
    let query = req
        .search_query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut client = ImapClient::connect_and_authenticate(cfg)?;
    let uidvalidity = client.examine(mailbox)?;

    let since_date = req.since_days.and_then(|days| {
        if days == 0 {
            None
        } else {
            Some(format_imap_since_date(days))
        }
    });

    let (mut matched_uids, need_local_filter) = client.search_uids(since_date.as_deref(), query)?;
    // Newest (highest UID) first.
    matched_uids.sort_unstable_by(|a, b| b.cmp(a));
    matched_uids.dedup();

    let result = if let (true, Some(q)) = (need_local_filter, query) {
        let filter = LocalQueryFilter::parse(q);
        let scan_uids: Vec<u32> = matched_uids
            .into_iter()
            .take(LOCAL_FILTER_SCAN_CAP)
            .collect();
        let fetched = client.fetch_preview_items(&scan_uids)?;
        let mut filtered: Vec<MailPreviewItem> = fetched
            .into_iter()
            .filter(|item| filter.matches(&item.subject, &item.from))
            .collect();
        filtered.sort_unstable_by_key(|a| std::cmp::Reverse(a.uid));
        let total_matched = filtered.len();
        filtered.truncate(max_items);
        MailPreviewResult {
            mailbox: mailbox.to_string(),
            uidvalidity,
            total_matched,
            items: filtered,
        }
    } else {
        let total_matched = matched_uids.len();
        let page_uids: Vec<u32> = matched_uids.into_iter().take(max_items).collect();
        let mut items = client.fetch_preview_items(&page_uids)?;
        items.sort_unstable_by_key(|a| std::cmp::Reverse(a.uid));
        MailPreviewResult {
            mailbox: mailbox.to_string(),
            uidvalidity,
            total_matched,
            items,
        }
    };

    client.logout();
    Ok(result)
}

/// Fetches verbatim raw `.eml` bytes for each requested UID using read-only `EXAMINE` + `BODY.PEEK[]`.
///
/// Messages exceeding `MAX_MAIL_BYTES` (8 MiB) are skipped with `Err((uid, MailError("mail_too_large")))`
/// before downloading their body.
#[allow(clippy::type_complexity)]
pub fn fetch_messages(
    cfg: &MailConnectConfig,
    mailbox: &str,
    uids: &[u32],
) -> Result<(u32, Vec<Result<FetchedMessage, (u32, MailError)>>), MailError> {
    let mailbox_name = if mailbox.trim().is_empty() {
        "INBOX"
    } else {
        mailbox.trim()
    };

    let mut client = ImapClient::connect_and_authenticate(cfg)?;
    let uidvalidity = client.examine(mailbox_name)?;
    if uids.is_empty() {
        client.logout();
        return Ok((uidvalidity, Vec::new()));
    }

    // Deduplicate UIDs for size pre-check while preserving caller order for results.
    let mut unique_uids = Vec::with_capacity(uids.len());
    let mut seen = HashSet::with_capacity(uids.len());
    for &uid in uids {
        if seen.insert(uid) {
            unique_uids.push(uid);
        }
    }

    let sizes = client.fetch_sizes(&unique_uids)?;
    let mut results = Vec::with_capacity(unique_uids.len());

    for uid in unique_uids {
        if let Some(&reported_size) = sizes.get(&uid) {
            if reported_size > MAX_MAIL_BYTES as u64 {
                results.push(Err((
                    uid,
                    MailError::new(
                        "mail_too_large",
                        format!(
                            "邮件 UID {uid} 大小为 {:.2} MiB，超过单封 8 MiB 安全上限，已跳过。",
                            reported_size as f64 / (1024.0 * 1024.0)
                        ),
                    ),
                )));
                continue;
            }
        }
        match client.fetch_single_raw_eml(uid) {
            Ok(msg) => results.push(Ok(msg)),
            Err(err) if err.code == "mail_too_large" => {
                let desync = client.stream_corrupted;
                results.push(Err((uid, err)));
                if desync {
                    // Server sent a literal beyond wire cap; cannot safely reuse stream.
                    return Ok((uidvalidity, results));
                }
            }
            Err(err) if err.code == "mail_protocol_error" && !client.stream_corrupted => {
                results.push(Err((uid, err)));
            }
            Err(err) => return Err(err),
        }
    }

    client.logout();
    Ok((uidvalidity, results))
}

// ============================================================================
// Transport Layer: Direct / HTTP CONNECT / SOCKS5 + Strict rustls TLS
// ============================================================================

enum ImapStream {
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
    PlainLoopback(TcpStream),
}

impl Read for ImapStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            ImapStream::Tls(s) => s.read(buf),
            ImapStream::PlainLoopback(s) => s.read(buf),
        }
    }
}

impl Write for ImapStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            ImapStream::Tls(s) => s.write(buf),
            ImapStream::PlainLoopback(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            ImapStream::Tls(s) => s.flush(),
            ImapStream::PlainLoopback(s) => s.flush(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ProxyScheme {
    Http,
    Socks5,
}

#[derive(Clone, PartialEq, Eq)]
struct ParsedProxy {
    scheme: ProxyScheme,
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
}

impl fmt::Debug for ParsedProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedProxy")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("has_auth", &self.username.is_some())
            .finish()
    }
}

fn tls_client_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    Arc::clone(CONFIG.get_or_init(|| {
        let root_store = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("rustls safe default protocol versions")
            .with_root_certificates(root_store)
            .with_no_client_auth();
        Arc::new(cfg)
    }))
}

fn resolve_proxy_config(proxy_url: Option<&str>) -> Result<Option<ParsedProxy>, MailError> {
    let raw = match proxy_url.map(str::trim) {
        None | Some("") => return Ok(None),
        Some(v) if v.eq_ignore_ascii_case("env") => {
            let from_env = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
                .iter()
                .find_map(|key| {
                    std::env::var(key)
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                });
            match from_env {
                Some(v) => v,
                None => return Ok(None),
            }
        }
        Some(v) => v.to_string(),
    };
    parse_proxy_url(&raw).map(Some)
}

fn parse_proxy_url(raw: &str) -> Result<ParsedProxy, MailError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some((s, r)) = trimmed.split_once("://") {
        let scheme = match s.to_ascii_lowercase().as_str() {
            "http" => ProxyScheme::Http,
            "socks5" | "socks5h" => ProxyScheme::Socks5,
            other => {
                return Err(MailError::new(
                    "mail_proxy_failed",
                    format!(
                        "不支持的代理协议「{other}://」，请使用 http:// 或 socks5://（例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7890）。"
                    ),
                ));
            }
        };
        (scheme, r)
    } else {
        return Err(MailError::new(
            "mail_proxy_failed",
            "代理地址缺少协议前缀，请使用 http://host:port 或 socks5://host:port 格式。",
        ));
    };

    // Strip any path segment after host:port.
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.bytes().any(|b| b == b'\r' || b == b'\n') {
        return Err(MailError::new(
            "mail_proxy_failed",
            "代理地址格式无效，请填写如 http://127.0.0.1:7890 的完整地址。",
        ));
    }

    let (creds_part, host_port) = match authority.rsplit_once('@') {
        Some((c, hp)) => (Some(c), hp),
        None => (None, authority),
    };

    let (username, password) = if let Some(c) = creds_part {
        match c.split_once(':') {
            Some((u, p)) => (Some(percent_decode_str(u)), Some(percent_decode_str(p))),
            None => (Some(percent_decode_str(c)), Some(String::new())),
        }
    } else {
        (None, None)
    };

    let default_port = match scheme {
        ProxyScheme::Http => 8080,
        ProxyScheme::Socks5 => 1080,
    };

    let (host, port) = parse_host_port(host_port, default_port).ok_or_else(|| {
        MailError::new(
            "mail_proxy_failed",
            "无法解析代理服务器的主机或端口，请检查格式（例如 http://127.0.0.1:7890）。",
        )
    })?;

    if host.is_empty() || port == 0 {
        return Err(MailError::new(
            "mail_proxy_failed",
            "代理主机或端口不能为空。",
        ));
    }

    Ok(ParsedProxy {
        scheme,
        host,
        port,
        username,
        password,
    })
}

fn parse_host_port(host_port: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(after_open) = host_port.strip_prefix('[') {
        let (ipv6, rest) = after_open.split_once(']')?;
        if ipv6.is_empty() {
            return None;
        }
        if rest.is_empty() {
            return Some((ipv6.to_string(), default_port));
        }
        let port_str = rest.strip_prefix(':')?;
        let port: u16 = port_str.parse().ok()?;
        return Some((ipv6.to_string(), port));
    }
    if let Some((h, p)) = host_port.rsplit_once(':') {
        if h.is_empty() || h.contains(':') {
            return None;
        }
        let port: u16 = p.parse().ok()?;
        Some((h.to_string(), port))
    } else if !host_port.is_empty() {
        Some((host_port.to_string(), default_port))
    } else {
        None
    }
}

fn percent_decode_str(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn redact_proxy_url_for_display(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        if let Some((_, host_part)) = rest.rsplit_once('@') {
            return format!("{scheme}://<redacted>@{host_part}");
        }
    }
    trimmed.to_string()
}

fn open_transport(cfg: &MailConnectConfig) -> Result<ImapStream, MailError> {
    let host = cfg.host.trim();
    if host.is_empty()
        || host
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b == b'\r' || b == b'\n')
    {
        return Err(MailError::new(
            "mail_protocol_error",
            "IMAP 服务器地址无效，请检查主机名。",
        ));
    }
    if cfg.port == 0 {
        return Err(MailError::new(
            "mail_protocol_error",
            "IMAP 端口号无效（标准加密端口为 993）。",
        ));
    }

    // Strict loopback-only plain TCP guard: NEVER allow plaintext IMAP to any remote host.
    if cfg.allow_insecure_loopback_plain && host != "127.0.0.1" {
        return Err(MailError::new(
            "mail_tls_failed",
            format!(
                "安全策略拒绝向非本地回环地址「{host}」建立明文 IMAP 连接，远程邮箱服务器必须使用 TLS 加密。"
            ),
        ));
    }

    let proxy = resolve_proxy_config(cfg.proxy_url.as_deref())?;
    let tcp = match proxy {
        None => connect_tcp_with_timeout(host, cfg.port, CONNECT_TIMEOUT, false, &cfg.provider)?,
        Some(p) => {
            let mut stream =
                connect_tcp_with_timeout(&p.host, p.port, CONNECT_TIMEOUT, true, &cfg.provider)?;
            configure_stream_timeouts(&stream, true)?;
            match p.scheme {
                ProxyScheme::Http => http_connect_handshake(&mut stream, &p, host, cfg.port)?,
                ProxyScheme::Socks5 => socks5_handshake(&mut stream, &p, host, cfg.port)?,
            }
            stream
        }
    };
    configure_stream_timeouts(&tcp, false)?;

    if cfg.allow_insecure_loopback_plain {
        // Double-checked above: host == "127.0.0.1"
        debug_assert_eq!(host, "127.0.0.1");
        return Ok(ImapStream::PlainLoopback(tcp));
    }

    let server_name = ServerName::try_from(host.to_string()).map_err(|_| {
        MailError::new(
            "mail_tls_failed",
            format!("无法为服务器「{host}」生成合法的 TLS SNI 主机名。"),
        )
    })?;
    let conn = ClientConnection::new(tls_client_config(), server_name)
        .map_err(|e| MailError::new("mail_tls_failed", format!("初始化 TLS 客户端失败：{e}")))?;
    let mut tls = StreamOwned::new(conn, tcp);
    while tls.conn.is_handshaking() {
        tls.conn
            .complete_io(&mut tls.sock)
            .map_err(|e| classify_tls_handshake_error(host, &cfg.provider, e))?;
    }
    Ok(ImapStream::Tls(Box::new(tls)))
}

fn configure_stream_timeouts(stream: &TcpStream, is_proxy: bool) -> Result<(), MailError> {
    let code = if is_proxy {
        "mail_proxy_failed"
    } else {
        "mail_protocol_error"
    };
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|e| MailError::new(code, format!("设置读取超时失败：{e}")))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|e| MailError::new(code, format!("设置写入超时失败：{e}")))?;
    let _ = stream.set_nodelay(true);
    Ok(())
}

fn connect_tcp_with_timeout(
    host: &str,
    port: u16,
    total_timeout: Duration,
    is_proxy: bool,
    provider: &str,
) -> Result<TcpStream, MailError> {
    let deadline = Instant::now() + total_timeout;
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| {
            if is_proxy {
                MailError::new(
                    "mail_proxy_failed",
                    format!("无法解析代理地址 {host}:{port}（{e}），请检查代理配置。"),
                )
            } else {
                MailError::new(
                    "mail_connect_timeout",
                    format!("无法解析邮箱服务器域名 {host}:{port}（{e}），请检查网络或代理设置。"),
                )
            }
        })?
        .collect();

    if addrs.is_empty() {
        return Err(MailError::new(
            if is_proxy {
                "mail_proxy_failed"
            } else {
                "mail_connect_timeout"
            },
            format!("服务器 {host}:{port} 未返回可用 IP 地址。"),
        ));
    }

    // Prefer IPv4 first on dual-stack hosts so blackholed IPv6 doesn't stall connections.
    let mut ordered = addrs;
    ordered.sort_by_key(|a| if a.is_ipv4() { 0u8 } else { 1u8 });

    let mut last_err: Option<io::Error> = None;
    let mut saw_timeout = false;
    let total_addrs = ordered.len();

    for (idx, addr) in ordered.into_iter().enumerate() {
        let now = Instant::now();
        if now >= deadline {
            saw_timeout = true;
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let left = (total_addrs - idx) as u32;
        let per_addr_budget = if left <= 1 {
            remaining
        } else {
            let slice = remaining / left;
            slice.max(Duration::from_secs(5)).min(remaining)
        };
        match TcpStream::connect_timeout(&addr, per_addr_budget) {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                if e.kind() == io::ErrorKind::TimedOut {
                    saw_timeout = true;
                }
                last_err = Some(e);
            }
        }
    }

    let detail = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "连接超时".to_string());
    if is_proxy {
        Err(MailError::new(
            "mail_proxy_failed",
            format!(
                "无法连接到代理服务器 {host}:{port}（{detail}），请确认本地代理已启动且端口正确。"
            ),
        ))
    } else if saw_timeout {
        Err(MailError::new(
            "mail_connect_timeout",
            timeout_hint_message(host, port, provider, &detail),
        ))
    } else {
        Err(MailError::new(
            "mail_connect_timeout",
            format!("无法连接到邮箱服务器 {host}:{port}（{detail}），请检查网络或代理设置。"),
        ))
    }
}

fn timeout_hint_message(host: &str, port: u16, provider: &str, detail: &str) -> String {
    if provider.eq_ignore_ascii_case("gmail") || host.to_ascii_lowercase().contains("gmail") {
        format!(
            "连接 {host}:{port} 超时（{detail}）。国内网络如未开启 TUN 模式，请在代理栏填写本地代理（如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7890）。"
        )
    } else {
        format!("连接 {host}:{port} 超时（{detail}），请检查网络连通性、防火墙或代理配置。")
    }
}

fn classify_tls_handshake_error(host: &str, provider: &str, err: io::Error) -> MailError {
    if matches!(
        err.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        return MailError::new(
            "mail_connect_timeout",
            timeout_hint_message(host, 993, provider, &err.to_string()),
        );
    }
    MailError::new(
        "mail_tls_failed",
        format!(
            "与 {host} 建立 TLS 安全连接失败（{err}）。请确认端口为 IMAPS 993，且未被不支持 TLS 透传的代理拦截。"
        ),
    )
}

fn http_connect_handshake(
    stream: &mut TcpStream,
    proxy: &ParsedProxy,
    target_host: &str,
    target_port: u16,
) -> Result<(), MailError> {
    let authority = format_authority(target_host, target_port);
    let mut req = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n"
    );
    if let Some(ref user) = proxy.username {
        let pass = proxy.password.as_deref().unwrap_or("");
        let token = B64_STD.encode(format!("{user}:{pass}").as_bytes());
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes()).map_err(|e| {
        MailError::new(
            "mail_proxy_failed",
            format!("向 HTTP 代理发送 CONNECT 请求失败：{e}"),
        )
    })?;
    stream
        .flush()
        .map_err(|e| MailError::new("mail_proxy_failed", format!("刷新 HTTP 代理请求失败：{e}")))?;

    // Read byte-by-byte until `\r\n\r\n` so zero post-handshake bytes are over-read.
    let mut resp = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).map_err(|e| {
            MailError::new("mail_proxy_failed", format!("读取 HTTP 代理响应失败：{e}"))
        })?;
        resp.push(byte[0]);
        if resp.len() > MAX_PROXY_HEADER_BYTES {
            return Err(MailError::new(
                "mail_proxy_failed",
                "HTTP 代理返回响应头过大，已终止连接。",
            ));
        }
        if resp.ends_with(b"\r\n\r\n") || resp.ends_with(b"\n\n") {
            break;
        }
    }

    let text = String::from_utf8_lossy(&resp);
    let status_line = text.lines().next().unwrap_or("").trim();
    let mut parts = status_line.split_whitespace();
    let http_ver = parts.next().unwrap_or("");
    let status_code = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);

    if !http_ver.starts_with("HTTP/1.") {
        return Err(MailError::new(
            "mail_proxy_failed",
            format!("HTTP 代理返回无法识别的状态行：{status_line}"),
        ));
    }
    if status_code == 200 {
        return Ok(());
    }
    if status_code == 407 {
        return Err(MailError::new(
            "mail_proxy_failed",
            "HTTP 代理认证失败（HTTP 407），请检查代理用户名和密码。",
        ));
    }
    Err(MailError::new(
        "mail_proxy_failed",
        format!("HTTP 代理拒绝建立到 {target_host}:{target_port} 的隧道（HTTP {status_code}）。"),
    ))
}

fn format_authority(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn socks5_handshake(
    stream: &mut TcpStream,
    proxy: &ParsedProxy,
    target_host: &str,
    target_port: u16,
) -> Result<(), MailError> {
    let has_auth = proxy.username.is_some();
    if has_auth {
        stream
            .write_all(&[0x05, 0x02, 0x00, 0x02])
            .map_err(|e| socks5_io_err("发送握手请求", e))?;
    } else {
        stream
            .write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| socks5_io_err("发送握手请求", e))?;
    }
    stream
        .flush()
        .map_err(|e| socks5_io_err("刷新握手请求", e))?;

    let mut method_resp = [0u8; 2];
    stream
        .read_exact(&mut method_resp)
        .map_err(|e| socks5_io_err("读取握手响应", e))?;
    if method_resp[0] != 0x05 {
        return Err(MailError::new(
            "mail_proxy_failed",
            "代理服务器返回的不是有效的 SOCKS5 协议版本。",
        ));
    }
    match method_resp[1] {
        0x00 => {}
        0x02 => {
            let user = proxy.username.as_deref().unwrap_or("");
            let pass = proxy.password.as_deref().unwrap_or("");
            if user.len() > 255 || pass.len() > 255 {
                return Err(MailError::new(
                    "mail_proxy_failed",
                    "SOCKS5 代理用户名或密码超过 255 字节上限。",
                ));
            }
            let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
            auth.push(0x01); // RFC 1929 subnegotiation version
            auth.push(user.len() as u8);
            auth.extend_from_slice(user.as_bytes());
            auth.push(pass.len() as u8);
            auth.extend_from_slice(pass.as_bytes());
            stream
                .write_all(&auth)
                .map_err(|e| socks5_io_err("发送认证信息", e))?;
            stream
                .flush()
                .map_err(|e| socks5_io_err("刷新认证信息", e))?;

            let mut auth_resp = [0u8; 2];
            stream
                .read_exact(&mut auth_resp)
                .map_err(|e| socks5_io_err("读取认证结果", e))?;
            if auth_resp[0] != 0x01 || auth_resp[1] != 0x00 {
                return Err(MailError::new(
                    "mail_proxy_failed",
                    "SOCKS5 代理用户名或密码认证失败。",
                ));
            }
        }
        0xFF => {
            return Err(MailError::new(
                "mail_proxy_failed",
                "SOCKS5 代理要求认证或不支持当前认证方式，请在代理地址中提供用户名和密码。",
            ));
        }
        other => {
            return Err(MailError::new(
                "mail_proxy_failed",
                format!("SOCKS5 代理选择了不支持的认证方式（0x{other:02X}）。"),
            ));
        }
    }

    // Build RFC 1928 CONNECT request with ATYP 0x03 for domain names (remote DNS resolution).
    let mut req = Vec::with_capacity(7 + target_host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]); // VER=5, CMD=CONNECT, RSV=0
    match target_host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            req.push(0x01);
            req.extend_from_slice(&v4.octets());
        }
        Ok(IpAddr::V6(v6)) => {
            req.push(0x04);
            req.extend_from_slice(&v6.octets());
        }
        Err(_) => {
            if target_host.len() > 255 {
                return Err(MailError::new(
                    "mail_proxy_failed",
                    "目标域名超过 SOCKS5 最大长度限制（255 字节）。",
                ));
            }
            req.push(0x03); // ATYP DOMAINNAME — resolves DNS on proxy side
            req.push(target_host.len() as u8);
            req.extend_from_slice(target_host.as_bytes());
        }
    }
    req.extend_from_slice(&target_port.to_be_bytes());

    stream
        .write_all(&req)
        .map_err(|e| socks5_io_err("发送连接请求", e))?;
    stream
        .flush()
        .map_err(|e| socks5_io_err("刷新连接请求", e))?;

    let mut hdr = [0u8; 4];
    stream
        .read_exact(&mut hdr)
        .map_err(|e| socks5_io_err("读取连接响应", e))?;
    if hdr[0] != 0x05 {
        return Err(MailError::new(
            "mail_proxy_failed",
            "SOCKS5 代理连接响应版本无效。",
        ));
    }
    if hdr[1] != 0x00 {
        let reason = match hdr[1] {
            0x01 => "代理服务器内部错误",
            0x02 => "代理规则拒绝连接",
            0x03 => "目标网络不可达",
            0x04 => "目标主机不可达",
            0x05 => "目标端口拒绝连接",
            0x06 => "连接 TTL 过期",
            0x07 => "代理不支持 CONNECT 命令",
            0x08 => "代理不支持该目标地址类型",
            _ => "未知代理错误",
        };
        return Err(MailError::new(
            "mail_proxy_failed",
            format!(
                "SOCKS5 代理无法连接到 {target_host}:{target_port}（{reason}，代码 0x{:02X}）。",
                hdr[1]
            ),
        ));
    }

    // Drain BND.ADDR and BND.PORT cleanly without over-reading.
    match hdr[3] {
        0x01 => {
            let mut rest = [0u8; 6];
            stream
                .read_exact(&mut rest)
                .map_err(|e| socks5_io_err("读取绑定 IPv4 地址", e))?;
        }
        0x03 => {
            let mut len_buf = [0u8; 1];
            stream
                .read_exact(&mut len_buf)
                .map_err(|e| socks5_io_err("读取绑定域名长度", e))?;
            let mut rest = vec![0u8; len_buf[0] as usize + 2];
            stream
                .read_exact(&mut rest)
                .map_err(|e| socks5_io_err("读取绑定域名", e))?;
        }
        0x04 => {
            let mut rest = [0u8; 18];
            stream
                .read_exact(&mut rest)
                .map_err(|e| socks5_io_err("读取绑定 IPv6 地址", e))?;
        }
        other => {
            return Err(MailError::new(
                "mail_proxy_failed",
                format!("SOCKS5 代理返回未知地址类型 0x{other:02X}。"),
            ));
        }
    }

    Ok(())
}

fn socks5_io_err(stage: &str, err: io::Error) -> MailError {
    MailError::new(
        "mail_proxy_failed",
        format!("SOCKS5 代理{stage}失败：{err}"),
    )
}

// ============================================================================
// IMAP4rev1 Read-Only Protocol Client
// ============================================================================

struct ImapClient {
    reader: BufReader<ImapStream>,
    tag_seq: u32,
    capabilities: Vec<String>,
    has_gmail_ext: bool,
    provider: String,
    host: String,
    stream_corrupted: bool,
}

#[derive(Debug)]
struct ImapLine {
    /// Text segments outside literals. Always `segments.len() == literals.len() + 1`.
    segments: Vec<String>,
    literals: Vec<Vec<u8>>,
}

impl ImapLine {
    fn first_text(&self) -> &str {
        self.segments.first().map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug)]
struct CommandResponse {
    status: String, // "OK", "NO", "BAD"
    status_line: String,
    untagged: Vec<ImapLine>,
}

enum CmdPart<'a> {
    Raw(&'a str),
    Literal(&'a [u8]),
}

impl ImapClient {
    fn connect_and_authenticate(cfg: &MailConnectConfig) -> Result<Self, MailError> {
        let username = cfg.username.trim();
        let secret = normalize_secret_for_provider(&cfg.provider, &cfg.secret);
        if username.is_empty() || secret.is_empty() {
            return Err(MailError::new(
                "mail_auth_failed",
                "邮箱账号或应用专用密码/授权码不能为空。",
            ));
        }

        let stream = open_transport(cfg)?;
        let mut client = Self {
            reader: BufReader::with_capacity(16 * 1024, stream),
            tag_seq: 0,
            capabilities: Vec::new(),
            has_gmail_ext: false,
            provider: cfg.provider.trim().to_ascii_lowercase(),
            host: cfg.host.trim().to_string(),
            stream_corrupted: false,
        };

        // 1. Read server greeting (`* OK ...` or `* PREAUTH ...`)
        let greeting = client.read_logical_line()?;
        let greet_text = greeting.first_text().trim();
        if greet_text.starts_with("* BYE") {
            return Err(MailError::new(
                "mail_protocol_error",
                "邮箱服务器主动关闭了连接，请稍后重试。",
            ));
        }
        if !greet_text.starts_with("* OK") && !greet_text.starts_with("* PREAUTH") {
            return Err(MailError::new(
                "mail_protocol_error",
                "收到非预期的 IMAP 服务器欢迎语，请确认主机地址与端口（993）正确。",
            ));
        }
        let mut pre_login_caps = extract_bracketed_capabilities(greet_text);
        if pre_login_caps.is_empty() {
            if let Ok(cap_resp) = client.send_raw_cmd("CAPABILITY") {
                pre_login_caps = extract_capabilities_from_response(&cap_resp);
            }
        }
        client.update_capabilities(pre_login_caps);

        // 2. Authenticate via RFC 3501 LOGIN with synchronizing literals (safe for any chars).
        let login_resp = client.send_parts_cmd(
            "LOGIN",
            &[
                CmdPart::Raw("LOGIN "),
                CmdPart::Literal(username.as_bytes()),
                CmdPart::Raw(" "),
                CmdPart::Literal(secret.as_bytes()),
            ],
        )?;
        if login_resp.status != "OK" {
            return Err(auth_failed_error(&client.provider, &client.host));
        }

        // 3. Refresh post-login capabilities (Gmail advertises X-GM-EXT-1 after authentication).
        let mut post_caps = extract_capabilities_from_response(&login_resp);
        if post_caps.is_empty() {
            let cap_resp = client.send_raw_cmd("CAPABILITY")?;
            if cap_resp.status == "OK" {
                post_caps = extract_capabilities_from_response(&cap_resp);
            }
        }
        if !post_caps.is_empty() {
            client.update_capabilities(post_caps);
        }

        // 4. Send RFC 2971 ID for NetEase 163/126/yeah.net compatibility (and any server advertising ID).
        let should_send_id = client.has_capability("ID")
            || client.provider == "163"
            || client.host.to_ascii_lowercase().ends_with(".163.com")
            || client.host.to_ascii_lowercase().ends_with(".126.com")
            || client.host.to_ascii_lowercase().ends_with(".yeah.net");
        if should_send_id {
            let _ = client.send_raw_cmd(
                "ID (\"name\" \"SubVault\" \"version\" \"0.1.0\" \"vendor\" \"SubVault\")",
            );
        }

        Ok(client)
    }

    fn update_capabilities(&mut self, caps: Vec<String>) {
        if caps.is_empty() {
            return;
        }
        let mut merged = self.capabilities.clone();
        for cap in caps {
            if !merged.iter().any(|c| c.eq_ignore_ascii_case(&cap)) {
                merged.push(cap);
            }
        }
        self.has_gmail_ext = merged.iter().any(|c| c.eq_ignore_ascii_case("X-GM-EXT-1"));
        self.capabilities = merged;
    }

    fn has_capability(&self, name: &str) -> bool {
        self.capabilities
            .iter()
            .any(|c| c.eq_ignore_ascii_case(name))
    }

    fn list_mailboxes(&mut self) -> Result<Vec<MailboxInfo>, MailError> {
        let resp = self.send_raw_cmd("LIST \"\" \"*\"")?;
        if resp.status != "OK" {
            return Err(MailError::new(
                "mail_protocol_error",
                "读取邮箱文件夹列表失败，请确认账号具备 IMAP 访问权限。",
            ));
        }

        let mut by_name: HashMap<String, MailboxInfo> = HashMap::new();
        for line in &resp.untagged {
            if let Some(info) = parse_list_response_line(line) {
                if info.name.is_empty() {
                    continue;
                }
                by_name
                    .entry(info.name.clone())
                    .and_modify(|existing| {
                        existing.selectable |= info.selectable;
                        existing.is_gmail_all |= info.is_gmail_all;
                    })
                    .or_insert(info);
            }
        }

        let mut list: Vec<MailboxInfo> = by_name.into_values().collect();
        list.sort_by(|a, b| {
            mailbox_sort_key(a)
                .cmp(&mailbox_sort_key(b))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(list)
    }

    fn examine(&mut self, mailbox: &str) -> Result<u32, MailError> {
        let encoded = encode_modified_utf7(mailbox);
        let cmd = format!("EXAMINE {}", quote_imap_string(&encoded));
        let resp = self.send_raw_cmd(&cmd)?;
        if resp.status != "OK" {
            return Err(MailError::new(
                "mail_mailbox_not_found",
                format!(
                    "无法以只读模式打开文件夹「{mailbox}」，请先点击「测试连接并读取文件夹」核对文件夹名称。"
                ),
            ));
        }

        let mut uidvalidity = 0u32;
        for line in &resp.untagged {
            if let Some(v) = extract_uidvalidity(line.first_text()) {
                uidvalidity = v;
            }
        }
        if uidvalidity == 0 {
            if let Some(v) = extract_uidvalidity(&resp.status_line) {
                uidvalidity = v;
            }
        }
        Ok(uidvalidity)
    }

    /// Runs `UID SEARCH` and returns `(matched_uids, need_local_filter)`.
    fn search_uids(
        &mut self,
        since_date: Option<&str>,
        query: Option<&str>,
    ) -> Result<(Vec<u32>, bool), MailError> {
        let Some(q) = query else {
            let cmd = match since_date {
                Some(d) => format!("UID SEARCH SINCE {d}"),
                None => "UID SEARCH ALL".to_string(),
            };
            let resp = self.send_raw_cmd(&cmd)?;
            if resp.status != "OK" {
                return Err(MailError::new(
                    "mail_protocol_error",
                    "检索邮箱邮件列表失败，服务器拒绝了 UID SEARCH 请求。",
                ));
            }
            return Ok((parse_search_uids(&resp.untagged), false));
        };

        // Gmail `X-GM-RAW` search (supports Chinese, English, OR, sender/subject/body natively).
        if self.has_gmail_ext {
            let mut prefix = String::from("UID SEARCH ");
            if !q.is_ascii() {
                prefix.push_str("CHARSET UTF-8 ");
            }
            if let Some(d) = since_date {
                prefix.push_str("SINCE ");
                prefix.push_str(d);
                prefix.push(' ');
            }
            prefix.push_str("X-GM-RAW ");

            let resp = self.send_parts_cmd(
                "UID SEARCH",
                &[CmdPart::Raw(&prefix), CmdPart::Literal(q.as_bytes())],
            )?;
            if resp.status == "OK" {
                return Ok((parse_search_uids(&resp.untagged), false));
            }
            // Fall through to universal date-bounded search + local Rust filter if server rejects X-GM-RAW.
        }

        // Pure single ASCII term without OR: try server-side `TEXT` search first, fallback cleanly.
        if is_simple_ascii_search_term(q) {
            let cmd = match since_date {
                Some(d) => format!("UID SEARCH SINCE {d} TEXT {}", quote_imap_string(q)),
                None => format!("UID SEARCH TEXT {}", quote_imap_string(q)),
            };
            if let Ok(resp) = self.send_raw_cmd(&cmd) {
                if resp.status == "OK" {
                    return Ok((parse_search_uids(&resp.untagged), false));
                }
            }
        }

        // Universal fallback (QQ/163/iCloud/Chinese/OR queries): fetch recent UIDs and filter locally.
        let cmd = match since_date {
            Some(d) => format!("UID SEARCH SINCE {d}"),
            None => "UID SEARCH ALL".to_string(),
        };
        let resp = self.send_raw_cmd(&cmd)?;
        if resp.status != "OK" {
            return Err(MailError::new(
                "mail_protocol_error",
                "检索邮箱邮件列表失败，服务器拒绝了 UID SEARCH 请求。",
            ));
        }
        Ok((parse_search_uids(&resp.untagged), true))
    }

    fn fetch_preview_items(&mut self, uids: &[u32]) -> Result<Vec<MailPreviewItem>, MailError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut items = Vec::with_capacity(uids.len());
        for chunk in uids.chunks(HEADER_FETCH_BATCH_SIZE) {
            let uid_set = join_uid_set(chunk);
            let cmd = format!(
                "UID FETCH {uid_set} (UID RFC822.SIZE INTERNALDATE BODYSTRUCTURE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE MESSAGE-ID)])"
            );
            let resp = self.send_raw_cmd(&cmd)?;
            if resp.status != "OK" {
                return Err(MailError::new(
                    "mail_protocol_error",
                    "读取邮件摘要头信息失败，请稍后重试。",
                ));
            }
            for line in &resp.untagged {
                if let Some(item) = parse_fetch_preview_line(line) {
                    items.push(item);
                }
            }
        }
        Ok(items)
    }

    fn fetch_sizes(&mut self, uids: &[u32]) -> Result<HashMap<u32, u64>, MailError> {
        let mut sizes = HashMap::with_capacity(uids.len());
        for chunk in uids.chunks(SIZE_FETCH_BATCH_SIZE) {
            let uid_set = join_uid_set(chunk);
            let cmd = format!("UID FETCH {uid_set} (UID RFC822.SIZE)");
            let resp = self.send_raw_cmd(&cmd)?;
            if resp.status != "OK" {
                continue;
            }
            for line in &resp.untagged {
                if let Some((uid, size)) = parse_fetch_size_line(line) {
                    sizes.insert(uid, size);
                }
            }
        }
        Ok(sizes)
    }

    fn fetch_single_raw_eml(&mut self, uid: u32) -> Result<FetchedMessage, MailError> {
        let cmd = format!("UID FETCH {uid} (UID RFC822.SIZE BODY.PEEK[])");
        let resp = self.send_raw_cmd(&cmd)?;
        if resp.status != "OK" {
            return Err(MailError::new(
                "mail_protocol_error",
                format!("拉取邮件 UID {uid} 失败（服务器返回 {}）。", resp.status),
            ));
        }

        for line in resp.untagged {
            if let Some((fetched_uid, reported_size, raw_eml)) = parse_fetch_body_line(line) {
                let effective_uid = if fetched_uid != 0 { fetched_uid } else { uid };
                if effective_uid != uid {
                    continue;
                }
                if raw_eml.len() > MAX_MAIL_BYTES {
                    return Err(MailError::new(
                        "mail_too_large",
                        format!(
                            "邮件 UID {uid} 实际大小为 {:.2} MiB，超过单封 8 MiB 安全上限，已跳过。",
                            raw_eml.len() as f64 / (1024.0 * 1024.0)
                        ),
                    ));
                }
                let size_bytes = reported_size.max(raw_eml.len() as u64);
                return Ok(FetchedMessage {
                    uid,
                    size_bytes,
                    raw_eml,
                });
            }
        }

        Err(MailError::new(
            "mail_protocol_error",
            format!("未从服务器收到邮件 UID {uid} 的正文内容（邮件可能已被移动或删除）。"),
        ))
    }

    fn logout(&mut self) {
        if !self.stream_corrupted {
            let _ = self.send_raw_cmd("LOGOUT");
        }
    }

    fn next_tag(&mut self) -> String {
        self.tag_seq = self.tag_seq.saturating_add(1);
        format!("A{:04}", self.tag_seq)
    }

    fn send_raw_cmd(&mut self, cmd: &str) -> Result<CommandResponse, MailError> {
        verify_readonly_command(cmd)?;
        let tag = self.next_tag();
        let wire = format!("{tag} {cmd}\r\n");
        self.write_all_bytes(wire.as_bytes())?;
        self.read_until_tagged(&tag, Vec::new())
    }

    fn send_parts_cmd(
        &mut self,
        verb_label: &str,
        parts: &[CmdPart<'_>],
    ) -> Result<CommandResponse, MailError> {
        verify_readonly_command(verb_label)?;
        let tag = self.next_tag();
        let mut untagged = Vec::new();
        self.write_all_bytes(format!("{tag} ").as_bytes())?;

        for part in parts {
            match part {
                CmdPart::Raw(s) => {
                    self.write_all_bytes(s.as_bytes())?;
                }
                CmdPart::Literal(bytes) => {
                    let marker = format!("{{{}}}\r\n", bytes.len());
                    self.write_all_bytes(marker.as_bytes())?;
                    self.flush_stream()?;

                    // Wait for server continuation (`+ ...`), buffering any untagged lines.
                    let mut got_continuation = false;
                    for _ in 0..MAX_IMAP_UNREAD_RESPONSES {
                        let line = self.read_logical_line()?;
                        let text = line.first_text();
                        if text.starts_with('+') {
                            got_continuation = true;
                            break;
                        }
                        if let Some(resp) = try_parse_tagged_completion(&tag, text, &mut untagged) {
                            return Ok(resp);
                        }
                        if untagged.len() < MAX_IMAP_UNREAD_RESPONSES {
                            untagged.push(line);
                        }
                    }
                    if !got_continuation {
                        self.stream_corrupted = true;
                        return Err(MailError::new(
                            "mail_protocol_error",
                            "IMAP 服务器未返回字面量续传响应（+），已超过安全响应行数上限。",
                        ));
                    }
                    self.write_all_bytes(bytes)?;
                }
            }
        }

        self.write_all_bytes(b"\r\n")?;
        self.flush_stream()?;
        self.read_until_tagged(&tag, untagged)
    }

    fn write_all_bytes(&mut self, data: &[u8]) -> Result<(), MailError> {
        self.reader
            .get_mut()
            .write_all(data)
            .map_err(|e| self.classify_io_error("发送 IMAP 命令", e))
    }

    fn flush_stream(&mut self) -> Result<(), MailError> {
        self.reader
            .get_mut()
            .flush()
            .map_err(|e| self.classify_io_error("刷新 IMAP 请求", e))
    }

    fn read_until_tagged(
        &mut self,
        tag: &str,
        mut untagged: Vec<ImapLine>,
    ) -> Result<CommandResponse, MailError> {
        for _ in 0..MAX_IMAP_UNREAD_RESPONSES {
            let line = self.read_logical_line()?;
            let text = line.first_text();
            if let Some(resp) = try_parse_tagged_completion(tag, text, &mut untagged) {
                return Ok(resp);
            }
            untagged.push(line);
        }
        Err(MailError::new(
            "mail_protocol_error",
            "IMAP 服务器返回响应行数过多，超出安全限制。",
        ))
    }

    fn read_logical_line(&mut self) -> Result<ImapLine, MailError> {
        let mut segments = Vec::new();
        let mut literals = Vec::new();
        let mut total_bytes = 0usize;

        loop {
            let raw_line = self.read_single_crlf_line()?;
            total_bytes = total_bytes.saturating_add(raw_line.len());
            if total_bytes > MAX_RESPONSE_BYTES {
                self.stream_corrupted = true;
                return Err(MailError::new(
                    "mail_too_large",
                    "单条 IMAP 响应数据超过 9 MiB 安全上限，已终止读取。",
                ));
            }

            let line_str = String::from_utf8_lossy(&raw_line).into_owned();
            let is_first = segments.is_empty();
            let literal_len = if is_first && is_status_text_line(&line_str) {
                None
            } else {
                parse_trailing_literal_len(&line_str)
            };

            if let Some((prefix_len, lit_len)) = literal_len {
                if total_bytes.saturating_add(lit_len) > MAX_RESPONSE_BYTES {
                    self.stream_corrupted = true;
                    return Err(MailError::new(
                        "mail_too_large",
                        format!(
                            "邮件内容大小（{:.2} MiB）超过单封 8 MiB 安全上限，已跳过。",
                            lit_len as f64 / (1024.0 * 1024.0)
                        ),
                    ));
                }
                total_bytes = total_bytes.saturating_add(lit_len);
                let mut lit_buf = vec![0u8; lit_len];
                self.reader
                    .read_exact(&mut lit_buf)
                    .map_err(|e| self.classify_io_error("读取邮件数据", e))?;
                segments.push(line_str[..prefix_len].to_string());
                literals.push(lit_buf);
                continue;
            }

            segments.push(line_str);
            return Ok(ImapLine { segments, literals });
        }
    }

    fn read_single_crlf_line(&mut self) -> Result<Vec<u8>, MailError> {
        let mut out = Vec::with_capacity(256);
        loop {
            let avail = match self.reader.fill_buf() {
                Ok(buf) => buf,
                Err(e) => return Err(self.classify_io_error("读取服务器响应", e)),
            };
            if avail.is_empty() {
                self.stream_corrupted = true;
                return Err(MailError::new(
                    "mail_protocol_error",
                    "邮箱服务器意外断开连接。",
                ));
            }
            if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
                let take = pos + 1;
                if out.len().saturating_add(take) > MAX_LINE_BYTES {
                    self.stream_corrupted = true;
                    return Err(MailError::new(
                        "mail_protocol_error",
                        "IMAP 响应单行长度超出安全上限。",
                    ));
                }
                out.extend_from_slice(&avail[..take]);
                self.reader.consume(take);
                break;
            }
            let len = avail.len();
            if out.len().saturating_add(len) > MAX_LINE_BYTES {
                self.stream_corrupted = true;
                return Err(MailError::new(
                    "mail_protocol_error",
                    "IMAP 响应单行长度超出安全上限。",
                ));
            }
            out.extend_from_slice(avail);
            self.reader.consume(len);
        }

        if out.ends_with(b"\n") {
            out.pop();
            if out.ends_with(b"\r") {
                out.pop();
            }
        }
        Ok(out)
    }

    fn classify_io_error(&mut self, op: &str, err: io::Error) -> MailError {
        self.stream_corrupted = true;
        if matches!(
            err.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            return MailError::new(
                "mail_connect_timeout",
                format!("{op}超时（{err}），请检查网络连通性或代理稳定性。"),
            );
        }
        MailError::new("mail_protocol_error", format!("{op}失败：{err}"))
    }
}

/// Hard protocol-level read-only command allowlist enforced on every outbound command.
fn verify_readonly_command(cmd: &str) -> Result<(), MailError> {
    let trimmed = cmd.trim_start();
    let upper = trimmed.to_ascii_uppercase();
    let allowed = upper == "CAPABILITY"
        || upper == "LOGOUT"
        || upper == "LOGIN"
        || upper.starts_with("ID ")
        || upper.starts_with("LIST ")
        || upper.starts_with("EXAMINE ")
        || upper == "UID SEARCH"
        || upper.starts_with("UID SEARCH ")
        || upper.starts_with("UID FETCH ");

    if !allowed {
        return Err(MailError::new(
            "mail_protocol_error",
            "安全策略拦截了非只读 IMAP 命令。",
        ));
    }

    // Extra invariant: any `UID FETCH` requesting `BODY[...]` MUST use `BODY.PEEK[...]`.
    if upper.starts_with("UID FETCH ") && upper.contains("BODY[") {
        return Err(MailError::new(
            "mail_protocol_error",
            "安全策略禁止使用会修改已读状态的 BODY[...] 命令，仅允许 BODY.PEEK[...]。",
        ));
    }

    Ok(())
}

fn is_status_text_line(line: &str) -> bool {
    if line.starts_with('+') {
        return true;
    }
    if let Some(rest) = line.strip_prefix("* ") {
        let verb = rest.split_whitespace().next().unwrap_or("");
        return verb.eq_ignore_ascii_case("OK")
            || verb.eq_ignore_ascii_case("NO")
            || verb.eq_ignore_ascii_case("BAD")
            || verb.eq_ignore_ascii_case("BYE")
            || verb.eq_ignore_ascii_case("PREAUTH");
    }
    // Tagged completion (`A0001 OK ...`, `A0001 NO ...`, `A0001 BAD ...`)
    if line.starts_with('A') {
        let mut parts = line.split_whitespace();
        let tag = parts.next().unwrap_or("");
        let status = parts.next().unwrap_or("");
        if tag.len() >= 2
            && tag[1..].bytes().all(|b| b.is_ascii_digit())
            && (status.eq_ignore_ascii_case("OK")
                || status.eq_ignore_ascii_case("NO")
                || status.eq_ignore_ascii_case("BAD"))
        {
            return true;
        }
    }
    false
}

fn parse_trailing_literal_len(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    if bytes.last() != Some(&b'}') {
        return None;
    }
    let open = line.rfind('{')?;
    let inner = &line[open + 1..line.len() - 1];
    // Handle both `{123}` and `{123+}`
    let digits = inner.strip_suffix('+').unwrap_or(inner);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len: usize = digits.parse().ok()?;
    Some((open, len))
}

fn try_parse_tagged_completion(
    tag: &str,
    line: &str,
    untagged: &mut Vec<ImapLine>,
) -> Option<CommandResponse> {
    let rest = line.strip_prefix(tag)?;
    let rest = rest.strip_prefix(' ')?;
    let status = rest
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if matches!(status.as_str(), "OK" | "NO" | "BAD") {
        Some(CommandResponse {
            status,
            status_line: line.to_string(),
            untagged: std::mem::take(untagged),
        })
    } else {
        None
    }
}

fn auth_failed_error(provider: &str, host: &str) -> MailError {
    let h = host.to_ascii_lowercase();
    let msg = if provider == "gmail" || h.contains("gmail") {
        "邮箱认证失败：Gmail 需先开启「两步验证」，并在 myaccount.google.com/apppasswords 生成 16 位「应用专用密码」（不能填 Google 登录密码），同时在 Gmail 设置中确认已启用 IMAP。"
    } else if provider == "qq" || h.contains("qq.com") {
        "邮箱认证失败：QQ 邮箱需在网页端「设置 → 账号 → POP3/IMAP」开启 IMAP 服务，并填写生成的 16 位授权码（非 QQ 登录密码）。"
    } else if provider == "163" || h.contains("163.com") || h.contains("126.com") {
        "邮箱认证失败：网易 163/126 邮箱需在网页端「设置 → POP3/SMTP/IMAP」开启 IMAP 服务，并填写客户端授权密码（非登录密码）。"
    } else if provider == "icloud" || h.contains("icloud") || h.contains("mail.me.com") {
        "邮箱认证失败：iCloud 邮箱需在 appleid.apple.com 生成「App 专用密码」（不能使用 Apple ID 登录密码）。"
    } else {
        "邮箱账号或授权码认证失败，请检查用户名、应用专用密码及邮箱服务商的 IMAP 开关。"
    };
    MailError::new("mail_auth_failed", msg)
}

fn quote_imap_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

fn join_uid_set(uids: &[u32]) -> String {
    let mut out = String::with_capacity(uids.len() * 6);
    for (idx, uid) in uids.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&uid.to_string());
    }
    out
}

// ============================================================================
// Modified UTF-7 (RFC 3501 §5.1.3)
// ============================================================================

/// Encodes a UTF-8 mailbox/label name into IMAP Modified UTF-7 (`RFC 3501 §5.1.3`).
pub(crate) fn encode_modified_utf7(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    let mut pending_utf16: Vec<u8> = Vec::new();

    let flush_utf16 = |pending: &mut Vec<u8>, dst: &mut String| {
        if pending.is_empty() {
            return;
        }
        dst.push('&');
        let b64 = B64_NO_PAD.encode(&*pending);
        for b in b64.bytes() {
            dst.push(if b == b'/' { ',' } else { b as char });
        }
        dst.push('-');
        pending.clear();
    };

    for ch in input.chars() {
        let cp = ch as u32;
        if (0x20..=0x7E).contains(&cp) {
            flush_utf16(&mut pending_utf16, &mut out);
            if ch == '&' {
                out.push_str("&-");
            } else {
                out.push(ch);
            }
        } else {
            let mut units = [0u16; 2];
            for unit in ch.encode_utf16(&mut units) {
                pending_utf16.extend_from_slice(&unit.to_be_bytes());
            }
        }
    }
    flush_utf16(&mut pending_utf16, &mut out);
    out
}

/// Decodes an IMAP Modified UTF-7 (`RFC 3501 §5.1.3`) mailbox/label name into UTF-8.
pub(crate) fn decode_modified_utf7(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'&' {
            let seg_start = i;
            while i < bytes.len() && bytes[i] != b'&' {
                i += 1;
            }
            out.push_str(&input[seg_start..i]);
            continue;
        }
        // `&-` represents a literal `&`.
        if i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            out.push('&');
            i += 2;
            continue;
        }
        let start = i + 1;
        let end = match bytes[start..].iter().position(|&b| b == b'-') {
            Some(rel) => start + rel,
            None => {
                // Malformed unterminated shift sequence: preserve verbatim.
                out.push('&');
                i += 1;
                continue;
            }
        };
        let encoded = &bytes[start..end];
        let mut std_b64 = Vec::with_capacity(encoded.len());
        let mut valid_chars = true;
        for &b in encoded {
            if b == b',' {
                std_b64.push(b'/');
            } else if b.is_ascii_alphanumeric() || b == b'+' {
                std_b64.push(b);
            } else {
                valid_chars = false;
                break;
            }
        }
        if valid_chars && !std_b64.is_empty() {
            if let Ok(decoded_bytes) = B64_NO_PAD.decode(&std_b64) {
                let mut units = Vec::with_capacity(decoded_bytes.len() / 2);
                let mut k = 0usize;
                while k + 1 < decoded_bytes.len() {
                    units.push(u16::from_be_bytes([decoded_bytes[k], decoded_bytes[k + 1]]));
                    k += 2;
                }
                for ch_res in char::decode_utf16(units) {
                    out.push(ch_res.unwrap_or('\u{FFFD}'));
                }
                i = end + 1;
                continue;
            }
        }
        // Fallback: preserve malformed segment verbatim.
        out.push_str(&input[i..=end]);
        i = end + 1;
    }

    out
}

// ============================================================================
// IMAP S-Expression & Response Parsers
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum SExpr {
    Atom(String),
    Quoted(String),
    Literal(Vec<u8>),
    List(Vec<SExpr>),
    Nil,
}

impl SExpr {
    fn as_str_lossy(&self) -> Option<String> {
        match self {
            SExpr::Atom(s) | SExpr::Quoted(s) => Some(s.clone()),
            SExpr::Literal(b) => Some(String::from_utf8_lossy(b).into_owned()),
            SExpr::Nil | SExpr::List(_) => None,
        }
    }

    fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            SExpr::Atom(s) | SExpr::Quoted(s) => Some(s.as_bytes()),
            SExpr::Literal(b) => Some(b.as_slice()),
            SExpr::Nil | SExpr::List(_) => None,
        }
    }

    fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            SExpr::Literal(b) => Some(b),
            SExpr::Quoted(s) | SExpr::Atom(s) => Some(s.into_bytes()),
            SExpr::Nil | SExpr::List(_) => None,
        }
    }
}

enum Token {
    LParen,
    RParen,
    Atom(String),
    Quoted(String),
    Literal(Vec<u8>),
}

fn tokenize_imap_line(line: &ImapLine, first_segment_offset: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    for (seg_idx, seg) in line.segments.iter().enumerate() {
        let slice = if seg_idx == 0 {
            seg.get(first_segment_offset..).unwrap_or("")
        } else {
            seg.as_str()
        };
        tokenize_text_segment(slice, &mut tokens);
        if let Some(lit) = line.literals.get(seg_idx) {
            tokens.push(Token::Literal(lit.clone()));
        }
    }
    tokens
}

fn tokenize_imap_line_owned(mut line: ImapLine, first_segment_offset: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    let seg_count = line.segments.len();
    for seg_idx in 0..seg_count {
        let slice = if seg_idx == 0 {
            line.segments[0].get(first_segment_offset..).unwrap_or("")
        } else {
            line.segments[seg_idx].as_str()
        };
        tokenize_text_segment(slice, &mut tokens);
        if seg_idx < line.literals.len() {
            let lit = std::mem::take(&mut line.literals[seg_idx]);
            tokens.push(Token::Literal(lit));
        }
    }
    tokens
}

fn tokenize_text_segment(s: &str, out: &mut Vec<Token>) {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'(' {
            out.push(Token::LParen);
            i += 1;
            continue;
        }
        if b == b')' {
            out.push(Token::RParen);
            i += 1;
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut raw = Vec::new();
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    raw.push(bytes[i + 1]);
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                raw.push(bytes[i]);
                i += 1;
            }
            out.push(Token::Quoted(String::from_utf8_lossy(&raw).into_owned()));
            continue;
        }

        // Atom (with bracketed section awareness for `BODY[HEADER.FIELDS (...)]<0>`).
        let start = i;
        let mut bracket_depth = 0usize;
        let mut in_quotes = false;
        while i < bytes.len() {
            let ch = bytes[i];
            if in_quotes {
                if ch == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if ch == b'"' {
                    in_quotes = false;
                }
                i += 1;
                continue;
            }
            if bracket_depth > 0 {
                if ch == b'"' {
                    in_quotes = true;
                } else if ch == b'[' {
                    bracket_depth += 1;
                } else if ch == b']' {
                    bracket_depth -= 1;
                }
                i += 1;
                continue;
            }
            if ch == b'[' {
                bracket_depth += 1;
                i += 1;
                continue;
            }
            if ch.is_ascii_whitespace() || ch == b'(' || ch == b')' {
                break;
            }
            i += 1;
        }
        if i > start {
            out.push(Token::Atom(s[start..i].to_string()));
        }
    }
}

fn parse_sexprs(tokens: Vec<Token>) -> Vec<SExpr> {
    let mut iter = tokens.into_iter().peekable();
    parse_sexpr_sequence(&mut iter, false, 0)
}

fn parse_sexpr_sequence(
    iter: &mut std::iter::Peekable<std::vec::IntoIter<Token>>,
    stop_on_rparen: bool,
    depth: usize,
) -> Vec<SExpr> {
    let mut out = Vec::new();
    while let Some(tok) = iter.next() {
        match tok {
            Token::RParen => {
                if stop_on_rparen {
                    break;
                }
            }
            Token::LParen => {
                if depth < MAX_BODYSTRUCTURE_DEPTH + 4 {
                    let children = parse_sexpr_sequence(iter, true, depth + 1);
                    out.push(SExpr::List(children));
                } else {
                    // Drain overly nested parentheses safely.
                    let mut nested = 1usize;
                    for t in iter.by_ref() {
                        match t {
                            Token::LParen => nested += 1,
                            Token::RParen => {
                                nested -= 1;
                                if nested == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Token::Atom(a) => {
                if a.eq_ignore_ascii_case("NIL") {
                    out.push(SExpr::Nil);
                } else {
                    out.push(SExpr::Atom(a));
                }
            }
            Token::Quoted(q) => out.push(SExpr::Quoted(q)),
            Token::Literal(b) => out.push(SExpr::Literal(b)),
        }
    }
    out
}

fn extract_bracketed_capabilities(line: &str) -> Vec<String> {
    let upper = line.to_ascii_uppercase();
    let Some(start) = upper.find("[CAPABILITY ") else {
        return Vec::new();
    };
    let rest = &line[start + "[CAPABILITY ".len()..];
    let Some(end) = rest.find(']') else {
        return Vec::new();
    };
    rest[..end]
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

fn extract_capabilities_from_response(resp: &CommandResponse) -> Vec<String> {
    let mut caps = Vec::new();
    for line in &resp.untagged {
        let text = line.first_text().trim();
        let upper = text.to_ascii_uppercase();
        if let Some(idx) = upper.find("* CAPABILITY ") {
            for token in text[idx + "* CAPABILITY ".len()..].split_whitespace() {
                caps.push(token.to_string());
            }
        } else {
            caps.extend(extract_bracketed_capabilities(text));
        }
    }
    caps.extend(extract_bracketed_capabilities(&resp.status_line));
    caps
}

fn extract_uidvalidity(line: &str) -> Option<u32> {
    let upper = line.to_ascii_uppercase();
    let pos = upper.find("[UIDVALIDITY ")?;
    let rest = &line[pos + "[UIDVALIDITY ".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

fn parse_list_response_line(line: &ImapLine) -> Option<MailboxInfo> {
    let first = line.first_text();
    let trimmed_start = first.len() - first.trim_start().len();
    let rest = &first[trimmed_start..];
    if rest.len() < 7 {
        return None;
    }
    let prefix = rest.get(..7)?;
    if !prefix.eq_ignore_ascii_case("* LIST ") {
        return None;
    }
    let tokens = tokenize_imap_line(line, trimmed_start + 7);
    let exprs = parse_sexprs(tokens);
    if exprs.len() < 3 {
        return None;
    }

    let mut selectable = true;
    let mut has_all_flag = false;
    if let SExpr::List(flags) = &exprs[0] {
        for flag in flags {
            if let Some(f) = flag.as_str_lossy() {
                if f.eq_ignore_ascii_case("\\Noselect") {
                    selectable = false;
                }
                if f.eq_ignore_ascii_case("\\All") {
                    has_all_flag = true;
                }
            }
        }
    }

    let raw_name = exprs[2].as_str_lossy()?;
    let decoded_name = decode_modified_utf7(&raw_name);
    let is_gmail_all = has_all_flag
        || decoded_name.eq_ignore_ascii_case("[Gmail]/All Mail")
        || decoded_name.eq_ignore_ascii_case("[Google Mail]/All Mail");

    Some(MailboxInfo {
        name: decoded_name,
        selectable,
        is_gmail_all,
    })
}

fn mailbox_sort_key(info: &MailboxInfo) -> u8 {
    if info.name.eq_ignore_ascii_case("INBOX") {
        0
    } else if info.is_gmail_all {
        1
    } else if !info.selectable {
        4
    } else if info.name.starts_with("[Gmail]/") || info.name.starts_with("[Google Mail]/") {
        3
    } else {
        2
    }
}

fn parse_search_uids(untagged: &[ImapLine]) -> Vec<u32> {
    let mut uids = Vec::new();
    for line in untagged {
        let text = line.first_text().trim();
        let Some(after_star) = text.strip_prefix('*') else {
            continue;
        };
        let rest = after_star.trim_start();
        if rest
            .get(..6)
            .is_some_and(|kw| kw.eq_ignore_ascii_case("SEARCH"))
        {
            let after_kw = &rest[6..];
            if !after_kw.is_empty() && !after_kw.starts_with(' ') {
                continue;
            }
            for tok in after_kw.split_whitespace() {
                if let Ok(uid) = tok.parse::<u32>() {
                    if uid > 0 {
                        uids.push(uid);
                    }
                }
            }
        }
    }
    uids
}

fn find_fetch_list_offset(first_line: &str) -> Option<usize> {
    // Matches `* <seqnum> FETCH (`
    let trimmed_offset = first_line.len() - first_line.trim_start().len();
    let rest = &first_line[trimmed_offset..];
    let after_star = rest.strip_prefix('*')?.trim_start();
    let after_num = after_star.trim_start_matches(|c: char| c.is_ascii_digit());
    if after_num.len() == after_star.len() {
        return None;
    }
    let after_ws = after_num.trim_start();
    if !after_ws
        .get(..5)
        .is_some_and(|kw| kw.eq_ignore_ascii_case("FETCH"))
    {
        return None;
    }
    let after_fetch = &after_ws[5..];
    let paren_rel = after_fetch.find('(')?;
    let prefix_consumed = first_line.len() - after_fetch.len() + paren_rel;
    Some(prefix_consumed)
}

fn parse_fetch_size_line(line: &ImapLine) -> Option<(u32, u64)> {
    let offset = find_fetch_list_offset(line.first_text())?;
    let tokens = tokenize_imap_line(line, offset);
    let exprs = parse_sexprs(tokens);
    let SExpr::List(attrs) = exprs.first()? else {
        return None;
    };

    let mut uid = None;
    let mut size = None;
    let mut i = 0;
    while i + 1 < attrs.len() {
        if let Some(key) = attrs[i].as_str_lossy() {
            let upper = key.to_ascii_uppercase();
            if upper == "UID" {
                uid = attrs[i + 1].as_str_lossy().and_then(|s| s.parse().ok());
            } else if upper == "RFC822.SIZE" {
                size = attrs[i + 1].as_str_lossy().and_then(|s| s.parse().ok());
            }
        }
        i += 2;
    }
    Some((uid?, size?))
}

fn parse_fetch_preview_line(line: &ImapLine) -> Option<MailPreviewItem> {
    let offset = find_fetch_list_offset(line.first_text())?;
    let tokens = tokenize_imap_line(line, offset);
    let exprs = parse_sexprs(tokens);
    let SExpr::List(attrs) = exprs.first()? else {
        return None;
    };

    let mut uid: Option<u32> = None;
    let mut size_bytes: u64 = 0;
    let mut internal_date = String::new();
    let mut has_pdf_attachment = false;
    let mut header_bytes: Option<&[u8]> = None;

    let mut i = 0;
    while i + 1 < attrs.len() {
        if let Some(key) = attrs[i].as_str_lossy() {
            let upper = key.to_ascii_uppercase();
            if upper == "UID" {
                uid = attrs[i + 1].as_str_lossy().and_then(|s| s.parse().ok());
            } else if upper == "RFC822.SIZE" {
                size_bytes = attrs[i + 1]
                    .as_str_lossy()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            } else if upper == "INTERNALDATE" {
                internal_date = attrs[i + 1].as_str_lossy().unwrap_or_default();
            } else if upper == "BODYSTRUCTURE" || upper == "BODY" {
                has_pdf_attachment = bodystructure_has_pdf(&attrs[i + 1], 0);
            } else if upper.starts_with("BODY[HEADER") {
                header_bytes = attrs[i + 1].as_bytes();
            }
        }
        i += 2;
    }

    let uid = uid?;
    let headers = parse_simple_headers(header_bytes.unwrap_or(&[]));
    let from = headers
        .get("from")
        .map(|s| decode_rfc2047(s))
        .unwrap_or_default();
    let subject = headers
        .get("subject")
        .map(|s| decode_rfc2047(s))
        .unwrap_or_default();
    let message_id = headers
        .get("message-id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let date_iso = headers
        .get("date")
        .and_then(|d| parse_date_to_iso(d))
        .or_else(|| parse_date_to_iso(&internal_date));

    Some(MailPreviewItem {
        uid,
        size_bytes,
        internal_date,
        date_iso,
        from,
        subject,
        message_id,
        has_pdf_attachment,
    })
}

fn parse_fetch_body_line(line: ImapLine) -> Option<(u32, u64, Vec<u8>)> {
    let offset = find_fetch_list_offset(line.first_text())?;
    let tokens = tokenize_imap_line_owned(line, offset);
    let mut exprs = parse_sexprs(tokens);
    let SExpr::List(attrs) = exprs.drain(..).next()? else {
        return None;
    };

    let mut uid: u32 = 0;
    let mut size_bytes: u64 = 0;
    let mut raw_eml: Option<Vec<u8>> = None;

    let mut iter = attrs.into_iter();
    while let (Some(k), Some(v)) = (iter.next(), iter.next()) {
        if let Some(key) = k.as_str_lossy() {
            let upper = key.to_ascii_uppercase();
            if upper == "UID" {
                if let Some(u) = v.as_str_lossy().and_then(|s| s.parse().ok()) {
                    uid = u;
                }
            } else if upper == "RFC822.SIZE" {
                if let Some(sz) = v.as_str_lossy().and_then(|s| s.parse().ok()) {
                    size_bytes = sz;
                }
            } else if upper == "BODY[]" || upper.starts_with("BODY[]<") {
                raw_eml = v.into_bytes();
            }
        }
    }

    let bytes = raw_eml?;
    Some((uid, size_bytes, bytes))
}

fn bodystructure_has_pdf(expr: &SExpr, depth: usize) -> bool {
    if depth >= MAX_BODYSTRUCTURE_DEPTH {
        return false;
    }
    let SExpr::List(items) = expr else {
        return false;
    };
    if items.len() >= 2 {
        if let (Some(t), Some(sub)) = (items[0].as_str_lossy(), items[1].as_str_lossy()) {
            if t.eq_ignore_ascii_case("APPLICATION") && sub.eq_ignore_ascii_case("PDF") {
                return true;
            }
        }
    }

    // Check parameter lists like `("NAME" "invoice.pdf")` or `("FILENAME*" "UTF-8''%E5%8F%91%E7%A5%A8.pdf")`.
    let mut i = 0usize;
    while i + 1 < items.len() {
        if let (Some(k), Some(v)) = (items[i].as_str_lossy(), items[i + 1].as_str_lossy()) {
            let kl = k.to_ascii_lowercase();
            if kl == "name"
                || kl == "filename"
                || kl.starts_with("name*")
                || kl.starts_with("filename*")
            {
                let decoded = if kl.contains('*') {
                    // RFC 2231: `charset'lang'percent-encoded`
                    let payload = v
                        .split_once('\'')
                        .and_then(|(_, rest)| rest.split_once('\'').map(|(_, p)| p))
                        .unwrap_or(&v);
                    percent_decode_str(payload)
                } else {
                    decode_rfc2047(&v)
                };
                if decoded.trim().to_ascii_lowercase().ends_with(".pdf") {
                    return true;
                }
            }
        }
        i += 1;
    }

    for child in items {
        if matches!(child, SExpr::List(_)) && bodystructure_has_pdf(child, depth + 1) {
            return true;
        }
    }
    false
}

fn parse_simple_headers(raw: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(raw);
    let mut ordered: Vec<(String, String)> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, val)) = ordered.last_mut() {
                if val.len() < 4096 {
                    val.push(' ');
                    val.push_str(line.trim());
                }
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            if !key.is_empty() && key.len() <= 64 {
                ordered.push((key, v.trim().to_string()));
            }
        }
    }
    let mut map = HashMap::new();
    for (k, v) in ordered {
        map.entry(k).or_insert(v);
    }
    map
}

// ============================================================================
// Local Bilingual Query Filter & Date Helpers
// ============================================================================

struct LocalQueryFilter {
    /// OR-separated clauses; each clause is an AND list of lowercased substrings.
    or_clauses: Vec<Vec<String>>,
}

impl LocalQueryFilter {
    fn parse(query: &str) -> Self {
        let mut or_clauses = Vec::new();
        let mut current_terms = Vec::new();

        for raw_tok in split_query_tokens(query) {
            if raw_tok.eq_ignore_ascii_case("OR") || raw_tok == "|" || raw_tok == "｜" {
                if !current_terms.is_empty() {
                    or_clauses.push(std::mem::take(&mut current_terms));
                }
                continue;
            }
            let cleaned = raw_tok.trim_matches('"').trim_matches('\'').trim();
            if !cleaned.is_empty() {
                current_terms.push(cleaned.to_lowercase());
            }
        }
        if !current_terms.is_empty() {
            or_clauses.push(current_terms);
        }

        Self { or_clauses }
    }

    fn matches(&self, subject: &str, from: &str) -> bool {
        if self.or_clauses.is_empty() {
            return true;
        }
        let haystack = format!("{}\n{}", subject.to_lowercase(), from.to_lowercase());
        self.or_clauses.iter().any(|and_terms| {
            and_terms
                .iter()
                .all(|term| haystack.contains(term.as_str()))
        })
    }
}

fn split_query_tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in query.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is_simple_ascii_search_term(q: &str) -> bool {
    let trimmed = q.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return false;
    }
    if trimmed.contains('"') || trimmed.contains('\\') || trimmed.contains('|') {
        return false;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() != 1 {
        return false;
    }
    !tokens[0].eq_ignore_ascii_case("OR")
}

fn format_imap_since_date(since_days: u32) -> String {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let target_secs = now_secs.saturating_sub(u64::from(since_days).saturating_mul(86_400));
    let days = (target_secs / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    format!("{day:02}-{}-{year:04}", month_abbr(month))
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

fn month_abbr(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Jan",
    }
}

fn parse_month_abbr(s: &str) -> Option<u32> {
    let prefix = s.get(..3)?;
    match prefix.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_date_to_iso(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. IMAP INTERNALDATE style: `15-Oct-2026 10:23:14 +0800` or ` 5-Oct-2026 ...`
    if let Some(first_tok) = trimmed.split_whitespace().next() {
        let mut dash_parts = first_tok.split('-');
        if let (Some(d), Some(m), Some(y), None) = (
            dash_parts.next(),
            dash_parts.next(),
            dash_parts.next(),
            dash_parts.next(),
        ) {
            if let (Ok(day), Some(month), Ok(year)) =
                (d.parse::<u32>(), parse_month_abbr(m), y.parse::<u32>())
            {
                if let Some(iso) = format_validated_iso_date(year, month, day) {
                    return Some(iso);
                }
            }
        }
    }

    // 2. RFC 5322 Date header: `Thu, 15 Oct 2026 10:23:14 +0800` or `5 Oct 2026 ...`
    let after_comma = trimmed
        .split_once(',')
        .map_or(trimmed, |(_, rest)| rest.trim_start());
    let mut parts = after_comma.split_whitespace();
    let day = parts.next()?.parse::<u32>().ok()?;
    let month = parse_month_abbr(parts.next()?)?;
    let raw_year = parts.next()?.parse::<u32>().ok()?;
    let year = if raw_year < 100 {
        if raw_year >= 70 {
            1900 + raw_year
        } else {
            2000 + raw_year
        }
    } else {
        raw_year
    };
    format_validated_iso_date(year, month, day)
}

fn format_validated_iso_date(year: u32, month: u32, day: u32) -> Option<String> {
    if (1970..=2100).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day) {
        Some(format!("{year:04}-{month:02}-{day:02}"))
    } else {
        None
    }
}

// ============================================================================
// Comprehensive Unit Tests (Loopback Mock IMAP + HTTP CONNECT + SOCKS5 Proxies)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    #[derive(Clone)]
    struct MockMessage {
        uid: u32,
        internal_date: String,
        bodystructure: String,
        header_fields: Vec<u8>,
        raw_eml: Vec<u8>,
        reported_size: Option<u64>,
    }

    #[derive(Clone)]
    struct MockImapConfig {
        capabilities: Vec<String>,
        mailboxes: Vec<(String, String)>, // (flags, encoded_name)
        uidvalidity: u32,
        messages: Vec<MockMessage>,
        expected_user: String,
        expected_pass: String,
        gmail_raw_match_uids: Option<Vec<u32>>,
    }

    struct MockImapHandle {
        port: u16,
        commands: Arc<Mutex<Vec<String>>>,
        join: Option<thread::JoinHandle<()>>,
    }

    impl MockImapHandle {
        fn recorded_commands(&self) -> Vec<String> {
            self.commands.lock().unwrap().clone()
        }
    }

    impl Drop for MockImapHandle {
        fn drop(&mut self) {
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    fn spawn_mock_imap(cfg: MockImapConfig) -> MockImapHandle {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let commands = Arc::new(Mutex::new(Vec::new()));
        let cmds_clone = Arc::clone(&commands);

        let join = thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            handle_mock_imap_session(stream, cfg, cmds_clone);
        });

        MockImapHandle {
            port,
            commands,
            join: Some(join),
        }
    }

    fn read_mock_line(reader: &mut BufReader<TcpStream>) -> Option<String> {
        let mut s = String::new();
        let n = reader.read_line(&mut s).ok()?;
        if n == 0 {
            return None;
        }
        Some(s.trim_end_matches(['\r', '\n']).to_string())
    }

    fn handle_mock_imap_session(
        stream: TcpStream,
        cfg: MockImapConfig,
        commands: Arc<Mutex<Vec<String>>>,
    ) {
        let mut reader = BufReader::new(stream);
        let _ = reader
            .get_mut()
            .write_all(b"* OK [CAPABILITY IMAP4rev1 ID] Mock SubVault IMAP ready\r\n");
        let _ = reader.get_mut().flush();

        while let Some(line) = read_mock_line(&mut reader) {
            let mut parts = line.splitn(2, ' ');
            let tag = parts.next().unwrap_or("").to_string();
            let rest = parts.next().unwrap_or("").to_string();
            let upper = rest.to_ascii_uppercase();

            // Record the raw command line (excluding secret bytes).
            if upper.starts_with("LOGIN ") {
                commands
                    .lock()
                    .unwrap()
                    .push("LOGIN <literals>".to_string());
                // Read user literal
                let user_len: usize = rest
                    .trim_end_matches('}')
                    .rsplit_once('{')
                    .and_then(|(_, n)| n.parse().ok())
                    .unwrap_or(0);
                let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
                let _ = reader.get_mut().flush();
                let mut user_buf = vec![0u8; user_len];
                if reader.read_exact(&mut user_buf).is_err() {
                    break;
                }
                let pass_line = match read_mock_line(&mut reader) {
                    Some(l) => l,
                    None => break,
                };
                let pass_len: usize = pass_line
                    .trim_end_matches('}')
                    .rsplit_once('{')
                    .and_then(|(_, n)| n.parse().ok())
                    .unwrap_or(0);
                let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
                let _ = reader.get_mut().flush();
                let mut pass_buf = vec![0u8; pass_len];
                if reader.read_exact(&mut pass_buf).is_err() {
                    break;
                }
                let _ = read_mock_line(&mut reader); // trailing CRLF

                let user_s = String::from_utf8_lossy(&user_buf);
                let pass_s = String::from_utf8_lossy(&pass_buf);
                if user_s == cfg.expected_user && pass_s == cfg.expected_pass {
                    let cap_str = cfg.capabilities.join(" ");
                    let _ = reader.get_mut().write_all(
                        format!("{tag} OK [CAPABILITY {cap_str}] Authenticated\r\n").as_bytes(),
                    );
                } else {
                    let _ = reader.get_mut().write_all(
                        format!("{tag} NO [AUTHENTICATIONFAILED] Bad creds\r\n").as_bytes(),
                    );
                }
                let _ = reader.get_mut().flush();
                continue;
            }

            if upper.starts_with("UID SEARCH ") && rest.ends_with('}') {
                let lit_len: usize = rest
                    .trim_end_matches('}')
                    .rsplit_once('{')
                    .and_then(|(_, n)| n.parse().ok())
                    .unwrap_or(0);
                let _ = reader.get_mut().write_all(b"+ go ahead\r\n");
                let _ = reader.get_mut().flush();
                let mut q_buf = vec![0u8; lit_len];
                if reader.read_exact(&mut q_buf).is_err() {
                    break;
                }
                let _ = read_mock_line(&mut reader);
                let q_str = String::from_utf8_lossy(&q_buf);
                commands.lock().unwrap().push(format!("{rest} => {q_str}"));
                let uids = cfg
                    .gmail_raw_match_uids
                    .clone()
                    .unwrap_or_else(|| cfg.messages.iter().map(|m| m.uid).collect());
                let uid_list: Vec<String> = uids.iter().map(ToString::to_string).collect();
                let _ = reader.get_mut().write_all(
                    format!(
                        "* SEARCH {}\r\n{tag} OK SEARCH completed\r\n",
                        uid_list.join(" ")
                    )
                    .as_bytes(),
                );
                let _ = reader.get_mut().flush();
                continue;
            }

            commands.lock().unwrap().push(rest.clone());

            if upper == "CAPABILITY" {
                let cap_str = cfg.capabilities.join(" ");
                let _ = reader.get_mut().write_all(
                    format!("* CAPABILITY {cap_str}\r\n{tag} OK CAPABILITY completed\r\n")
                        .as_bytes(),
                );
            } else if upper.starts_with("ID ") {
                let _ = reader
                    .get_mut()
                    .write_all(format!("* ID NIL\r\n{tag} OK ID completed\r\n").as_bytes());
            } else if upper.starts_with("LIST ") {
                for (flags, name) in &cfg.mailboxes {
                    let _ = reader
                        .get_mut()
                        .write_all(format!("* LIST ({flags}) \"/\" \"{name}\"\r\n").as_bytes());
                }
                let _ = reader
                    .get_mut()
                    .write_all(format!("{tag} OK LIST completed\r\n").as_bytes());
            } else if upper.starts_with("EXAMINE ") {
                let target = rest["EXAMINE ".len()..].trim().trim_matches('"');
                let exists = cfg
                    .mailboxes
                    .iter()
                    .any(|(_, name)| name.eq_ignore_ascii_case(target));
                if exists {
                    let _ = reader.get_mut().write_all(
                        format!(
                            "* {} EXISTS\r\n* OK [UIDVALIDITY {}] UIDs valid\r\n{tag} OK [READ-ONLY] EXAMINE completed\r\n",
                            cfg.messages.len(),
                            cfg.uidvalidity
                        )
                        .as_bytes(),
                    );
                } else {
                    let _ = reader
                        .get_mut()
                        .write_all(format!("{tag} NO Mailbox does not exist\r\n").as_bytes());
                }
            } else if upper.starts_with("UID SEARCH ") {
                let uid_list: Vec<String> =
                    cfg.messages.iter().map(|m| m.uid.to_string()).collect();
                let _ = reader.get_mut().write_all(
                    format!(
                        "* SEARCH {}\r\n{tag} OK SEARCH completed\r\n",
                        uid_list.join(" ")
                    )
                    .as_bytes(),
                );
            } else if upper.starts_with("UID FETCH ") {
                let after = &rest["UID FETCH ".len()..];
                let (uid_set_str, items_str) = after.split_once(' ').unwrap_or(("", ""));
                let wanted: HashSet<u32> = uid_set_str
                    .split(',')
                    .filter_map(|s| s.parse::<u32>().ok())
                    .collect();
                let items_upper = items_str.to_ascii_uppercase();
                for (idx, msg) in cfg.messages.iter().enumerate() {
                    if !wanted.contains(&msg.uid) {
                        continue;
                    }
                    let seq = idx + 1;
                    let sz = msg.reported_size.unwrap_or(msg.raw_eml.len() as u64);
                    if items_upper.contains("BODY.PEEK[]") {
                        let _ = reader.get_mut().write_all(
                            format!(
                                "* {seq} FETCH (UID {} RFC822.SIZE {sz} BODY[] {{{}}}\r\n",
                                msg.uid,
                                msg.raw_eml.len()
                            )
                            .as_bytes(),
                        );
                        let _ = reader.get_mut().write_all(&msg.raw_eml);
                        let _ = reader.get_mut().write_all(b")\r\n");
                    } else if items_upper.contains("BODYSTRUCTURE") {
                        let _ = reader.get_mut().write_all(
                            format!(
                                "* {seq} FETCH (UID {} RFC822.SIZE {sz} INTERNALDATE \"{}\" BODYSTRUCTURE {} BODY[HEADER.FIELDS (FROM SUBJECT DATE MESSAGE-ID)] {{{}}}\r\n",
                                msg.uid,
                                msg.internal_date,
                                msg.bodystructure,
                                msg.header_fields.len()
                            )
                            .as_bytes(),
                        );
                        let _ = reader.get_mut().write_all(&msg.header_fields);
                        let _ = reader.get_mut().write_all(b")\r\n");
                    } else {
                        let _ = reader.get_mut().write_all(
                            format!("* {seq} FETCH (UID {} RFC822.SIZE {sz})\r\n", msg.uid)
                                .as_bytes(),
                        );
                    }
                }
                let _ = reader
                    .get_mut()
                    .write_all(format!("{tag} OK UID FETCH completed\r\n").as_bytes());
            } else if upper == "LOGOUT" {
                let _ = reader.get_mut().write_all(
                    format!("* BYE Logging out\r\n{tag} OK LOGOUT completed\r\n").as_bytes(),
                );
                let _ = reader.get_mut().flush();
                break;
            } else {
                let _ = reader
                    .get_mut()
                    .write_all(format!("{tag} BAD Unsupported command\r\n").as_bytes());
            }
            let _ = reader.get_mut().flush();
        }
    }

    fn pipe_bidirectional(client: TcpStream, upstream: TcpStream) {
        let mut c_read = client.try_clone().unwrap();
        let mut u_write = upstream.try_clone().unwrap();
        let t = thread::spawn(move || {
            let _ = io::copy(&mut c_read, &mut u_write);
            let _ = u_write.shutdown(std::net::Shutdown::Write);
        });
        let mut u_read = upstream;
        let mut c_write = client;
        let _ = io::copy(&mut u_read, &mut c_write);
        let _ = c_write.shutdown(std::net::Shutdown::Write);
        let _ = t.join();
    }

    fn spawn_mock_http_connect_proxy(
        expected_auth_header: Option<String>,
    ) -> (u16, Arc<Mutex<Option<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen_target = Arc::new(Mutex::new(None));
        let seen_clone = Arc::clone(&seen_target);

        let handle = thread::spawn(move || {
            let Ok((mut client, _)) = listener.accept() else {
                return;
            };
            let mut buf = Vec::new();
            let mut b = [0u8; 1];
            while !buf.ends_with(b"\r\n\r\n") {
                if client.read_exact(&mut b).is_err() {
                    return;
                }
                buf.push(b[0]);
            }
            let req = String::from_utf8_lossy(&buf);
            let first_line = req.lines().next().unwrap_or("");
            let target = first_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .to_string();
            *seen_clone.lock().unwrap() = Some(target.clone());

            if let Some(ref want_auth) = expected_auth_header {
                let ok = req
                    .lines()
                    .any(|l| l.eq_ignore_ascii_case(&format!("Proxy-Authorization: {want_auth}")));
                if !ok {
                    let _ = client.write_all(b"HTTP/1.1 407 Proxy Auth Required\r\n\r\n");
                    return;
                }
            }

            let Ok(upstream) = TcpStream::connect(&target) else {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
                return;
            };
            let _ = client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
            let _ = client.flush();
            pipe_bidirectional(client, upstream);
        });

        (port, seen_target, handle)
    }

    fn spawn_mock_socks5_proxy(
        expected_auth: Option<(String, String)>,
    ) -> (
        u16,
        Arc<Mutex<Option<(u8, String, u16)>>>,
        thread::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen_req = Arc::new(Mutex::new(None));
        let seen_clone = Arc::clone(&seen_req);

        let handle = thread::spawn(move || {
            let Ok((mut client, _)) = listener.accept() else {
                return;
            };
            let mut greet = [0u8; 2];
            if client.read_exact(&mut greet).is_err() || greet[0] != 0x05 {
                return;
            }
            let mut methods = vec![0u8; greet[1] as usize];
            if client.read_exact(&mut methods).is_err() {
                return;
            }

            if let Some((want_u, want_p)) = expected_auth {
                if !methods.contains(&0x02) {
                    let _ = client.write_all(&[0x05, 0xFF]);
                    return;
                }
                let _ = client.write_all(&[0x05, 0x02]);
                let mut av = [0u8; 2];
                if client.read_exact(&mut av).is_err() {
                    return;
                }
                let mut ubuf = vec![0u8; av[1] as usize];
                let _ = client.read_exact(&mut ubuf);
                let mut plen = [0u8; 1];
                let _ = client.read_exact(&mut plen);
                let mut pbuf = vec![0u8; plen[0] as usize];
                let _ = client.read_exact(&mut pbuf);
                if ubuf == want_u.as_bytes() && pbuf == want_p.as_bytes() {
                    let _ = client.write_all(&[0x01, 0x00]);
                } else {
                    let _ = client.write_all(&[0x01, 0x01]);
                    return;
                }
            } else {
                let _ = client.write_all(&[0x05, 0x00]);
            }

            let mut hdr = [0u8; 4];
            if client.read_exact(&mut hdr).is_err() {
                return;
            }
            let atyp = hdr[3];
            let host = match atyp {
                0x01 => {
                    let mut ip = [0u8; 4];
                    let _ = client.read_exact(&mut ip);
                    std::net::Ipv4Addr::from(ip).to_string()
                }
                0x03 => {
                    let mut len = [0u8; 1];
                    let _ = client.read_exact(&mut len);
                    let mut dom = vec![0u8; len[0] as usize];
                    let _ = client.read_exact(&mut dom);
                    String::from_utf8_lossy(&dom).into_owned()
                }
                _ => return,
            };
            let mut port_b = [0u8; 2];
            if client.read_exact(&mut port_b).is_err() {
                return;
            }
            let target_port = u16::from_be_bytes(port_b);
            *seen_clone.lock().unwrap() = Some((atyp, host.clone(), target_port));

            let Ok(upstream) = TcpStream::connect((host.as_str(), target_port)) else {
                let _ = client.write_all(&[0x05, 0x04, 0x00, 0x01, 0, 0, 0, 0, 0, 0]);
                return;
            };
            let _ = client.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0]);
            let _ = client.flush();
            pipe_bidirectional(client, upstream);
        });

        (port, seen_req, handle)
    }

    fn sample_cfg(port: u16, provider: &str, proxy_url: Option<String>) -> MailConnectConfig {
        MailConnectConfig {
            provider: provider.to_string(),
            host: "127.0.0.1".to_string(),
            port,
            username: "alice@example.com".to_string(),
            secret: "abcd efgh ijkl mnop".to_string(),
            proxy_url,
            allow_insecure_loopback_plain: true,
        }
    }

    #[test]
    fn modified_utf7_round_trips_chinese_labels_and_ampersands() {
        let cases = [
            "INBOX",
            "[Gmail]/All Mail",
            "账单",
            "SubVault/发票",
            "SubVault/账单 & 收据",
            "R&D/2026&发票",
            "💳账单",
        ];
        for name in cases {
            let encoded = encode_modified_utf7(name);
            assert!(
                encoded.is_ascii(),
                "encoded must be printable ASCII: {encoded}"
            );
            assert_eq!(decode_modified_utf7(&encoded), name);
        }
        assert_eq!(encode_modified_utf7("R&D"), "R&-D");
        assert_eq!(decode_modified_utf7("R&-D"), "R&D");
    }

    #[test]
    fn normalizes_secrets_and_exposes_provider_presets() {
        assert_eq!(
            normalize_secret_for_provider("gmail", "  abcd efgh\tijkl\nmnop  "),
            "abcdefghijklmnop"
        );
        assert_eq!(
            normalize_secret_for_provider("qq", "  my-auth-code  "),
            "my-auth-code"
        );
        assert!(default_bill_search_query("gmail").contains("invoice"));
        assert!(default_bill_search_query("qq").contains("账单"));

        let presets = provider_presets();
        let arr = presets.as_array().expect("presets must be JSON array");
        let ids: Vec<&str> = arr
            .iter()
            .filter_map(|v| v.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(
            ids,
            vec![
                "gmail",
                "qq",
                "163",
                "126",
                "icloud",
                "tencent_exmail",
                "ali_exmail",
                "fastmail",
                "outlook",
                "custom"
            ]
        );
        let outlook = arr
            .iter()
            .find(|v| v.get("id").and_then(Value::as_str) == Some("outlook"))
            .expect("outlook preset");
        assert_eq!(outlook["oauth_required"], json!(true));
        let gmail = arr
            .iter()
            .find(|v| v.get("id").and_then(Value::as_str) == Some("gmail"))
            .expect("gmail preset");
        assert_eq!(gmail["oauth_required"], json!(false));
    }

    #[test]
    fn refuses_plain_tcp_for_non_loopback_hosts() {
        for host in [
            "imap.gmail.com",
            "localhost",
            "127.0.0.2",
            "::1",
            "10.0.0.1",
        ] {
            let cfg = MailConnectConfig {
                provider: "gmail".to_string(),
                host: host.to_string(),
                port: 993,
                username: "alice@gmail.com".to_string(),
                secret: "abcdefghijklmnop".to_string(),
                proxy_url: None,
                allow_insecure_loopback_plain: true,
            };
            let err = test_connection_and_list(&cfg).expect_err("must refuse plain TCP");
            assert_eq!(err.code, "mail_tls_failed", "host={host}");
        }
    }

    #[test]
    fn enforces_readonly_command_guard() {
        assert!(verify_readonly_command("CAPABILITY").is_ok());
        assert!(verify_readonly_command("EXAMINE \"INBOX\"").is_ok());
        assert!(verify_readonly_command("UID FETCH 1,2 (UID BODY.PEEK[])").is_ok());

        for forbidden in [
            "SELECT \"INBOX\"",
            "STORE 1 +FLAGS (\\Seen)",
            "UID STORE 1 +FLAGS (\\Deleted)",
            "EXPUNGE",
            "DELETE \"SubVault\"",
            "APPEND \"INBOX\" {5}",
            "COPY 1 \"Archive\"",
            "MOVE 1 \"Archive\"",
            "UID FETCH 1 (BODY[])",
        ] {
            assert!(
                verify_readonly_command(forbidden).is_err(),
                "must block {forbidden}"
            );
        }
    }

    #[test]
    fn gmail_flow_lists_utf7_labels_runs_id_and_xgmraw_decodes_rfc2047_and_detects_pdf() {
        let zh_label = encode_modified_utf7("SubVault/账单");
        let hdr_pdf = concat!(
            "From: =?UTF-8?B?6Zi/6YeM5LqR6LSm5Y2V?= <billing@aliyun.com>\r\n",
            "Subject: =?UTF-8?B?5oKo55qEIDIwMjYg5bm05Y+R56Wo5pS25o2u?=\r\n",
            "Date: Thu, 15 Oct 2026 10:23:14 +0800\r\n",
            "Message-ID: <bill-101@aliyun.com>\r\n",
            "\r\n"
        );
        let eml_pdf = format!("{hdr_pdf}Invoice Total: CNY 128.00\r\n");

        let mock = spawn_mock_imap(MockImapConfig {
            capabilities: vec![
                "IMAP4rev1".into(),
                "ID".into(),
                "X-GM-EXT-1".into(),
            ],
            mailboxes: vec![
                ("\\HasNoChildren".into(), "INBOX".into()),
                ("\\All \\HasNoChildren".into(), "[Gmail]/All Mail".into()),
                ("\\Noselect \\HasChildren".into(), "[Gmail]".into()),
                ("\\HasNoChildren".into(), zh_label.clone()),
            ],
            uidvalidity: 778899,
            messages: vec![
                MockMessage {
                    uid: 101,
                    internal_date: "15-Oct-2026 10:23:14 +0800".into(),
                    bodystructure: "((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 42 2)(\"APPLICATION\" \"PDF\" (\"NAME\" \"invoice-2026.pdf\") NIL NIL \"BASE64\" 1024) \"MIXED\")".into(),
                    header_fields: hdr_pdf.as_bytes().to_vec(),
                    raw_eml: eml_pdf.as_bytes().to_vec(),
                    reported_size: None,
                },
                MockMessage {
                    uid: 102,
                    internal_date: "16-Oct-2026 08:00:00 +0800".into(),
                    bodystructure: "(\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 100 3)".into(),
                    header_fields: b"From: news@example.com\r\nSubject: Weekly digest\r\nDate: Fri, 16 Oct 2026 08:00:00 +0800\r\n\r\n".to_vec(),
                    raw_eml: b"From: news@example.com\r\nSubject: Weekly digest\r\n\r\nHuge body".to_vec(),
                    reported_size: Some((MAX_MAIL_BYTES + 1024) as u64),
                },
            ],
            expected_user: "alice@example.com".into(),
            expected_pass: "abcdefghijklmnop".into(), // normalized Gmail App Password!
            gmail_raw_match_uids: Some(vec![101]),
        });

        // 1. Test connection + LIST
        let cfg = sample_cfg(mock.port, "gmail", None);
        let test_res = test_connection_and_list(&cfg).unwrap();
        assert!(test_res.has_gmail_ext);
        assert!(test_res
            .mailboxes
            .iter()
            .any(|m| m.name == "SubVault/账单" && m.selectable));
        assert!(test_res
            .mailboxes
            .iter()
            .any(|m| m.name == "[Gmail]/All Mail" && m.is_gmail_all));
        assert!(test_res
            .mailboxes
            .iter()
            .any(|m| m.name == "[Gmail]" && !m.selectable));
        let cmds1 = mock.recorded_commands();
        assert!(cmds1.iter().any(|c| c.starts_with("ID (")));
        assert!(cmds1.iter().all(|c| !c.starts_with("SELECT")));
        drop(mock);

        // 2. Preview with Chinese label + X-GM-RAW + RFC 2047 decoding + PDF detection
        let mock2 = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into(), "ID".into(), "X-GM-EXT-1".into()],
            mailboxes: vec![("\\HasNoChildren".into(), zh_label.clone())],
            uidvalidity: 778899,
            messages: vec![MockMessage {
                uid: 101,
                internal_date: "15-Oct-2026 10:23:14 +0800".into(),
                bodystructure: "((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 42 2)(\"APPLICATION\" \"PDF\" (\"NAME\" \"invoice-2026.pdf\") NIL NIL \"BASE64\" 1024) \"MIXED\")".into(),
                header_fields: hdr_pdf.as_bytes().to_vec(),
                raw_eml: eml_pdf.as_bytes().to_vec(),
                reported_size: None,
            }],
            expected_user: "alice@example.com".into(),
            expected_pass: "abcdefghijklmnop".into(),
            gmail_raw_match_uids: Some(vec![101]),
        });
        let cfg2 = sample_cfg(mock2.port, "gmail", None);
        let prev = preview_messages(
            &cfg2,
            &MailPreviewRequest {
                mailbox: "SubVault/账单".to_string(),
                since_days: Some(90),
                search_query: Some("receipt OR 账单".to_string()),
                max_items: 50,
            },
        )
        .unwrap();
        assert_eq!(prev.uidvalidity, 778899);
        assert_eq!(prev.total_matched, 1);
        assert_eq!(prev.items.len(), 1);
        let item = &prev.items[0];
        assert_eq!(item.uid, 101);
        assert_eq!(item.date_iso.as_deref(), Some("2026-10-15"));
        assert_eq!(item.from, "阿里云账单 <billing@aliyun.com>");
        assert_eq!(item.subject, "您的 2026 年发票收据");
        assert_eq!(item.message_id.as_deref(), Some("<bill-101@aliyun.com>"));
        assert!(item.has_pdf_attachment);
        let cmds2 = mock2.recorded_commands();
        assert!(cmds2
            .iter()
            .any(|c| c.starts_with(&format!("EXAMINE \"{zh_label}\""))));
        assert!(cmds2
            .iter()
            .any(|c| c.contains("CHARSET UTF-8") && c.contains("X-GM-RAW")));
        assert!(cmds2.iter().any(|c| c.contains("BODY.PEEK[HEADER.FIELDS")));
        assert!(cmds2
            .iter()
            .all(|c| !c.starts_with("SELECT") && !c.contains("STORE")));
        drop(mock2);

        // 3. Fetch messages: succeeds on UID 101 via BODY.PEEK[] and skips oversized >8 MiB UID 102
        let mock3 = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into(), "ID".into(), "X-GM-EXT-1".into()],
            mailboxes: vec![("\\HasNoChildren".into(), "INBOX".into())],
            uidvalidity: 778899,
            messages: vec![
                MockMessage {
                    uid: 101,
                    internal_date: "15-Oct-2026 10:23:14 +0800".into(),
                    bodystructure: "(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 10 1)".into(),
                    header_fields: hdr_pdf.as_bytes().to_vec(),
                    raw_eml: eml_pdf.as_bytes().to_vec(),
                    reported_size: None,
                },
                MockMessage {
                    uid: 102,
                    internal_date: "16-Oct-2026 08:00:00 +0800".into(),
                    bodystructure: "(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 10 1)".into(),
                    header_fields: Vec::new(),
                    raw_eml: b"unused".to_vec(),
                    reported_size: Some((MAX_MAIL_BYTES + 4096) as u64),
                },
            ],
            expected_user: "alice@example.com".into(),
            expected_pass: "abcdefghijklmnop".into(),
            gmail_raw_match_uids: None,
        });
        let cfg3 = sample_cfg(mock3.port, "gmail", None);
        let (uv, fetched) = fetch_messages(&cfg3, "INBOX", &[101, 102]).unwrap();
        assert_eq!(uv, 778899);
        assert_eq!(fetched.len(), 2);
        let ok_msg = fetched[0].as_ref().unwrap();
        assert_eq!(ok_msg.uid, 101);
        assert_eq!(ok_msg.raw_eml, eml_pdf.as_bytes());
        let (bad_uid, bad_err) = fetched[1].as_ref().unwrap_err();
        assert_eq!(*bad_uid, 102);
        assert_eq!(bad_err.code, "mail_too_large");

        let cmds3 = mock3.recorded_commands();
        assert!(cmds3
            .iter()
            .any(|c| c.contains("UID FETCH 101") && c.contains("BODY.PEEK[]")));
        assert!(!cmds3
            .iter()
            .any(|c| c.contains("UID FETCH 102") && c.contains("BODY.PEEK[]")));
    }

    #[test]
    fn non_gmail_chinese_or_query_filters_decoded_subject_locally_and_detects_octet_stream_pdf() {
        let mock = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into(), "ID".into()],
            mailboxes: vec![("\\HasNoChildren".into(), "INBOX".into())],
            uidvalidity: 42,
            messages: vec![
                MockMessage {
                    uid: 10,
                    internal_date: "02-Nov-2026 09:00:00 +0800".into(),
                    bodystructure: "((\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"QUOTED-PRINTABLE\" 200 4)(\"APPLICATION\" \"OCTET-STREAM\" (\"NAME\" \"fapiao.PDF\") NIL NIL \"BASE64\" 512) \"MIXED\")".into(),
                    header_fields: b"From: billing@tencent.com\r\nSubject: =?UTF-8?B?6IW+6K6v5LqR5pyI5bqm6LSm5Y2V?=\r\nDate: Mon, 02 Nov 2026 09:00:00 +0800\r\n\r\n".to_vec(),
                    raw_eml: b"raw1".to_vec(),
                    reported_size: None,
                },
                MockMessage {
                    uid: 11,
                    internal_date: "03-Nov-2026 09:00:00 +0800".into(),
                    bodystructure: "(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 50 2)".into(),
                    header_fields: b"From: friend@qq.com\r\nSubject: Weekend dinner\r\nDate: Tue, 03 Nov 2026 09:00:00 +0800\r\n\r\n".to_vec(),
                    raw_eml: b"raw2".to_vec(),
                    reported_size: None,
                },
            ],
            expected_user: "alice@example.com".into(),
            expected_pass: "auth-code-163".into(),
            gmail_raw_match_uids: None,
        });

        let mut cfg = sample_cfg(mock.port, "163", None);
        cfg.secret = " auth-code-163 ".to_string();

        let prev = preview_messages(
            &cfg,
            &MailPreviewRequest {
                mailbox: "INBOX".to_string(),
                since_days: Some(30),
                search_query: Some("invoice OR 账单".to_string()),
                max_items: 20,
            },
        )
        .unwrap();

        assert_eq!(prev.total_matched, 1);
        assert_eq!(prev.items.len(), 1);
        assert_eq!(prev.items[0].uid, 10);
        assert_eq!(prev.items[0].subject, "腾讯云月度账单");
        assert!(prev.items[0].has_pdf_attachment);
        assert_eq!(prev.items[0].date_iso.as_deref(), Some("2026-11-02"));
    }

    #[test]
    fn tunnels_imap_through_http_connect_proxy_with_basic_auth() {
        let mock_imap = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into()],
            mailboxes: vec![("\\HasNoChildren".into(), "INBOX".into())],
            uidvalidity: 99,
            messages: Vec::new(),
            expected_user: "alice@example.com".into(),
            expected_pass: "abcdefghijklmnop".into(),
            gmail_raw_match_uids: None,
        });

        let expected_token = format!("Basic {}", B64_STD.encode("proxyuser:proxypass"));
        let (proxy_port, seen_target, proxy_join) =
            spawn_mock_http_connect_proxy(Some(expected_token));

        let cfg = sample_cfg(
            mock_imap.port,
            "gmail",
            Some(format!("http://proxyuser:proxypass@127.0.0.1:{proxy_port}")),
        );
        let res = test_connection_and_list(&cfg).unwrap();
        assert_eq!(res.mailboxes.len(), 1);
        assert_eq!(res.mailboxes[0].name, "INBOX");
        assert_eq!(
            seen_target.lock().unwrap().as_deref(),
            Some(format!("127.0.0.1:{}", mock_imap.port).as_str())
        );
        let _ = proxy_join.join();
    }

    #[test]
    fn tunnels_imap_through_socks5_proxy_with_auth_and_uses_atyp_domain_for_hostnames() {
        // Part A: End-to-end IMAP over SOCKS5 with RFC 1929 username/password auth.
        let mock_imap = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into()],
            mailboxes: vec![("\\HasNoChildren".into(), "INBOX".into())],
            uidvalidity: 100,
            messages: Vec::new(),
            expected_user: "alice@example.com".into(),
            expected_pass: "abcdefghijklmnop".into(),
            gmail_raw_match_uids: None,
        });

        let (proxy_port, seen_req, proxy_join) =
            spawn_mock_socks5_proxy(Some(("s5user".into(), "s5pass".into())));

        let cfg = sample_cfg(
            mock_imap.port,
            "gmail",
            Some(format!("socks5h://s5user:s5pass@127.0.0.1:{proxy_port}")),
        );
        let res = test_connection_and_list(&cfg).unwrap();
        assert_eq!(res.mailboxes[0].name, "INBOX");
        let (atyp, host, port) = seen_req.lock().unwrap().clone().unwrap();
        assert_eq!(atyp, 0x01);
        assert_eq!(host, "127.0.0.1");
        assert_eq!(port, mock_imap.port);
        let _ = proxy_join.join();

        // Part B: Verify SOCKS5 sends ATYP 0x03 (DOMAINNAME) for domain targets like `imap.gmail.com`.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let dom_proxy_port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(None));
        let cap_clone = Arc::clone(&captured);
        let j = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut g = [0u8; 3];
            s.read_exact(&mut g).unwrap();
            s.write_all(&[0x05, 0x00]).unwrap();
            let mut h = [0u8; 4];
            s.read_exact(&mut h).unwrap();
            assert_eq!(h[3], 0x03, "domain must use ATYP 0x03");
            let mut l = [0u8; 1];
            s.read_exact(&mut l).unwrap();
            let mut d = vec![0u8; l[0] as usize];
            s.read_exact(&mut d).unwrap();
            let mut pb = [0u8; 2];
            s.read_exact(&mut pb).unwrap();
            *cap_clone.lock().unwrap() =
                Some((h[3], String::from_utf8(d).unwrap(), u16::from_be_bytes(pb)));
            s.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .unwrap();
        });
        let mut s = TcpStream::connect(("127.0.0.1", dom_proxy_port)).unwrap();
        let parsed = parse_proxy_url(&format!("socks5://127.0.0.1:{dom_proxy_port}")).unwrap();
        socks5_handshake(&mut s, &parsed, "imap.gmail.com", 993).unwrap();
        j.join().unwrap();
        assert_eq!(
            captured.lock().unwrap().clone(),
            Some((0x03, "imap.gmail.com".to_string(), 993))
        );
    }

    #[test]
    fn auth_failure_returns_gmail_app_password_hint_and_debug_redacts_secret() {
        let mock = spawn_mock_imap(MockImapConfig {
            capabilities: vec!["IMAP4rev1".into()],
            mailboxes: Vec::new(),
            uidvalidity: 1,
            messages: Vec::new(),
            expected_user: "alice@example.com".into(),
            expected_pass: "correct-secret".into(),
            gmail_raw_match_uids: None,
        });
        let cfg = sample_cfg(mock.port, "gmail", None);
        let debug_str = format!("{cfg:?}");
        assert!(!debug_str.contains("abcd"));
        assert!(debug_str.contains("<redacted>"));

        let err = test_connection_and_list(&cfg).expect_err("auth must fail");
        assert_eq!(err.code, "mail_auth_failed");
        assert!(err.message.contains("应用专用密码"));
    }

    #[test]
    fn imap_utf8_parsers_preserve_non_ascii_and_do_not_panic() {
        assert_eq!(decode_modified_utf7("账单/INBOX"), "账单/INBOX");
        assert_eq!(decode_modified_utf7("账单&-发票"), "账单&发票");
        assert_eq!(parse_month_abbr("août"), None);
        assert_eq!(parse_month_abbr("1月"), None);
        assert_eq!(parse_month_abbr("August"), Some(8));
        assert_eq!(find_fetch_list_offset("* 1 账单 FETCH ()"), None);
        let non_ascii_line = ImapLine {
            segments: vec!["* 账单SEARCH 1 2".to_string()],
            literals: Vec::new(),
        };
        assert!(parse_search_uids(&[non_ascii_line]).is_empty());
        let mut tokens = Vec::new();
        tokenize_text_segment(r#""账单发票.pdf""#, &mut tokens);
        assert!(matches!(tokens.as_slice(), [Token::Quoted(s)] if s == "账单发票.pdf"));
    }
}
