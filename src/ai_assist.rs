//! Optional AI-assisted bill extraction with strict privacy boundaries and source-grounding checks.
//!
//! Security & epistemic honesty invariants:
//! - Disabled by default (`enabled = false`).
//! - Loopback (`127.0.0.1`, `localhost`, `[::1]`) endpoints work over local HTTP/HTTPS with zero
//!   external network traffic (Ollama, LM Studio, llama.cpp server).
//! - Remote OpenAI-compatible endpoints require BOTH explicit user consent (`allow_remote = true`)
//!   AND HTTPS (`https://`, verified via `rustls` + `webpki-roots`). Plaintext remote HTTP is refused.
//! - API keys are stored AEAD-encrypted inside `vault_preferences` and never echoed back to the UI.
//! - AI suggestions are NEVER silently committed as facts; every extracted amount, step-up price,
//!   and date is checked against the actual source/OCR text (`grounding`) before pre-filling the UI.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{json, Value};

pub const DEFAULT_AI_ENDPOINT: &str = "http://127.0.0.1:11434/v1/chat/completions";
pub const DEFAULT_AI_MODEL: &str = "qwen2.5:3b";
const MAX_SOURCE_CHARS_FOR_AI: usize = 10_000;
const MAX_HTTP_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AiAssistConfig {
    pub enabled: bool,
    pub endpoint_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub allow_remote: bool,
    pub updated_at: i64,
}

impl Default for AiAssistConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint_url: DEFAULT_AI_ENDPOINT.to_string(),
            model: DEFAULT_AI_MODEL.to_string(),
            api_key: None,
            allow_remote: false,
            updated_at: 0,
        }
    }
}

impl AiAssistConfig {
    /// Sanitized JSON view for the workbench UI (never leaks the raw API key).
    pub fn to_public_json(&self) -> Value {
        let is_loopback = parse_endpoint(&self.endpoint_url)
            .map(|p| p.is_loopback)
            .unwrap_or(false);
        json!({
            "enabled": self.enabled,
            "endpoint_url": self.endpoint_url,
            "model": self.model,
            "allow_remote": self.allow_remote,
            "has_api_key": self.api_key.as_deref().is_some_and(|k| !k.trim().is_empty()),
            "is_loopback": is_loopback,
            "updated_at": self.updated_at,
        })
    }

    pub fn to_storage_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "endpoint_url": self.endpoint_url,
            "model": self.model,
            "api_key": self.api_key,
            "allow_remote": self.allow_remote,
        })
    }

    pub fn from_storage_json(val: &Value, updated_at: i64) -> Self {
        let mut cfg = Self {
            updated_at,
            ..Self::default()
        };
        if let Some(b) = val.get("enabled").and_then(Value::as_bool) {
            cfg.enabled = b;
        }
        if let Some(url) = val
            .get("endpoint_url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512)
        {
            cfg.endpoint_url = url.to_string();
        }
        if let Some(m) = val
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 160)
        {
            cfg.model = m.to_string();
        }
        if let Some(k) = val
            .get("api_key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512)
        {
            cfg.api_key = Some(k.to_string());
        }
        if let Some(b) = val.get("allow_remote").and_then(Value::as_bool) {
            cfg.allow_remote = b;
        }
        cfg
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedEndpoint {
    pub is_https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub is_loopback: bool,
}

pub fn normalize_chat_endpoint(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return DEFAULT_AI_ENDPOINT.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if lower.ends_with("/v1") {
        format!("{trimmed}/chat/completions")
    } else {
        // If user only supplied scheme://host[:port], default to OpenAI-compatible `/v1/chat/completions`
        let after_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed);
        if !after_scheme.contains('/') {
            format!("{trimmed}/v1/chat/completions")
        } else {
            trimmed.to_string()
        }
    }
}

pub fn parse_endpoint(raw: &str) -> Result<ParsedEndpoint, (&'static str, String)> {
    let url = normalize_chat_endpoint(raw);
    let (is_https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err((
            "bad_ai_endpoint",
            "接口地址必须以 http://（仅限本机）或 https:// 开头".into(),
        ));
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/v1/chat/completions".to_string()),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains(char::is_whitespace) {
        return Err(("bad_ai_endpoint", "接口主机地址格式无效".into()));
    }

    let (host, port) = if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or(("bad_ai_endpoint", "IPv6 主机地址缺少闭合括号".into()))?;
        let h = authority[1..close].to_string();
        let after = &authority[close + 1..];
        let p = if let Some(ps) = after.strip_prefix(':') {
            ps.parse::<u16>()
                .map_err(|_| ("bad_ai_endpoint", "端口号无效".into()))?
        } else if is_https {
            443
        } else {
            80
        };
        (h, p)
    } else if let Some((h, ps)) = authority.rsplit_once(':') {
        let p = ps
            .parse::<u16>()
            .map_err(|_| ("bad_ai_endpoint", "端口号无效".into()))?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), if is_https { 443 } else { 80 })
    };

    if host.is_empty() || port == 0 {
        return Err(("bad_ai_endpoint", "接口主机或端口无效".into()));
    }
    let lower_host = host.to_ascii_lowercase();
    let is_loopback = lower_host == "localhost"
        || lower_host == "::1"
        || lower_host == "127.0.0.1"
        || lower_host.starts_with("127.");

    Ok(ParsedEndpoint {
        is_https,
        host,
        port,
        path,
        is_loopback,
    })
}

pub fn validate_config(cfg: &AiAssistConfig) -> Result<ParsedEndpoint, (&'static str, String)> {
    let ep = parse_endpoint(&cfg.endpoint_url)?;
    if cfg.model.trim().is_empty() {
        return Err(("bad_ai_model", "请填写模型名称（例如 qwen2.5:3b）".into()));
    }
    if !ep.is_loopback {
        if !cfg.allow_remote {
            return Err((
                "remote_consent_required",
                "检测到远程 AI 接口地址：必须先勾选隐私授权，确认允许将所选单份账单文本发送至该远程服务".into(),
            ));
        }
        if !ep.is_https {
            return Err((
                "remote_https_required",
                "远程 AI 接口必须使用 https:// 加密传输（仅本机 127.0.0.1 允许 http://）".into(),
            ));
        }
    }
    Ok(ep)
}

#[derive(Clone, Debug)]
pub struct AiBillSuggestion {
    pub is_paid_bill: bool,
    pub document_kind: String,
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub asset_kind: String,
    pub billing_cycle: String,
    pub currency: Option<String>,
    pub amount_text: Option<String>,
    pub bill_date: Option<String>,
    pub account_label: Option<String>,
    pub category: Option<String>,
    pub promo_cycles: Option<u32>,
    pub regular_amount_text: Option<String>,
    pub step_up_date: Option<String>,
    pub evidence_excerpt: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AiGroundingReport {
    pub amount_grounded: bool,
    pub regular_amount_grounded: bool,
    pub date_grounded: bool,
    pub excerpt_grounded: bool,
    pub warnings: Vec<String>,
}

impl AiBillSuggestion {
    pub fn to_json(&self) -> Value {
        json!({
            "is_paid_bill": self.is_paid_bill,
            "document_kind": self.document_kind,
            "vendor": self.vendor,
            "plan_name": self.plan_name,
            "asset_kind": self.asset_kind,
            "billing_cycle": self.billing_cycle,
            "currency": self.currency,
            "amount_text": self.amount_text,
            "bill_date": self.bill_date,
            "account_label": self.account_label,
            "category": self.category,
            "promo_cycles": self.promo_cycles,
            "regular_amount_text": self.regular_amount_text,
            "step_up_date": self.step_up_date,
            "evidence_excerpt": self.evidence_excerpt,
        })
    }
}

impl AiGroundingReport {
    pub fn to_json(&self) -> Value {
        json!({
            "amount_grounded": self.amount_grounded,
            "regular_amount_grounded": self.regular_amount_grounded,
            "date_grounded": self.date_grounded,
            "excerpt_grounded": self.excerpt_grounded,
            "warnings": self.warnings,
        })
    }
}

fn post_json(
    ep: &ParsedEndpoint,
    api_key: Option<&str>,
    body: &Value,
    read_timeout: Duration,
) -> Result<(u16, Vec<u8>), (&'static str, String)> {
    let payload = body.to_string();
    let host_header = if (ep.is_https && ep.port == 443) || (!ep.is_https && ep.port == 80) {
        ep.host.clone()
    } else if ep.host.contains(':') {
        format!("[{}]:{}", ep.host, ep.port)
    } else {
        format!("{}:{}", ep.host, ep.port)
    };

    let mut req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: application/json\r\nUser-Agent: SubVault/0.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        ep.path,
        host_header,
        payload.len()
    );
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req.push_str(&format!("Authorization: Bearer {key}\r\n"));
    }
    req.push_str("\r\n");

    let addr_str = if ep.host.contains(':') {
        format!("[{}]:{}", ep.host, ep.port)
    } else {
        format!("{}:{}", ep.host, ep.port)
    };
    let sock_addr = addr_str
        .to_socket_addrs()
        .map_err(|e| ("ai_connect_failed", format!("无法解析 AI 服务地址 {addr_str}: {e}")))?
        .next()
        .ok_or_else(|| ("ai_connect_failed", format!("无法解析 AI 服务地址 {addr_str}")))?;
    let tcp = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(8))
        .map_err(|e| ("ai_connect_failed", format!("无法连接 AI 服务 {addr_str}: {e}")))?;
    let _ = tcp.set_read_timeout(Some(read_timeout));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    let raw_resp = if ep.is_https {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls_cfg = ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth();
        let server_name = ServerName::try_from(ep.host.clone())
            .map_err(|_| ("ai_tls_failed", format!("无效的 TLS 域名：{}", ep.host)))?;
        let conn = ClientConnection::new(Arc::new(tls_cfg), server_name)
            .map_err(|e| ("ai_tls_failed", format!("TLS 初始化失败：{e}")))?;
        let mut tls = StreamOwned::new(conn, tcp);
        tls.write_all(req.as_bytes())
            .and_then(|_| tls.write_all(payload.as_bytes()))
            .and_then(|_| tls.flush())
            .map_err(|e| ("ai_io_failed", format!("发送 AI 请求失败：{e}")))?;
        read_bounded(&mut tls)?
    } else {
        let mut plain = tcp;
        plain
            .write_all(req.as_bytes())
            .and_then(|_| plain.write_all(payload.as_bytes()))
            .and_then(|_| plain.flush())
            .map_err(|e| ("ai_io_failed", format!("发送 AI 请求失败：{e}")))?;
        read_bounded(&mut plain)?
    };

    parse_http_response(&raw_resp)
}

fn has_complete_http_body(buf: &[u8]) -> bool {
    let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..hdr_end]);
    let body = &buf[hdr_end + 4..];
    for line in head.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    return body.len() >= len;
                }
            }
        }
    }
    false
}

fn read_bounded<R: Read>(reader: &mut R) -> Result<Vec<u8>, (&'static str, String)> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        if has_complete_http_body(&out) {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() + n > MAX_HTTP_RESPONSE_BYTES {
                    return Err(("ai_response_too_large", "AI 服务响应超出 1 MiB 限制".into()));
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                ) && !out.is_empty() =>
            {
                break;
            }
            Err(e) => return Err(("ai_io_failed", format!("读取 AI 响应失败：{e}"))),
        }
    }
    Ok(out)
}

fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), (&'static str, String)> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(("ai_bad_http", "AI 服务返回的 HTTP 响应不完整".into()))?;
    let head = String::from_utf8_lossy(&raw[..header_end]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or(("ai_bad_http", "无法解析 AI 服务 HTTP 状态码".into()))?;
    let is_chunked = head.lines().any(|l| {
        l.to_ascii_lowercase().starts_with("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    });
    let body_raw = &raw[header_end + 4..];
    let body = if is_chunked {
        decode_chunked(body_raw)?
    } else {
        body_raw.to_vec()
    };
    Ok((status, body))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, (&'static str, String)> {
    let mut out = Vec::new();
    loop {
        let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&data[..crlf]);
        let hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16)
            .map_err(|_| ("ai_bad_http", "AI 响应 chunked 编码无效".into()))?;
        data = &data[crlf + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err(("ai_bad_http", "AI 响应 chunked 数据截断".into()));
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

pub fn test_connection(cfg: &AiAssistConfig) -> Result<Value, (&'static str, String)> {
    let ep = validate_config(cfg)?;
    let req_body = json!({
        "model": cfg.model.trim(),
        "messages": [
            {"role": "user", "content": "Reply with OK"}
        ],
        "max_tokens": 8,
        "temperature": 0.0
    });
    let (status, resp_bytes) =
        post_json(&ep, cfg.api_key.as_deref(), &req_body, Duration::from_secs(20))?;
    if !(200..300).contains(&status) {
        let snippet: String = String::from_utf8_lossy(&resp_bytes)
            .chars()
            .take(240)
            .collect();
        return Err((
            "ai_http_error",
            format!("AI 服务返回状态码 {status}：{snippet}"),
        ));
    }
    let parsed: Value = serde_json::from_slice(&resp_bytes)
        .map_err(|_| ("ai_bad_json", "AI 服务未返回有效的 JSON 响应".into()))?;
    let model_used = parsed["model"]
        .as_str()
        .unwrap_or(cfg.model.trim())
        .to_string();
    Ok(json!({
        "ok": true,
        "model": model_used,
        "is_loopback": ep.is_loopback,
        "endpoint_kind": if ep.is_loopback { "local" } else { "remote_https" },
    }))
}

pub fn extract_bill_with_ai(
    cfg: &AiAssistConfig,
    display_name: &str,
    source_text: &str,
) -> Result<(AiBillSuggestion, AiGroundingReport, String), (&'static str, String)> {
    if !cfg.enabled {
        return Err((
            "ai_disabled",
            "AI 辅助识别尚未启用，请先在「备份与核对 → AI 辅助识别」中配置并开启".into(),
        ));
    }
    let ep = validate_config(cfg)?;
    let trimmed_text: String = source_text.chars().take(MAX_SOURCE_CHARS_FOR_AI).collect();
    if trimmed_text.trim().is_empty() {
        return Err((
            "ai_empty_source_text",
            "该原件没有可供 AI 读取的文字内容（如空白图片），请手动补录".into(),
        ));
    }

    let system_prompt = concat!(
        "You are a strict financial receipt parser for SubVault. ",
        "Extract ONLY facts explicitly stated in the document. NEVER invent or guess numbers or dates. ",
        "Return ONLY a single JSON object (no markdown fences, no commentary) with keys: ",
        "is_paid_bill (boolean: false for refunds, unpaid quotes, upcoming reminders, free trials with no payment, or marketing emails), ",
        "document_kind (\"paid_receipt\"|\"refund\"|\"unpaid_notice\"|\"free_trial\"|\"non_bill\"), ",
        "vendor (string or null), plan_name (string or null), ",
        "asset_kind (\"subscription\"|\"license\"|\"hardware\"|\"reimbursable\"|\"general\"), ",
        "billing_cycle (\"monthly\"|\"yearly\"|\"quarterly\"|\"weekly\"|\"one_time\"), ",
        "currency (ISO code: CNY,USD,EUR,GBP,JPY,HKD,CAD,AUD,SGD,TWD,KRW,CHF,TRY or null), ",
        "amount_text (decimal string paid now e.g. \"699.99\" or null if not paid), ",
        "bill_date (\"YYYY-MM-DD\" or null), account_label (string or null), category (string or null), ",
        "promo_cycles (integer or null if no intro promo), ",
        "regular_amount_text (decimal string after promo ends, or null), ",
        "step_up_date (\"YYYY-MM-DD\" when regular price starts, or null), ",
        "evidence_excerpt (exact short quote from the document showing the paid amount or promo terms, or null)."
    );
    let user_prompt = format!("Filename: {display_name}\n\nDocument text:\n{trimmed_text}");

    let req_body = json!({
        "model": cfg.model.trim(),
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt}
        ],
        "temperature": 0.0,
        "max_tokens": 500
    });

    let (status, resp_bytes) =
        post_json(&ep, cfg.api_key.as_deref(), &req_body, Duration::from_secs(45))?;
    if !(200..300).contains(&status) {
        let snippet: String = String::from_utf8_lossy(&resp_bytes)
            .chars()
            .take(240)
            .collect();
        return Err((
            "ai_http_error",
            format!("AI 服务返回状态码 {status}：{snippet}"),
        ));
    }
    let resp_json: Value = serde_json::from_slice(&resp_bytes)
        .map_err(|_| ("ai_bad_json", "AI 服务返回的不是合法 JSON".into()))?;
    let content = resp_json["choices"][0]["message"]["content"]
        .as_str()
        .or_else(|| resp_json["message"]["content"].as_str())
        .ok_or(("ai_empty_reply", "AI 服务未返回有效文本内容".into()))?;
    let model_used = resp_json["model"]
        .as_str()
        .unwrap_or(cfg.model.trim())
        .to_string();

    let raw_obj = extract_json_object_from_reply(content)
        .ok_or(("ai_parse_failed", "AI 返回结果不是结构化 JSON，请更换支持 JSON 输出的模型".into()))?;
    let suggestion = parse_suggestion_value(&raw_obj);
    let grounding = verify_grounding(&trimmed_text, &suggestion);
    Ok((suggestion, grounding, model_used))
}

pub fn extract_json_object_from_reply(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let v = serde_json::from_str::<Value>(&trimmed[start..=end]).ok()?;
    if v.is_object() {
        Some(v)
    } else {
        None
    }
}

fn opt_clean_str(val: &Value, key: &str, max_len: usize) -> Option<String> {
    val.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .map(|s| s.chars().take(max_len).collect())
}

fn opt_clean_amount(val: &Value, key: &str) -> Option<String> {
    let raw = match val.get(key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let cleaned = raw
        .trim_start_matches(['$', '€', '£', '¥', '￥', '₩', '₺', ' '])
        .replace(',', "");
    let cents = crate::subscriptions::amount_to_cents(&cleaned)?;
    if cents < 0 {
        return None;
    }
    Some(crate::subscriptions::cents_to_text(cents))
}

fn opt_clean_iso_date(val: &Value, key: &str) -> Option<String> {
    let raw = opt_clean_str(val, key, 40)?;
    crate::real_extract::parse_date_token(&raw)
}

pub fn parse_suggestion_value(val: &Value) -> AiBillSuggestion {
    let document_kind = opt_clean_str(val, "document_kind", 32)
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "paid_receipt" | "refund" | "unpaid_notice" | "free_trial" | "non_bill"
            )
        })
        .unwrap_or_else(|| "paid_receipt".to_string());
    let is_paid_bill = val
        .get("is_paid_bill")
        .and_then(Value::as_bool)
        .unwrap_or(document_kind == "paid_receipt");
    let asset_kind = opt_clean_str(val, "asset_kind", 32)
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "subscription" | "license" | "hardware" | "reimbursable" | "general"
            )
        })
        .unwrap_or_else(|| "general".to_string());
    let billing_cycle = opt_clean_str(val, "billing_cycle", 32)
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "monthly" | "yearly" | "quarterly" | "weekly" | "one_time"
            )
        })
        .unwrap_or_else(|| {
            if asset_kind == "subscription" {
                "monthly".to_string()
            } else {
                "one_time".to_string()
            }
        });
    let currency = opt_clean_str(val, "currency", 16)
        .and_then(|c| crate::real_extract::normalize_currency(&c).map(str::to_string));
    let promo_cycles = val
        .get("promo_cycles")
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (1..=60).contains(n));

    AiBillSuggestion {
        is_paid_bill,
        document_kind,
        vendor: opt_clean_str(val, "vendor", 120),
        plan_name: opt_clean_str(val, "plan_name", 160),
        asset_kind,
        billing_cycle,
        currency,
        amount_text: opt_clean_amount(val, "amount_text"),
        bill_date: opt_clean_iso_date(val, "bill_date"),
        account_label: opt_clean_str(val, "account_label", 120),
        category: opt_clean_str(val, "category", 64),
        promo_cycles,
        regular_amount_text: opt_clean_amount(val, "regular_amount_text"),
        step_up_date: opt_clean_iso_date(val, "step_up_date"),
        evidence_excerpt: opt_clean_str(val, "evidence_excerpt", 280),
    }
}

fn amount_appears_in_source(source_text: &str, amount_text: &str) -> bool {
    let norm_src = source_text
        .replace('\u{00a0}', " ")
        .replace(',', "")
        .replace(' ', "");
    // Check exact `699.99`, integer form `18200` for `18200.00`, and European decimal comma `699,99`
    if norm_src.contains(amount_text) {
        return true;
    }
    if let Some(int_part) = amount_text.strip_suffix(".00") {
        if !int_part.is_empty() && norm_src.contains(int_part) {
            return true;
        }
    }
    let euro = amount_text.replace('.', ",");
    let no_space = source_text.replace('\u{00a0}', " ").replace(' ', "");
    no_space.contains(&euro)
}

fn date_appears_in_source(source_text: &str, iso_date: &str) -> bool {
    let parts: Vec<&str> = iso_date.split('-').collect();
    if parts.len() != 3 {
        return false;
    }
    let (y, m, d) = (parts[0], parts[1], parts[2]);
    let m_unpad = m.trim_start_matches('0');
    let d_unpad = d.trim_start_matches('0');
    if source_text.contains(iso_date)
        || source_text.contains(&format!("{y}/{m}/{d}"))
        || source_text.contains(&format!("{y}/{m_unpad}/{d_unpad}"))
        || source_text.contains(&format!("{y}.{m}.{d}"))
        || source_text.contains(&format!("{y}年{m_unpad}月{d_unpad}日"))
        || source_text.contains(&format!("{y}年{m}月{d}日"))
    {
        return true;
    }
    // Check year + unpadded day + English month name (e.g. `25 November 2026` / `Nov 25, 2026`)
    let lower = source_text.to_ascii_lowercase();
    let month_short = match m {
        "01" => "jan",
        "02" => "feb",
        "03" => "mar",
        "04" => "apr",
        "05" => "may",
        "06" => "jun",
        "07" => "jul",
        "08" => "aug",
        "09" => "sep",
        "10" => "oct",
        "11" => "nov",
        "12" => "dec",
        _ => "",
    };
    !month_short.is_empty()
        && lower.contains(y)
        && lower.contains(month_short)
        && lower.contains(d_unpad)
}

pub fn verify_grounding(source_text: &str, s: &AiBillSuggestion) -> AiGroundingReport {
    let mut warnings = Vec::new();

    let amount_grounded = match s.amount_text.as_deref() {
        Some(amt) => {
            let ok = amount_appears_in_source(source_text, amt);
            if !ok {
                warnings.push(format!(
                    "AI 提取的金额 {amt} 未在原文中找到精确数字匹配，请务必对照左侧原件核对"
                ));
            }
            ok
        }
        None => true,
    };

    let regular_amount_grounded = match s.regular_amount_text.as_deref() {
        Some(amt) => {
            let ok = amount_appears_in_source(source_text, amt);
            if !ok {
                warnings.push(format!(
                    "AI 提取的恢复原价 {amt} 未在原文中找到匹配，请人工核对"
                ));
            }
            ok
        }
        None => true,
    };

    let date_grounded = match s.bill_date.as_deref() {
        Some(dt) => {
            let ok = date_appears_in_source(source_text, dt);
            if !ok {
                warnings.push(format!("AI 提取的日期 {dt} 未在原文中直接出现，请核对"));
            }
            ok
        }
        None => true,
    };

    let excerpt_grounded = match s.evidence_excerpt.as_deref() {
        Some(ex) => {
            let norm_src = crate::html_dom::collapse_ws(&source_text.replace('\u{00a0}', " "))
                .to_ascii_lowercase();
            let norm_ex =
                crate::html_dom::collapse_ws(&ex.replace('\u{00a0}', " ")).to_ascii_lowercase();
            !norm_ex.is_empty() && norm_src.contains(&norm_ex)
        }
        None => false,
    };

    if !s.is_paid_bill || s.document_kind != "paid_receipt" {
        warnings.push(format!(
            "AI 判断该文件可能不是已付款账单（类型：{}），保存前请先确认",
            s.document_kind
        ));
    }

    AiGroundingReport {
        amount_grounded,
        regular_amount_grounded,
        date_grounded,
        excerpt_grounded,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn enforces_loopback_vs_remote_https_and_consent_guards() {
        // 1. Local Ollama HTTP works with allow_remote = false
        let local_cfg = AiAssistConfig {
            enabled: true,
            endpoint_url: "http://127.0.0.1:11434".into(),
            model: "qwen2.5:3b".into(),
            api_key: None,
            allow_remote: false,
            updated_at: 0,
        };
        let ep = validate_config(&local_cfg).expect("loopback HTTP must succeed");
        assert!(ep.is_loopback);
        assert_eq!(ep.path, "/v1/chat/completions");

        // 2. Remote HTTPS without consent is refused
        let remote_no_consent = AiAssistConfig {
            enabled: true,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
            api_key: Some("sk-test".into()),
            allow_remote: false,
            updated_at: 0,
        };
        assert_eq!(
            validate_config(&remote_no_consent).unwrap_err().0,
            "remote_consent_required"
        );

        // 3. Remote plaintext HTTP is refused even with consent
        let remote_http = AiAssistConfig {
            enabled: true,
            endpoint_url: "http://api.example.com/v1/chat/completions".into(),
            model: "model-x".into(),
            api_key: None,
            allow_remote: true,
            updated_at: 0,
        };
        assert_eq!(
            validate_config(&remote_http).unwrap_err().0,
            "remote_https_required"
        );

        // 4. Remote HTTPS with explicit consent succeeds
        let remote_ok = AiAssistConfig {
            enabled: true,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
            api_key: Some("sk-test".into()),
            allow_remote: true,
            updated_at: 0,
        };
        let ep_ok = validate_config(&remote_ok).expect("remote HTTPS with consent must succeed");
        assert!(!ep_ok.is_loopback);
        assert!(ep_ok.is_https);
        assert_eq!(ep_ok.path, "/v1/chat/completions");
    }

    #[test]
    fn grounds_ai_suggestions_against_source_text_and_catches_hallucinations() {
        let src = "Your subscription is confirmed. Date of Purchase: 25 November 2026. You will be charged ₺699.99/month for 3 months, then ₺2,049.99/month.";
        let good = parse_suggestion_value(&json!({
            "is_paid_bill": true,
            "document_kind": "paid_receipt",
            "vendor": "Google One",
            "currency": "TRY",
            "amount_text": "699.99",
            "bill_date": "2026-11-25",
            "promo_cycles": 3,
            "regular_amount_text": "2049.99",
            "evidence_excerpt": "You will be charged ₺699.99/month for 3 months, then ₺2,049.99/month."
        }));
        let rep = verify_grounding(src, &good);
        assert!(rep.amount_grounded);
        assert!(rep.regular_amount_grounded);
        assert!(rep.date_grounded);
        assert!(rep.excerpt_grounded);
        assert!(rep.warnings.is_empty(), "unexpected warnings: {:?}", rep.warnings);

        let hallucinated = parse_suggestion_value(&json!({
            "is_paid_bill": true,
            "document_kind": "paid_receipt",
            "vendor": "Fake",
            "currency": "TRY",
            "amount_text": "888.88",
            "bill_date": "2025-01-02"
        }));
        let bad_rep = verify_grounding(src, &hallucinated);
        assert!(!bad_rep.amount_grounded);
        assert!(!bad_rep.date_grounded);
        assert!(bad_rep.warnings.len() >= 2);
    }

    #[test]
    fn loopback_mock_ai_server_extracts_and_grounds_end_to_end() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let reply_content = json!({
                "is_paid_bill": true,
                "document_kind": "paid_receipt",
                "vendor": "Acme Cloud",
                "plan_name": "Pro Monthly",
                "asset_kind": "subscription",
                "billing_cycle": "monthly",
                "currency": "USD",
                "amount_text": "19.99",
                "bill_date": "2026-11-15",
                "evidence_excerpt": "Total charged $19.99 on 2026-11-15"
            })
            .to_string();
            let body = json!({
                "model": "qwen2.5:3b",
                "choices": [{
                    "message": { "role": "assistant", "content": format!("```json\n{reply_content}\n```") }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Write);
        });

        let cfg = AiAssistConfig {
            enabled: true,
            endpoint_url: format!("http://127.0.0.1:{port}"),
            model: "qwen2.5:3b".into(),
            api_key: None,
            allow_remote: false,
            updated_at: 0,
        };
        let (sug, ground, model) = extract_bill_with_ai(
            &cfg,
            "acme.html",
            "Acme Cloud receipt. Total charged $19.99 on 2026-11-15 for Pro Monthly.",
        )
        .expect("mock AI extraction should succeed");
        handle.join().unwrap();

        assert_eq!(model, "qwen2.5:3b");
        assert_eq!(sug.vendor.as_deref(), Some("Acme Cloud"));
        assert_eq!(sug.currency.as_deref(), Some("USD"));
        assert_eq!(sug.amount_text.as_deref(), Some("19.99"));
        assert_eq!(sug.bill_date.as_deref(), Some("2026-11-15"));
        assert!(ground.amount_grounded);
        assert!(ground.date_grounded);
        assert!(ground.excerpt_grounded);
        assert!(ground.warnings.is_empty());
    }
}
