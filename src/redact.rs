//! Deterministic, local-only redacted template exporter (`subvault redact`).
//!
//! Produces a human-inspectable UTF-8 template with PII, credentials, URLs,
//! emails, IDs, dates, monetary values, and user-specified `--redact-term`
//! strings replaced by stable numbered placeholders while preserving layout
//! structure (HTML tables/tags, CSV columns, billing labels, currency symbols).
//!
//! PDFs are converted through static text extraction (`pdf_parse`), so raw PDF
//! binary dictionaries, XMP metadata, and embedded streams are never emitted.
//! Stdout JSON reports counts and output line numbers only — never raw PII.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::crypto::{AuthInput, ProtectionMode};
use crate::facts;
use crate::ids::is_prefixed_id;
use crate::model::{
    apply_format_honesty, honesty, io_fail, unseen_db, Fail, Report, EXIT_INTEGRITY, EXIT_OK,
    EXIT_RECOVERY, EXIT_REJECTED, EXIT_USAGE,
};
use crate::pdf_parse;
use crate::store;

const REDACTION_RULES_VERSION: &str = "redact-template-1";
const MAX_REDACT_BYTES: u64 = 8 * 1024 * 1024;

pub struct RedactRequest {
    pub source: Option<PathBuf>,
    pub vault: Option<PathBuf>,
    pub source_id: Option<String>,
    pub out: PathBuf,
    pub redact_terms: Vec<String>,
    pub auth: AuthInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputKind {
    Pdf,
    Html,
    Email,
    Xlsx,
    Xml,
    Text,
}

impl InputKind {
    fn as_str(self) -> &'static str {
        match self {
            InputKind::Pdf => "pdf",
            InputKind::Html => "html",
            InputKind::Email => "email",
            InputKind::Xlsx => "xlsx",
            InputKind::Xml => "xml",
            InputKind::Text => "text",
        }
    }
}

struct LoadedInput {
    bytes: Vec<u8>,
    media_type: Option<String>,
    input_mode: &'static str,
    source_id: Option<String>,
    vault_format: Option<i64>,
    protection: Option<ProtectionMode>,
}

#[derive(Default)]
struct RedactionCounts {
    custom_terms: usize,
    header_fields: usize,
    emails: usize,
    urls_and_ips: usize,
    identifiers: usize,
    amounts: usize,
    dates: usize,
    stripped_scripts: usize,
    stripped_styles: usize,
    stripped_comments: usize,
}

impl RedactionCounts {
    fn total_redactions(&self) -> usize {
        self.custom_terms
            + self.header_fields
            + self.emails
            + self.urls_and_ips
            + self.identifiers
            + self.amounts
            + self.dates
            + self.stripped_scripts
            + self.stripped_styles
            + self.stripped_comments
    }
}

struct Redactor {
    terms_sorted: Vec<String>,
    term_map: BTreeMap<String, usize>,
    field_map: BTreeMap<String, usize>,
    email_map: BTreeMap<String, usize>,
    url_map: BTreeMap<String, usize>,
    id_map: BTreeMap<String, usize>,
    amount_map: BTreeMap<String, usize>,
    date_map: BTreeMap<String, usize>,
    counts: RedactionCounts,
}

impl Redactor {
    fn new(mut terms: Vec<String>) -> Self {
        terms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        terms.dedup();
        Self {
            terms_sorted: terms,
            term_map: BTreeMap::new(),
            field_map: BTreeMap::new(),
            email_map: BTreeMap::new(),
            url_map: BTreeMap::new(),
            id_map: BTreeMap::new(),
            amount_map: BTreeMap::new(),
            date_map: BTreeMap::new(),
            counts: RedactionCounts::default(),
        }
    }

    fn slot(map: &mut BTreeMap<String, usize>, key: &str) -> usize {
        let norm = key.trim().to_ascii_lowercase();
        let next = map.len() + 1;
        *map.entry(norm).or_insert(next)
    }

    fn term_placeholder(&mut self, matched: &str) -> String {
        self.counts.custom_terms += 1;
        let idx = Self::slot(&mut self.term_map, matched);
        format!("[REDACTED_TERM_{idx}]")
    }

    fn field_placeholder(&mut self, value: &str) -> String {
        self.counts.header_fields += 1;
        let idx = Self::slot(&mut self.field_map, value);
        format!("[REDACTED_FIELD_{idx}]")
    }

    fn email_placeholder(&mut self, value: &str) -> String {
        self.counts.emails += 1;
        let idx = Self::slot(&mut self.email_map, value);
        format!("[REDACTED_EMAIL_{idx}]")
    }

    fn url_placeholder(&mut self, value: &str) -> String {
        self.counts.urls_and_ips += 1;
        let idx = Self::slot(&mut self.url_map, value);
        format!("[REDACTED_URL_{idx}]")
    }

    fn id_placeholder(&mut self, value: &str) -> String {
        self.counts.identifiers += 1;
        let idx = Self::slot(&mut self.id_map, value);
        format!("[REDACTED_ID_{idx}]")
    }

    fn amount_placeholder(&mut self, value: &str) -> String {
        self.counts.amounts += 1;
        let idx = Self::slot(&mut self.amount_map, value);
        format!("[AMOUNT_{idx}]")
    }

    fn date_placeholder(&mut self, shape: &str, value: &str) -> String {
        self.counts.dates += 1;
        let idx = Self::slot(&mut self.date_map, value);
        format!("[DATE_{shape}_{idx}]")
    }

    fn redact_line(&mut self, line: &str) -> (String, bool) {
        let before = self.counts.total_redactions();
        let mut s = self.redact_custom_terms(line);
        s = self.redact_header_field(&s);
        s = self.redact_inline_patterns(&s);
        let changed = self.counts.total_redactions() > before;
        (s, changed)
    }

    fn redact_text_node(&mut self, text: &str) -> (String, bool) {
        let before = self.counts.total_redactions();
        let mut lines_out = Vec::new();
        for part in text.split('\n') {
            let mut s = self.redact_custom_terms(part);
            s = self.redact_header_field(&s);
            s = self.redact_inline_patterns(&s);
            lines_out.push(s);
        }
        let changed = self.counts.total_redactions() > before;
        (lines_out.join("\n"), changed)
    }

    fn redact_inline_only(&mut self, text: &str) -> String {
        let s = self.redact_custom_terms(text);
        self.redact_inline_patterns(&s)
    }

    /// CSS-safe redaction for `style="..."` attributes and `<style>` blocks:
    /// strips URLs, emails, and custom terms without corrupting hex colors like `#333333`.
    fn redact_css_value(&mut self, css: &str) -> String {
        let s = self.redact_custom_terms(css);
        let s = self.redact_urls_and_ips(&s);
        self.redact_emails(&s)
    }

    fn redact_custom_terms(&mut self, input: &str) -> String {
        if self.terms_sorted.is_empty() {
            return input.to_string();
        }
        let terms = self.terms_sorted.clone();
        let mut current = input.to_string();
        for term in &terms {
            if term.is_empty() {
                continue;
            }
            current =
                replace_case_insensitive(&current, term, |matched| self.term_placeholder(matched));
        }
        current
    }

    fn redact_header_field(&mut self, line: &str) -> String {
        let trimmed_start = line.trim_start();
        let indent_len = line.len() - trimmed_start.len();
        let indent = &line[..indent_len];

        // Special no-colon prefix: `Card ending in 4242`
        const NO_COLON_PREFIX: &str = "card ending in ";
        if trimmed_start.len() >= NO_COLON_PREFIX.len()
            && trimmed_start.is_char_boundary(NO_COLON_PREFIX.len())
            && trimmed_start[..NO_COLON_PREFIX.len()].eq_ignore_ascii_case(NO_COLON_PREFIX)
        {
            let label_slice = &trimmed_start[..NO_COLON_PREFIX.len()];
            let rest = &trimmed_start[NO_COLON_PREFIX.len()..];
            let val = rest.trim();
            if val.is_empty() || is_only_placeholders(val) {
                return line.to_string();
            }
            let placeholder = self.field_placeholder(val);
            return format!("{indent}{label_slice}{placeholder}");
        }

        // Standalone personal salutation line: `Dear Alex Chen,`, `Dear L,`, `尊敬的 张三：`
        if let Some(redacted_greeting) = self.try_redact_salutation_line(indent, trimmed_start) {
            return redacted_greeting;
        }

        // General `Label:` / `标签：` / spaced CJK fapiao `名 称：` matcher
        if let Some((colon_idx, colon_ch)) = trimmed_start
            .char_indices()
            .take_while(|(idx, _)| *idx < 64)
            .find(|(_, ch)| matches!(ch, ':' | '：'))
        {
            let raw_label = &trimmed_start[..colon_idx];
            if is_sensitive_label_raw(raw_label) {
                let prefix_len = colon_idx + colon_ch.len_utf8();
                let label_slice = &trimmed_start[..prefix_len];
                let rest = &trimmed_start[prefix_len..];
                let val = rest.trim();
                if val.is_empty() || is_only_placeholders(val) {
                    return line.to_string();
                }
                let sep = if label_slice.ends_with('：') {
                    ""
                } else {
                    " "
                };
                let placeholder = self.field_placeholder(val);
                return format!("{indent}{label_slice}{sep}{placeholder}");
            }
        }
        line.to_string()
    }

    fn try_redact_salutation_line(&mut self, indent: &str, trimmed_start: &str) -> Option<String> {
        let trimmed = trimmed_start.trim_end();
        let trail = &trimmed_start[trimmed.len()..];
        let last_ch = trimmed.chars().next_back()?;
        if !matches!(last_ch, ',' | '，' | ':' | '：') {
            return None;
        }
        let body = &trimmed[..trimmed.len() - last_ch.len_utf8()];

        // English: `Dear <Name>,` (short standalone greeting, excluding generic words)
        if body.len() > 5
            && body.is_char_boundary(5)
            && body[..5].eq_ignore_ascii_case("dear ")
        {
            let prefix = &body[..5];
            let name = body[5..].trim();
            let name_chars = name.chars().count();
            if (1..=40).contains(&name_chars) && !is_only_placeholders(name) {
                let low = name.to_ascii_lowercase();
                let generic = matches!(
                    low.as_str(),
                    "customer"
                        | "valued customer"
                        | "user"
                        | "subscriber"
                        | "member"
                        | "sir"
                        | "madam"
                        | "sir or madam"
                        | "sir/madam"
                        | "team"
                        | "all"
                );
                if !generic && !name.contains("http") && name.split_whitespace().count() <= 4 {
                    let ph = self.field_placeholder(name);
                    return Some(format!("{indent}{prefix}{ph}{last_ch}{trail}"));
                }
            }
        }

        // Chinese: `尊敬的 <姓名>：` / `亲爱的 <姓名>，`
        for zh_prefix in ["尊敬的", "亲爱的"] {
            if let Some(rest) = body.strip_prefix(zh_prefix) {
                let name = rest.trim();
                let name_chars = name.chars().count();
                if (1..=20).contains(&name_chars)
                    && !is_only_placeholders(name)
                    && !matches!(
                        name,
                        "用户" | "客户" | "会员" | "订阅者" | "先生" | "女士" | "朋友" | "您"
                    )
                {
                    let sep = if rest.starts_with(char::is_whitespace) {
                        " "
                    } else {
                        ""
                    };
                    let ph = self.field_placeholder(name);
                    return Some(format!("{indent}{zh_prefix}{sep}{ph}{last_ch}{trail}"));
                }
            }
        }

        None
    }

    fn redact_inline_patterns(&mut self, input: &str) -> String {
        let s = self.redact_urls_and_ips(input);
        let s = self.redact_emails(&s);
        let s = self.redact_dates(&s);
        let s = self.redact_currency_amounts(&s);
        self.redact_identifiers(&s)
    }

    fn redact_urls_and_ips(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = skip_placeholder(input, i) {
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            if let Some(end) = match_url(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.url_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_ipv4(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.url_placeholder(matched));
                i = end;
                continue;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_emails(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = skip_placeholder(input, i) {
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            if let Some(end) = match_email(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.email_placeholder(matched));
                i = end;
                continue;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_dates(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = skip_placeholder(input, i) {
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            if let Some((end, shape)) = match_date(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.date_placeholder(shape, matched));
                i = end;
                continue;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_currency_amounts(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = skip_placeholder(input, i) {
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            if let Some((prefix, num_val, suffix, end)) = match_currency_amount(input, i) {
                let ph = self.amount_placeholder(num_val);
                out.push_str(prefix);
                out.push_str(&ph);
                out.push_str(suffix);
                i = end;
                continue;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_identifiers(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = skip_placeholder(input, i) {
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            if let Some(end) = match_uuid(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_payment_processor_id(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_cn_resident_id(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_cn_uscc(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_eu_vat(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_us_ssn(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_us_ein(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some((prefix, val, end)) = match_last4_card_ref(input, i) {
                let ph = self.id_placeholder(val);
                out.push_str(prefix);
                out.push_str(&ph);
                i = end;
                continue;
            }
            if let Some(end) = match_prefixed_code(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_masked_card(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_mid_masked_card_or_phone(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_parenthesized_phone(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_dotted_phone(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            if let Some(end) = match_long_number_or_phone(input, i) {
                let matched = &input[i..end];
                out.push_str(&self.id_placeholder(matched));
                i = end;
                continue;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }
}

pub fn redact_template(req: RedactRequest) -> Report {
    match redact_inner(req) {
        Ok(report) => report,
        Err(fail) => fail.into_report(),
    }
}

/// Redacts a vaulted source entirely in memory without creating plaintext files in `%TEMP%`/`/tmp`.
pub(crate) fn redact_vault_source_in_memory(
    vault: &Path,
    source_id: &str,
    redact_terms: Vec<String>,
    auth: &AuthInput,
) -> Report {
    match redact_vault_source_in_memory_inner(vault, source_id, redact_terms, auth) {
        Ok(report) => report,
        Err(fail) => fail.into_report(),
    }
}

struct RedactedPayload {
    kind: InputKind,
    final_output: String,
    shifted_lines: Vec<usize>,
    counts: RedactionCounts,
}

fn redact_loaded(loaded: &LoadedInput, redact_terms: Vec<String>) -> Result<RedactedPayload, Fail> {
    let kind = detect_kind(&loaded.bytes, loaded.media_type.as_deref());
    let mut redactor = Redactor::new(redact_terms);
    let (body_text, redacted_lines) = match kind {
        InputKind::Pdf => redact_pdf(&loaded.bytes, &mut redactor)?,
        InputKind::Html => {
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let decoded = if allow_non_utf8 {
                crate::html_dom::decode_html_bytes_general(&loaded.bytes)
            } else {
                super::html::decode_html_bytes(&loaded.bytes, false)
            };
            let (text, _) = decoded.ok_or_else(|| {
                Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                    .extra("read_only", json!(true))
                    .extra("output_written", json!(false))
            })?;
            redact_html(&text, &mut redactor)
        }
        InputKind::Email => redact_email(&loaded.bytes, &mut redactor)?,
        InputKind::Xlsx => redact_xlsx(&loaded.bytes, &mut redactor)?,
        InputKind::Xml => redact_xml(&loaded.bytes, &mut redactor)?,
        InputKind::Text => {
            let is_csv = loaded
                .media_type
                .as_deref()
                .is_some_and(|m| m.to_ascii_lowercase().starts_with("text/csv"));
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let text: Cow<'_, str> = match std::str::from_utf8(&loaded.bytes) {
                Ok(s) => Cow::Borrowed(s.strip_prefix('\u{feff}').unwrap_or(s)),
                Err(_) if is_csv => {
                    if looks_like_binary_non_text(&loaded.bytes) {
                        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                            .extra("read_only", json!(true))
                            .extra("output_written", json!(false)));
                    }
                    let (decoded, _) =
                        super::csv_ingest::statement::decode_csv_bytes(&loaded.bytes);
                    Cow::Owned(decoded)
                }
                Err(_) if allow_non_utf8 => {
                    let Some((decoded, _)) =
                        crate::html_dom::decode_html_bytes_general(&loaded.bytes)
                    else {
                        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                            .extra("read_only", json!(true))
                            .extra("output_written", json!(false)));
                    };
                    Cow::Owned(decoded)
                }
                Err(_) => {
                    return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                        .extra("read_only", json!(true))
                        .extra("output_written", json!(false)));
                }
            };
            redact_plain_text(&text, &mut redactor)
        }
    };
    let (header, header_lines) = format_header(kind);
    let final_output = format!("{header}{body_text}");
    let shifted_lines: Vec<usize> = redacted_lines
        .into_iter()
        .map(|ln| ln + header_lines)
        .collect();
    Ok(RedactedPayload {
        kind,
        final_output,
        shifted_lines,
        counts: redactor.counts,
    })
}

fn redaction_report_body(
    loaded: &LoadedInput,
    payload: &RedactedPayload,
) -> serde_json::Map<String, Value> {
    let total_redactions = payload.counts.total_redactions();
    let mut body = honesty("Redacted");
    body.insert("slice".into(), json!("M4-real"));
    body.insert("read_only".into(), json!(true));
    body.insert("new_effect".into(), json!(false));
    body.insert("input_mode".into(), json!(loaded.input_mode));
    body.insert("input_kind".into(), json!(payload.kind.as_str()));
    body.insert("redaction_rules".into(), json!(REDACTION_RULES_VERSION));
    body.insert("manual_review_required".into(), json!(true));
    body.insert(
        "counts".into(),
        json!({
            "custom_terms": payload.counts.custom_terms,
            "header_fields": payload.counts.header_fields,
            "emails": payload.counts.emails,
            "urls_and_ips": payload.counts.urls_and_ips,
            "identifiers": payload.counts.identifiers,
            "amounts": payload.counts.amounts,
            "dates": payload.counts.dates,
            "stripped_scripts": payload.counts.stripped_scripts,
            "stripped_styles": payload.counts.stripped_styles,
            "stripped_comments": payload.counts.stripped_comments,
            "total_redactions": total_redactions,
        }),
    );
    body.insert("redacted_lines".into(), json!(payload.shifted_lines));
    if let Some(ref sid) = loaded.source_id {
        body.insert("source_id".into(), json!(sid));
    }
    if let Some(version) = loaded.vault_format {
        body.insert("vault_format".into(), json!(version));
        apply_format_honesty(&mut body, version, loaded.protection);
    } else {
        body.insert("synthetic_only".into(), json!(false));
    }
    body
}

fn redact_vault_source_in_memory_inner(
    vault: &Path,
    source_id: &str,
    redact_terms: Vec<String>,
    auth: &AuthInput,
) -> Result<Report, Fail> {
    for term in &redact_terms {
        if term.trim().is_empty() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "empty_redact_term"));
        }
    }
    if !is_prefixed_id(source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    let loaded = load_vault_source(vault, source_id, auth)?;
    let preview_terms = redact_terms.clone();
    let payload = redact_loaded(&loaded, redact_terms)?;
    let preview_html = build_redacted_preview_html(&loaded, payload.kind, &preview_terms);
    let mut body = redaction_report_body(&loaded, &payload);
    body.insert(
        "total_redactions".into(),
        json!(payload.counts.total_redactions()),
    );
    body.insert("redacted_text".into(), json!(payload.final_output));
    if let Some(html) = preview_html {
        body.insert("preview_html".into(), json!(html));
    }
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn redact_inner(req: RedactRequest) -> Result<Report, Fail> {
    for term in &req.redact_terms {
        if term.trim().is_empty() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "empty_redact_term"));
        }
    }
    let loaded = match (&req.source, &req.vault, &req.source_id) {
        (Some(source), None, None) => {
            check_external_output(&req.out)?;
            load_external_source(source)?
        }
        (None, Some(vault), Some(source_id)) => {
            if !is_prefixed_id(source_id, "src_") {
                return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
            }
            check_vault_output(vault, &req.out)?;
            load_vault_source(vault, source_id, &req.auth)?
        }
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return Err(Fail::new(EXIT_USAGE, "Usage", "redact_conflicting_inputs"));
        }
        _ => {
            return Err(Fail::new(EXIT_USAGE, "Usage", "redact_required_flags"));
        }
    };

    let payload = redact_loaded(&loaded, req.redact_terms)?;
    write_new(&req.out, payload.final_output.as_bytes())?;

    let mut body = redaction_report_body(&loaded, &payload);
    body.insert("output".into(), json!(req.out.display().to_string()));
    body.insert("output_written".into(), json!(true));
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn format_header(kind: InputKind) -> (String, usize) {
    match kind {
        InputKind::Html => (
            "<!--\n=== SUBVAULT REDACTED TEMPLATE — REVIEW MANUALLY BEFORE SHARING ===\ninput_kind: html\nredaction_rules: redact-template-1\nwarning: Automated redaction is best-effort. Manually inspect every line before sharing.\n=== END HEADER ===\n-->\n".to_string(),
            7,
        ),
        InputKind::Pdf
        | InputKind::Email
        | InputKind::Xlsx
        | InputKind::Xml
        | InputKind::Text => (
            format!(
                "=== SUBVAULT REDACTED TEMPLATE — REVIEW MANUALLY BEFORE SHARING ===\n# input_kind: {}\n# redaction_rules: {REDACTION_RULES_VERSION}\n# warning: Automated redaction is best-effort. Manually inspect every line before sharing.\n=== END HEADER ===\n",
                kind.as_str()
            ),
            5,
        ),
    }
}

fn check_vault_output(vault: &Path, out: &Path) -> Result<(), Fail> {
    match super::place_output(vault, out) {
        super::Place::Create => Ok(()),
        super::Place::Inside => Err(reject("output_inside_vault")),
        super::Place::Unresolved(msg) => {
            Err(reject("output_unresolved").extra("os_error", json!(msg)))
        }
        super::Place::MissingParent => Err(reject("output_parent_missing")),
        super::Place::Exists => Err(reject("output_exists")),
    }
}

fn check_external_output(out: &Path) -> Result<(), Fail> {
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(reject("output_parent_missing"));
    }
    match fs::symlink_metadata(out) {
        Ok(_) => Err(reject("output_exists")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(reject("output_unresolved").extra("os_error", json!(err.to_string()))),
    }
}

fn load_external_source(path: &Path) -> Result<LoadedInput, Fail> {
    let meta = fs::metadata(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            reject("source_missing")
        } else {
            io_fail(err, "redact_stat")
        }
    })?;
    if !meta.is_file() {
        return Err(reject("source_not_a_file"));
    }
    if meta.len() == 0 {
        return Err(reject("empty_source"));
    }
    if meta.len() > MAX_REDACT_BYTES {
        return Err(reject("over_input_budget").extra("limit", json!(MAX_REDACT_BYTES)));
    }
    let file = File::open(path).map_err(|err| io_fail(err, "redact_read"))?;
    let mut bytes = Vec::new();
    file.take(MAX_REDACT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| io_fail(err, "redact_read"))?;
    if bytes.len() as u64 > MAX_REDACT_BYTES {
        return Err(reject("over_input_budget").extra("limit", json!(MAX_REDACT_BYTES)));
    }
    let media_type = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .and_then(|ext| match ext.as_str() {
            "pdf" => Some("application/pdf".to_string()),
            "html" | "htm" => Some("text/html".to_string()),
            "eml" => Some(super::html::EML_MEDIA_TYPE.to_string()),
            "mhtml" | "mht" => Some(super::html::MHTML_MEDIA_TYPE.to_string()),
            "xlsx" | "xls" => Some(super::csv_ingest::XLSX_MEDIA_TYPE.to_string()),
            "xml" => Some("application/xml".to_string()),
            "csv" => Some("text/csv".to_string()),
            "txt" => Some("text/plain".to_string()),
            _ => None,
        });
    Ok(LoadedInput {
        bytes,
        media_type,
        input_mode: "external_file",
        source_id: None,
        vault_format: None,
        protection: None,
    })
}

fn load_vault_source(vault: &Path, source_id: &str, auth: &AuthInput) -> Result<LoadedInput, Fail> {
    let (conn, version, protection, cipher) = super::open_readonly_unlocked(vault, auth)?;
    let source = store::source_by_id_with_cipher(&conn, source_id, &cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| reject("unknown_source"))?;
    let object = store::object_by_id_with_cipher(&conn, &source.object_id, &cipher)
        .map_err(|err| unseen_db(err, "object_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_row_missing")
                .extra("new_effect", json!(false))
        })?;
    let (obj_facts, payload) = facts::read_and_verify_object(
        vault,
        &object.object_id,
        Some(&object.relpath),
        &source.content_sha256,
        source.byte_length,
        &cipher,
    );
    super::hosted_facts_ok(&obj_facts)?;
    let Some(bytes) = payload else {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "hash_mismatch")
                .extra("new_effect", json!(false)),
        );
    };
    Ok(LoadedInput {
        bytes,
        media_type: Some(source.media_type),
        input_mode: "vault_source",
        source_id: Some(source.source_id),
        vault_format: Some(version),
        protection,
    })
}

fn looks_like_binary_non_text(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"%PDF-")
    {
        return true;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    bytes.iter().take(4096).any(|&b| b == 0)
}

fn detect_kind(bytes: &[u8], media_type: Option<&str>) -> InputKind {
    let mt_low = media_type.map(|m| m.to_ascii_lowercase());
    if bytes.starts_with(b"%PDF-")
        || mt_low
            .as_deref()
            .is_some_and(|m| m.starts_with("application/pdf"))
    {
        return InputKind::Pdf;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.contains("spreadsheetml") || m.contains("ms-excel"))
        || super::csv_ingest::xlsx::has_ole2_signature(bytes)
    {
        return InputKind::Xlsx;
    }
    if super::csv_ingest::xlsx::has_zip_signature(bytes) {
        let insp = super::csv_ingest::xlsx::inspect_zip(bytes);
        if insp.kind == super::csv_ingest::xlsx::ZipKind::XlsxWorkbook {
            return InputKind::Xlsx;
        }
    }
    if mt_low.as_deref().is_some_and(|m| {
        m.starts_with("message/rfc822")
            || m.starts_with("multipart/related")
            || m.contains("mimearchive")
    }) || crate::mime::looks_like_eml_or_mhtml(bytes).is_some()
    {
        return InputKind::Email;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.starts_with("text/html"))
    {
        return InputKind::Html;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.starts_with("application/xml") || m.starts_with("text/xml"))
    {
        return InputKind::Xml;
    }
    let decoded_probe: Option<Cow<'_, str>> = match std::str::from_utf8(bytes) {
        Ok(s) => Some(Cow::Borrowed(s.strip_prefix('\u{feff}').unwrap_or(s))),
        Err(_) => crate::html_dom::decode_html_bytes_general(bytes).map(|(s, _)| Cow::Owned(s)),
    };
    if let Some(text) = decoded_probe {
        let probe: String = text.trim_start().chars().take(512).collect();
        let lower = probe.to_ascii_lowercase();
        if (lower.starts_with("<?xml")
            && !lower.contains("<!doctype html")
            && !lower.contains("<html"))
            || probe.starts_with("<EInvoice")
            || probe.contains("<EInvoice")
            || probe.contains("<TaxSupervisionInfo")
        {
            return InputKind::Xml;
        }
        if lower.starts_with("<!doctype html")
            || lower.starts_with("<html")
            || lower.starts_with("<table")
            || lower.starts_with("<body")
            || lower.starts_with("<div")
            || lower.starts_with("<tr")
            || lower.starts_with("<p>")
            || lower.contains("<table")
            || lower.contains("<html")
        {
            return InputKind::Html;
        }
    }
    InputKind::Text
}

fn redact_email(bytes: &[u8], redactor: &mut Redactor) -> Result<(String, Vec<usize>), Fail> {
    let Some(parsed) = crate::mime::parse_email_or_mhtml(bytes) else {
        return Err(reject("email_redaction_unsupported"));
    };
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut line_no = 0usize;

    let has_any_header = parsed.headers.from.is_some()
        || parsed.headers.to.is_some()
        || parsed.headers.delivered_to.is_some()
        || parsed.headers.subject.is_some()
        || parsed.headers.date.is_some();

    if has_any_header {
        line_no += 1;
        out.push_str("--- EMAIL HEADERS ---\n");
        // Always redact full From/To/Delivered-To header values so personal display names &
        // email addresses never leak, even on forwarded personal receipts.
        for (label, val_opt) in [
            ("From", parsed.headers.from.as_deref()),
            ("To", parsed.headers.to.as_deref()),
            ("Delivered-To", parsed.headers.delivered_to.as_deref()),
        ] {
            if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                line_no += 1;
                let ph = redactor.field_placeholder(val);
                out.push_str(&format!("{label}: {ph}\n"));
                redacted_lines.push(line_no);
            }
        }
        for (label, val_opt) in [
            ("Subject", parsed.headers.subject.as_deref()),
            ("Date", parsed.headers.date.as_deref()),
        ] {
            if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                line_no += 1;
                let (redacted, changed) = redactor.redact_line(&format!("{label}: {val}"));
                if changed {
                    redacted_lines.push(line_no);
                }
                out.push_str(&redacted);
                out.push('\n');
            }
        }
    }

    line_no += 1;
    out.push_str("--- EMAIL BODY ---\n");
    let body_lines: Vec<String> = if let Some(ref html) = parsed.html_body {
        let visible = crate::html_dom::extract_visible_text_lines(html);
        if !visible.is_empty() {
            visible
        } else if let Some(ref plain) = parsed.text_body {
            plain
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .split('\n')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            Vec::new()
        }
    } else if let Some(ref plain) = parsed.text_body {
        plain
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .split('\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    for line in body_lines {
        line_no += 1;
        let (redacted, changed) = redactor.redact_line(&line);
        if changed {
            redacted_lines.push(line_no);
        }
        out.push_str(&redacted);
        out.push('\n');
    }

    if parsed.has_pdf_attachment {
        // Omit attachment filename & binary payload so personal filenames and base64 blobs never leak.
        out.push_str("# attachments: pdf_attachment_omitted\n");
    }

    Ok((out, redacted_lines))
}

fn is_xlsx_sensitive_col_header(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('\u{feff}');
    if is_sensitive_label(trimmed) {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(
        compact.as_str(),
        "交易单号"
            | "商户单号"
            | "商家订单号"
            | "对方账号"
            | "备注"
            | "买家备注"
            | "收款方账号"
            | "付款方账号"
    ) || matches!(
        low.as_str(),
        "order id"
            | "order number"
            | "transaction id"
            | "reference"
            | "memo"
            | "note"
            | "notes"
            | "remark"
            | "remarks"
    )
}

fn is_xlsx_amount_col_header(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('\u{feff}');
    let low = trimmed.to_ascii_lowercase();
    let base_low = low.split(['(', '[']).next().unwrap_or(&low).trim();
    trimmed.contains("金额")
        || trimmed.contains("实付")
        || trimmed.contains("余额")
        || trimmed.contains("单价")
        || trimmed.contains("税额")
        || matches!(
            base_low,
            "amount"
                | "total"
                | "total amount"
                | "amount paid"
                | "debit"
                | "credit"
                | "balance"
                | "price"
                | "fee"
                | "tax"
                | "gross"
                | "net"
        )
}

fn redact_bare_amount_cell(cell: &str, redactor: &mut Redactor) -> (String, bool) {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return (String::new(), false);
    }
    let before = redactor.counts.total_redactions();
    let inline = redactor.redact_inline_only(trimmed);
    if redactor.counts.total_redactions() > before {
        return (inline, true);
    }
    let stripped_sign = trimmed
        .strip_prefix(['-', '+', '\u{2212}'])
        .unwrap_or(trimmed);
    let sign = &trimmed[..trimmed.len() - stripped_sign.len()];
    let inner = stripped_sign
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(stripped_sign)
        .trim();
    if crate::real_extract::normalize_amount_text(inner).is_some() {
        let ph = redactor.amount_placeholder(inner);
        let rendered = if stripped_sign.starts_with('(') && stripped_sign.ends_with(')') {
            format!("{sign}({ph})")
        } else {
            format!("{sign}{ph}")
        };
        return (rendered, true);
    }
    (inline, false)
}

fn redact_xlsx(bytes: &[u8], redactor: &mut Redactor) -> Result<(String, Vec<usize>), Fail> {
    let rows = super::csv_ingest::xlsx::parse_xlsx_rows(bytes).map_err(|reason| {
        reject("xlsx_redaction_unsupported").extra("xlsx_reason", json!(reason))
    })?;
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut sensitive_cols: Vec<usize> = Vec::new();
    let mut amount_cols: Vec<usize> = Vec::new();
    let mut header_seen = false;

    for (row_idx, row) in rows.iter().enumerate() {
        let line_no = row_idx + 1;
        // Detect the tabular header row once (row with >= 3 non-empty cells containing an amount
        // or date/sensitive column header) so subsequent rows redact bare amounts & PII columns.
        if !header_seen && row.len() >= 3 {
            let has_amt = row.iter().any(|c| is_xlsx_amount_col_header(c));
            let has_meta = row.iter().any(|c| {
                is_xlsx_sensitive_col_header(c)
                    || c.contains("时间")
                    || c.contains("日期")
                    || c.to_ascii_lowercase().contains("date")
            });
            if has_amt && has_meta {
                header_seen = true;
                for (ci, col) in row.iter().enumerate() {
                    if is_xlsx_sensitive_col_header(col) {
                        sensitive_cols.push(ci);
                    }
                    if is_xlsx_amount_col_header(col) {
                        amount_cols.push(ci);
                    }
                }
                let mut cells_out = Vec::with_capacity(row.len());
                let mut row_changed = false;
                for col in row {
                    let (r, ch) = redactor.redact_line(col);
                    row_changed |= ch;
                    cells_out.push(r);
                }
                if row_changed {
                    redacted_lines.push(line_no);
                }
                out.push_str(&cells_out.join(" | "));
                out.push('\n');
                continue;
            }
        }

        let mut cells_out = Vec::with_capacity(row.len());
        let mut row_changed = false;
        for (ci, cell) in row.iter().enumerate() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                cells_out.push(String::new());
                continue;
            }
            if header_seen && sensitive_cols.contains(&ci) {
                let after_terms = redactor.redact_custom_terms(trimmed);
                let replaced = if is_only_placeholders(&after_terms) {
                    after_terms
                } else {
                    redactor.field_placeholder(trimmed)
                };
                row_changed = true;
                cells_out.push(replaced);
            } else if header_seen && amount_cols.contains(&ci) {
                let (r, ch) = redact_bare_amount_cell(trimmed, redactor);
                row_changed |= ch;
                cells_out.push(r);
            } else {
                let (r, ch) = redactor.redact_line(trimmed);
                row_changed |= ch;
                cells_out.push(r);
            }
        }
        if row_changed {
            redacted_lines.push(line_no);
        }
        out.push_str(&cells_out.join(" | "));
        out.push('\n');
    }

    Ok((out, redacted_lines))
}

fn redact_xml(bytes: &[u8], redactor: &mut Redactor) -> Result<(String, Vec<usize>), Fail> {
    if let Some(fp) = super::csv_ingest::xlsx::parse_fapiao_xml(bytes) {
        let mut out = String::new();
        let mut redacted_lines = Vec::new();
        let mut line_no = 0usize;

        let mut push_redacted = |line: String, redactor: &mut Redactor| {
            line_no += 1;
            let (redacted, changed) = redactor.redact_line(&line);
            if changed {
                redacted_lines.push(line_no);
            }
            out.push_str(&redacted);
            out.push('\n');
        };

        if let Some(ref inv_type) = fp.invoice_type {
            push_redacted(format!("发票类型：{inv_type}"), redactor);
        }
        if let Some(ref inv_no) = fp.invoice_number {
            push_redacted(format!("发票号码：{inv_no}"), redactor);
        }
        if let Some(ref date) = fp.issue_date {
            push_redacted(format!("开票日期：{date}"), redactor);
        }
        if let Some(ref buyer) = fp.buyer_name {
            push_redacted(format!("购买方名称：{buyer}"), redactor);
        }
        if let Some(ref seller) = fp.seller_name {
            push_redacted(format!("销售方名称：{seller}"), redactor);
        }
        if let Some(ref cat) = fp.item_category {
            push_redacted(format!("商品类别：{cat}"), redactor);
        }
        for item in &fp.item_names {
            push_redacted(format!("项目名称：{item}"), redactor);
        }
        if let Some(ref amt) = fp.amount_text {
            let sign = if fp.is_credit_note { "-" } else { "" };
            push_redacted(format!("价税合计：{sign}¥{amt}"), redactor);
        }
        if let Some(ref remark) = fp.remark {
            let trimmed = remark.trim();
            if !trimmed.is_empty() {
                line_no += 1;
                let ph = redactor.field_placeholder(trimmed);
                out.push_str(&format!("备注：{ph}\n"));
                redacted_lines.push(line_no);
            }
        }
        return Ok((out, redacted_lines));
    }

    let Some((decoded, _)) = crate::html_dom::decode_html_bytes_general(bytes) else {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
            .extra("read_only", json!(true))
            .extra("output_written", json!(false)));
    };
    Ok(redact_html(&decoded, redactor))
}

fn redact_pdf(bytes: &[u8], redactor: &mut Redactor) -> Result<(String, Vec<usize>), Fail> {
    let pages = pdf_parse::extract_pages_for_redaction(bytes)
        .map_err(|reason| reject("pdf_redaction_unsupported").extra("pdf_reason", json!(reason)))?;
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut line_no = 0usize;
    for (page_num, lines) in pages {
        line_no += 1;
        out.push_str(&format!("--- PAGE {page_num} ---\n"));
        for line in lines {
            line_no += 1;
            let (redacted, changed) = redactor.redact_line(&line);
            if changed {
                redacted_lines.push(line_no);
            }
            out.push_str(&redacted);
            out.push('\n');
        }
    }
    Ok((out, redacted_lines))
}

fn redact_plain_text(text: &str, redactor: &mut Redactor) -> (String, Vec<usize>) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut redacted_lines = Vec::new();
    for (idx, line) in normalized.split('\n').enumerate() {
        let (redacted, changed) = redactor.redact_line(line);
        if changed {
            redacted_lines.push(idx + 1);
        }
        out.push_str(&redacted);
        out.push('\n');
    }
    if !normalized.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    (out, redacted_lines)
}

#[derive(Default)]
struct HtmlTableState {
    next_td_sensitive: bool,
    inherited_sensitive: bool,
    sensitive_td_saw_text: bool,
    pending_inline_label: bool,
    cell_mode: HtmlCellMode,
}

#[derive(Default)]
enum HtmlCellMode {
    #[default]
    None,
    CapturingLabel(String),
    SensitiveTd,
}

fn redact_sensitive_html_text(
    decoded: &str,
    redactor: &mut Redactor,
    prefer_inline_placeholder: bool,
) -> String {
    if decoded.trim().is_empty() {
        return decoded.to_string();
    }
    let trimmed = decoded.trim();
    let lead_len = decoded.len() - decoded.trim_start().len();
    let trail_start = decoded.trim_end().len();
    let lead = &decoded[..lead_len];
    let trail = &decoded[trail_start..];
    let after_terms = redactor.redact_custom_terms(trimmed);
    if is_only_placeholders(&after_terms) {
        return format!("{lead}{after_terms}{trail}");
    }
    if prefer_inline_placeholder {
        let after_inline = redactor.redact_inline_patterns(&after_terms);
        if is_only_placeholders(&after_inline) {
            return format!("{lead}{after_inline}{trail}");
        }
    }
    let ph = redactor.field_placeholder(trimmed);
    format!("{lead}{ph}{trail}")
}

fn is_standalone_inline_sensitive_label(decoded: &str) -> bool {
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return false;
    }
    let ends_colon = trimmed.ends_with(':') || trimmed.ends_with('：');
    ends_colon && is_sensitive_label(trimmed)
}

fn redact_html(html: &str, redactor: &mut Redactor) -> (String, Vec<usize>) {
    let normalized = html.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut i = 0usize;
    let bytes = normalized.as_bytes();
    let mut table_stack = vec![HtmlTableState::default()];
    while i < bytes.len() {
        if normalized[i..].starts_with("<!--") {
            if let Some(rel_end) = normalized[i + 4..].find("-->") {
                redactor.counts.stripped_comments += 1;
                i = i + 4 + rel_end + 3;
                continue;
            } else {
                redactor.counts.stripped_comments += 1;
                break;
            }
        }
        if bytes[i] == b'<' {
            if let Some(end_tag) = find_tag_end(&normalized, i) {
                let tag = &normalized[i..end_tag];
                let (is_closing, is_self_closing, lower_name) = html_tag_info(tag);
                if !is_closing && lower_name == "script" {
                    redactor.counts.stripped_scripts += 1;
                    out.push_str("<!-- [STRIPPED_SCRIPT] -->");
                    i = skip_until_closing_tag(&normalized, end_tag, "script");
                    continue;
                }
                if !is_closing && lower_name == "style" {
                    redactor.counts.stripped_styles += 1;
                    out.push_str("<!-- [STRIPPED_STYLE] -->");
                    i = skip_until_closing_tag(&normalized, end_tag, "style");
                    continue;
                }
                update_html_table_state(&mut table_stack, is_closing, is_self_closing, &lower_name);
                out.push_str(&sanitize_html_tag(tag, redactor));
                i = end_tag;
                continue;
            } else {
                out.push_str("&lt;");
                i += 1;
                continue;
            }
        }
        // Text node until next `<`
        let next_lt = normalized[i..]
            .find('<')
            .map(|rel| i + rel)
            .unwrap_or(normalized.len());
        let text_seg = &normalized[i..next_lt];
        let decoded = html_escape::decode_html_entities(text_seg);
        let state = table_stack.last_mut().expect("table_stack is non-empty");
        if state.inherited_sensitive || matches!(state.cell_mode, HtmlCellMode::SensitiveTd) {
            if !decoded.trim().is_empty() {
                state.sensitive_td_saw_text = true;
            }
            let redacted = redact_sensitive_html_text(&decoded, redactor, false);
            out.push_str(&escape_html_text(&redacted));
        } else if state.pending_inline_label && !decoded.trim().is_empty() {
            state.pending_inline_label = false;
            let redacted = redact_sensitive_html_text(&decoded, redactor, true);
            out.push_str(&escape_html_text(&redacted));
        } else {
            if is_standalone_inline_sensitive_label(&decoded) {
                state.pending_inline_label = true;
            }
            match &mut state.cell_mode {
                HtmlCellMode::CapturingLabel(buf) => {
                    if buf.len() < 256 {
                        buf.push_str(&decoded);
                    }
                    let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                    out.push_str(&escape_html_text(&redacted_seg));
                }
                HtmlCellMode::None | HtmlCellMode::SensitiveTd => {
                    let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                    out.push_str(&escape_html_text(&redacted_seg));
                }
            }
        }
        i = next_lt;
    }
    let redacted_lines: Vec<usize> = out
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            line.contains("[REDACTED_")
                || line.contains("[AMOUNT_")
                || line.contains("[DATE_")
                || line.contains("[STRIPPED_")
        })
        .map(|(idx, _)| idx + 1)
        .collect();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    (out, redacted_lines)
}

fn update_html_table_state(
    table_stack: &mut Vec<HtmlTableState>,
    is_closing: bool,
    is_self_closing: bool,
    lower_name: &str,
) {
    if matches!(
        lower_name,
        "br" | "div" | "p" | "tr" | "td" | "th" | "li" | "table" | "hr"
    ) {
        if let Some(top) = table_stack.last_mut() {
            top.pending_inline_label = false;
        }
    }
    match (is_closing, lower_name) {
        (false, "table") if !is_self_closing => {
            let child_inherited = if let Some(top) = table_stack.last_mut() {
                if matches!(top.cell_mode, HtmlCellMode::CapturingLabel(_)) {
                    top.cell_mode = HtmlCellMode::None;
                }
                let sens =
                    top.inherited_sensitive || matches!(top.cell_mode, HtmlCellMode::SensitiveTd);
                if sens {
                    top.sensitive_td_saw_text = true;
                }
                sens
            } else {
                false
            };
            table_stack.push(HtmlTableState {
                inherited_sensitive: child_inherited,
                ..HtmlTableState::default()
            });
        }
        (true, "table") => {
            if table_stack.len() > 1 {
                table_stack.pop();
            } else if let Some(top) = table_stack.last_mut() {
                *top = HtmlTableState::default();
            }
        }
        (_, "tr") => {
            if let Some(top) = table_stack.last_mut() {
                top.cell_mode = HtmlCellMode::None;
                top.next_td_sensitive = false;
                top.sensitive_td_saw_text = false;
            }
        }
        (false, "th") => {
            if let Some(top) = table_stack.last_mut() {
                top.next_td_sensitive = false;
                top.sensitive_td_saw_text = false;
                top.cell_mode = if is_self_closing {
                    HtmlCellMode::None
                } else {
                    HtmlCellMode::CapturingLabel(String::new())
                };
            }
        }
        (false, "td") => {
            if let Some(top) = table_stack.last_mut() {
                if let HtmlCellMode::CapturingLabel(buf) = std::mem::take(&mut top.cell_mode) {
                    if is_sensitive_label(&buf) {
                        top.next_td_sensitive = true;
                    }
                }
                top.sensitive_td_saw_text = false;
                if is_self_closing {
                    top.cell_mode = HtmlCellMode::None;
                } else if top.next_td_sensitive {
                    top.next_td_sensitive = false;
                    top.cell_mode = HtmlCellMode::SensitiveTd;
                } else {
                    top.cell_mode = HtmlCellMode::CapturingLabel(String::new());
                }
            }
        }
        (true, "th" | "td") => {
            if let Some(top) = table_stack.last_mut() {
                let saw_text = top.sensitive_td_saw_text;
                top.sensitive_td_saw_text = false;
                top.next_td_sensitive = match std::mem::take(&mut top.cell_mode) {
                    HtmlCellMode::CapturingLabel(buf) => is_sensitive_label(&buf),
                    // Preserve sensitivity across empty gutter/spacer cells like `<td width="10"></td>`
                    HtmlCellMode::SensitiveTd => !saw_text,
                    HtmlCellMode::None => false,
                };
            }
        }
        _ => {}
    }
}

fn escape_html_text(s: &str) -> String {
    if !s.contains(['&', '<', '>']) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_html_attr(s: &str, quote_char: char) -> String {
    if !s.contains(['&', '<', '>', quote_char]) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quote_char == '"' => out.push_str("&quot;"),
            '\'' if quote_char == '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn find_tag_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn html_tag_info(tag: &str) -> (bool, bool, String) {
    let inner = tag.strip_prefix('<').unwrap_or(tag);
    let inner = inner.strip_suffix('>').unwrap_or(inner).trim();
    if inner.starts_with('!') || inner.starts_with('?') {
        return (false, false, String::new());
    }
    let (is_closing, rest) = if let Some(after_slash) = inner.strip_prefix('/') {
        (true, after_slash.trim_start())
    } else {
        (false, inner)
    };
    let is_self_closing = !is_closing && rest.ends_with('/');
    let name = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':')
        .collect::<String>()
        .to_ascii_lowercase();
    (is_closing, is_self_closing, name)
}

fn skip_until_closing_tag(s: &str, from: usize, tag_name: &str) -> usize {
    let lower = s[from..].to_ascii_lowercase();
    let needle = format!("</{tag_name}");
    if let Some(rel) = lower.find(&needle) {
        let abs = from + rel;
        if let Some(end) = s[abs..].find('>') {
            return abs + end + 1;
        }
    }
    s.len()
}

fn sanitize_html_tag(tag: &str, redactor: &mut Redactor) -> String {
    let inner = &tag[1..tag.len() - 1];
    let trimmed = inner.trim();
    if trimmed.starts_with('/') || trimmed.starts_with('!') || trimmed.starts_with('?') {
        return tag.to_string();
    }
    let self_closing = trimmed.ends_with('/');
    let body = if self_closing {
        trimmed[..trimmed.len() - 1].trim_end()
    } else {
        trimmed
    };
    let mut chars = body.char_indices();
    let mut name_end = body.len();
    for (idx, ch) in &mut chars {
        if ch.is_ascii_whitespace() {
            name_end = idx;
            break;
        }
    }
    let tag_name = &body[..name_end];
    let attr_str = body[name_end..].trim();
    if attr_str.is_empty() {
        return if self_closing {
            format!("<{tag_name} />")
        } else {
            format!("<{tag_name}>")
        };
    }

    let mut out = format!("<{tag_name}");
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let attr_name = &attr_str[name_start..i];
        let lower_attr = attr_name.to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let (raw_val, quote_char) =
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let q = bytes[i];
                    i += 1;
                    let v_start = i;
                    while i < bytes.len() && bytes[i] != q {
                        i += 1;
                    }
                    let val = &attr_str[v_start..i];
                    if i < bytes.len() {
                        i += 1;
                    }
                    (val, q as char)
                } else {
                    let v_start = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    (&attr_str[v_start..i], '"')
                };

            const SAFE_STRUCT_ATTRS: &[&str] = &[
                "colspan",
                "rowspan",
                "align",
                "valign",
                "scope",
                "role",
                "dir",
                "lang",
                "border",
                "cellpadding",
                "cellspacing",
            ];
            if SAFE_STRUCT_ATTRS.contains(&lower_attr.as_str()) {
                out.push_str(&format!(" {attr_name}={quote_char}{raw_val}{quote_char}"));
            } else if matches!(
                lower_attr.as_str(),
                "href"
                    | "src"
                    | "action"
                    | "poster"
                    | "cite"
                    | "srcset"
                    | "formaction"
                    | "xlink:href"
            ) {
                let ph = redactor.url_placeholder(raw_val);
                out.push_str(&format!(" {attr_name}={quote_char}{ph}{quote_char}"));
            } else if lower_attr == "style" {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_css_value(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            } else {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_inline_only(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            }
        } else if !attr_name.is_empty() {
            out.push(' ');
            out.push_str(attr_name);
        }
    }
    if self_closing {
        out.push_str(" />");
    } else {
        out.push('>');
    }
    out
}

const PREVIEW_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; form-action 'none'; base-uri 'none'";

const PREVIEW_CHROME_CSS: &str = r#"
html, body {
  margin: 0;
  padding: 0;
  background: #ffffff;
  color: #14171f;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
  line-height: 1.55;
  overflow-wrap: anywhere;
}
.sv-redact-doc-wrap {
  padding: 14px 16px 24px;
}
.sv-mail-hdr {
  margin: 0 0 14px;
  padding: 11px 13px;
  border-radius: 10px;
  background: #f8fafc;
  border: 1px solid #e2e8f0;
  font-size: 12.5px;
  color: #334155;
}
.sv-mail-hdr-row {
  display: flex;
  gap: 8px;
  margin: 3px 0;
  align-items: baseline;
  flex-wrap: wrap;
}
.sv-mail-hdr-k {
  font-weight: 700;
  color: #475569;
  min-width: 68px;
  flex-shrink: 0;
}
.sv-mail-hdr-v {
  flex: 1;
  min-width: 0;
  word-break: break-word;
}
.sv-mail-att-badge {
  display: inline-block;
  margin-top: 6px;
  padding: 2px 8px;
  border-radius: 999px;
  background: #fffbeb;
  border: 1px solid #fde68a;
  color: #92400e;
  font-size: 11.5px;
  font-weight: 600;
}
mark.sv-rp {
  display: inline !important;
  padding: 1px 5px !important;
  margin: 0 1px !important;
  border-radius: 4px !important;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace !important;
  font-size: 0.88em !important;
  font-weight: 600 !important;
  line-height: 1.35 !important;
  text-decoration: none !important;
  border: 1px solid transparent !important;
  white-space: nowrap !important;
}
mark.sv-rp-term { background: #ffe4e6 !important; color: #9f1239 !important; border-color: #fda4af !important; }
mark.sv-rp-field { background: #fef3c7 !important; color: #92400e !important; border-color: #fcd34d !important; }
mark.sv-rp-email { background: #dbeafe !important; color: #1e40af !important; border-color: #93c5fd !important; }
mark.sv-rp-id { background: #ede9fe !important; color: #5b21b6 !important; border-color: #c4b5fd !important; }
mark.sv-rp-amount { background: #d1fae5 !important; color: #065f46 !important; border-color: #6ee7b7 !important; }
mark.sv-rp-date { background: #e0f2fe !important; color: #075985 !important; border-color: #7dd3fc !important; }
mark.sv-rp-url { background: #f1f5f9 !important; color: #475569 !important; border-color: #cbd5e1 !important; }
.sv-img-ph {
  display: inline-block !important;
  padding: 2px 7px !important;
  margin: 2px !important;
  border-radius: 5px !important;
  background: #f1f5f9 !important;
  border: 1px dashed #cbd5e1 !important;
  color: #64748b !important;
  font-size: 11px !important;
  font-style: normal !important;
  line-height: 1.3 !important;
}
"#;

fn build_redacted_preview_html(
    loaded: &LoadedInput,
    kind: InputKind,
    redact_terms: &[String],
) -> Option<String> {
    let mut redactor = Redactor::new(redact_terms.to_vec());
    match kind {
        InputKind::Email => {
            let parsed = crate::mime::parse_email_or_mhtml(&loaded.bytes)?;
            let html_body = parsed.html_body.as_deref()?;
            if html_body.trim().is_empty() {
                return None;
            }
            let mut header_rows = String::new();
            for (label, val_opt) in [
                ("发件人", parsed.headers.from.as_deref()),
                ("收件人", parsed.headers.to.as_deref()),
                ("投递至", parsed.headers.delivered_to.as_deref()),
            ] {
                if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                    let ph = redactor.field_placeholder(val);
                    header_rows.push_str(&format!(
                        "<div class=\"sv-mail-hdr-row\"><span class=\"sv-mail-hdr-k\">{label}</span><span class=\"sv-mail-hdr-v\">{}</span></div>",
                        highlight_placeholders_html(&ph)
                    ));
                }
            }
            for (label, val_opt) in [
                ("主题", parsed.headers.subject.as_deref()),
                ("日期", parsed.headers.date.as_deref()),
            ] {
                if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                    let (redacted, _) = redactor.redact_line(val);
                    header_rows.push_str(&format!(
                        "<div class=\"sv-mail-hdr-row\"><span class=\"sv-mail-hdr-k\">{label}</span><span class=\"sv-mail-hdr-v\">{}</span></div>",
                        highlight_placeholders_html(&redacted)
                    ));
                }
            }
            if parsed.has_pdf_attachment {
                header_rows.push_str(
                    "<div class=\"sv-mail-att-badge\">含 PDF 附件（脱敏模板已省略原始附件）</div>",
                );
            }
            let header_block = if header_rows.is_empty() {
                String::new()
            } else {
                format!("<div class=\"sv-mail-hdr\">{header_rows}</div>")
            };
            let body_html = redact_html_visual(html_body, &mut redactor);
            Some(wrap_redacted_preview_doc(&header_block, &body_html))
        }
        InputKind::Html => {
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let decoded = if allow_non_utf8 {
                crate::html_dom::decode_html_bytes_general(&loaded.bytes)
            } else {
                super::html::decode_html_bytes(&loaded.bytes, false)
            };
            let (text, _) = decoded?;
            if text.trim().is_empty() {
                return None;
            }
            let body_html = redact_html_visual(&text, &mut redactor);
            Some(wrap_redacted_preview_doc("", &body_html))
        }
        InputKind::Pdf | InputKind::Xlsx | InputKind::Xml | InputKind::Text => None,
    }
}

fn wrap_redacted_preview_doc(header_block: &str, body_html: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{PREVIEW_CSP}\"><style>{PREVIEW_CHROME_CSS}</style></head><body><div class=\"sv-redact-doc-wrap\">{header_block}{body_html}</div></body></html>"
    )
}

fn redact_html_visual(html: &str, redactor: &mut Redactor) -> String {
    let normalized = html.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 256);
    let mut i = 0usize;
    let bytes = normalized.as_bytes();
    let mut table_stack = vec![HtmlTableState::default()];

    while i < bytes.len() {
        if normalized[i..].starts_with("<!--") {
            if let Some(rel_end) = normalized[i + 4..].find("-->") {
                i = i + 4 + rel_end + 3;
                continue;
            } else {
                break;
            }
        }
        if bytes[i] == b'<' {
            if let Some(end_tag) = find_tag_end(&normalized, i) {
                let tag = &normalized[i..end_tag];
                let (is_closing, is_self_closing, lower_name) = html_tag_info(tag);

                if matches!(
                    lower_name.as_str(),
                    "script" | "iframe" | "object" | "title" | "noscript" | "svg"
                ) {
                    if !is_closing && !is_self_closing {
                        i = skip_until_closing_tag(&normalized, end_tag, &lower_name);
                    } else {
                        i = end_tag;
                    }
                    continue;
                }
                if lower_name == "style" {
                    if !is_closing && !is_self_closing {
                        let close_pos = find_closing_tag_start(&normalized, end_tag, "style");
                        let (css_end, next_i) = match close_pos {
                            Some((c_start, after_close)) => (c_start, after_close),
                            None => (normalized.len(), normalized.len()),
                        };
                        let raw_css = &normalized[end_tag..css_end];
                        let safe_css = sanitize_css_for_redacted_preview(raw_css, redactor);
                        if !safe_css.trim().is_empty() {
                            out.push_str("<style>");
                            out.push_str(&safe_css);
                            out.push_str("</style>");
                        }
                        i = next_i;
                    } else {
                        i = end_tag;
                    }
                    continue;
                }
                // Strip outer document wrapper / unsafe head tags so we emit one clean document.
                if lower_name.is_empty()
                    || matches!(
                        lower_name.as_str(),
                        "html" | "head" | "body" | "meta" | "link" | "base" | "embed"
                    )
                {
                    i = end_tag;
                    continue;
                }
                if lower_name == "img" && !is_closing {
                    out.push_str(&render_redacted_img_placeholder(tag, redactor));
                    i = end_tag;
                    continue;
                }
                update_html_table_state(&mut table_stack, is_closing, is_self_closing, &lower_name);
                out.push_str(&sanitize_visual_html_tag(tag, redactor));
                i = end_tag;
                continue;
            } else {
                out.push_str("&lt;");
                i += 1;
                continue;
            }
        }
        let next_lt = normalized[i..]
            .find('<')
            .map(|rel| i + rel)
            .unwrap_or(normalized.len());
        let text_seg = &normalized[i..next_lt];
        let decoded = html_escape::decode_html_entities(text_seg);
        let state = table_stack.last_mut().expect("table_stack is non-empty");
        let redacted =
            if state.inherited_sensitive || matches!(state.cell_mode, HtmlCellMode::SensitiveTd) {
                if !decoded.trim().is_empty() {
                    state.sensitive_td_saw_text = true;
                }
                redact_sensitive_html_text(&decoded, redactor, false)
            } else if state.pending_inline_label && !decoded.trim().is_empty() {
                state.pending_inline_label = false;
                redact_sensitive_html_text(&decoded, redactor, true)
            } else {
                if is_standalone_inline_sensitive_label(&decoded) {
                    state.pending_inline_label = true;
                }
                match &mut state.cell_mode {
                    HtmlCellMode::CapturingLabel(buf) => {
                        if buf.len() < 256 {
                            buf.push_str(&decoded);
                        }
                        let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                        redacted_seg
                    }
                    HtmlCellMode::None | HtmlCellMode::SensitiveTd => {
                        let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                        redacted_seg
                    }
                }
            };
        out.push_str(&highlight_placeholders_html(&redacted));
        i = next_lt;
    }
    out
}

fn find_closing_tag_start(s: &str, from: usize, tag_name: &str) -> Option<(usize, usize)> {
    let lower = s[from..].to_ascii_lowercase();
    let needle = format!("</{tag_name}");
    let rel = lower.find(&needle)?;
    let abs = from + rel;
    let end = s[abs..].find('>').map(|r| abs + r + 1).unwrap_or(s.len());
    Some((abs, end))
}

fn sanitize_css_for_redacted_preview(css: &str, redactor: &mut Redactor) -> String {
    let mut scrubbed = strip_css_at_imports(css);
    scrubbed = strip_css_fn_call(&scrubbed, "url(", "none");
    scrubbed = strip_css_fn_call(&scrubbed, "expression(", "0");
    let cleaned = redactor.redact_css_value(&scrubbed);
    cleaned.replace("</", "<\\/")
}

fn strip_css_at_imports(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes
            .get(i..i + 7)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"@import"))
        {
            i += 7;
            while i < bytes.len() && bytes[i] != b';' && bytes[i] != b'\n' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b';' {
                i += 1;
            }
            continue;
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_css_fn_call(css: &str, prefix_lower: &str, replacement: &str) -> String {
    let bytes = css.as_bytes();
    let needle = prefix_lower.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes
            .get(i..i + needle.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(needle))
        {
            i += needle.len();
            let mut depth = 1usize;
            let mut quote: Option<u8> = None;
            while i < bytes.len() && depth > 0 {
                let b = bytes[i];
                if let Some(q) = quote {
                    if b == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'(' {
                    depth += 1;
                } else if b == b')' {
                    depth -= 1;
                }
                i += 1;
            }
            out.push_str(replacement);
            continue;
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn render_redacted_img_placeholder(tag: &str, redactor: &mut Redactor) -> String {
    let inner = &tag[1..tag.len().saturating_sub(1)];
    let body = inner.trim().trim_end_matches('/').trim_end();
    let attr_str = body
        .find(char::is_whitespace)
        .map(|pos| body[pos..].trim())
        .unwrap_or("");
    let mut alt_text = String::new();
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ns = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = &attr_str[ns..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let val = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = &attr_str[vs..i];
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                &attr_str[vs..i]
            };
            if name.eq_ignore_ascii_case("alt") {
                let decoded = html_escape::decode_html_entities(val);
                let cleaned = redactor.redact_inline_only(decoded.trim());
                if !cleaned.is_empty() {
                    alt_text = cleaned;
                }
            }
        }
    }
    if alt_text.is_empty() {
        "<span class=\"sv-img-ph\">[图片已隐藏]</span>".to_string()
    } else {
        format!(
            "<span class=\"sv-img-ph\">[图片已隐藏: {}]</span>",
            highlight_placeholders_html(&alt_text)
        )
    }
}

fn sanitize_visual_html_tag(tag: &str, redactor: &mut Redactor) -> String {
    let inner = &tag[1..tag.len() - 1];
    let trimmed = inner.trim();
    if trimmed.starts_with('/') || trimmed.starts_with('!') || trimmed.starts_with('?') {
        return tag.to_string();
    }
    let self_closing = trimmed.ends_with('/');
    let body = if self_closing {
        trimmed[..trimmed.len() - 1].trim_end()
    } else {
        trimmed
    };
    let name_end = body
        .char_indices()
        .find(|(_, ch)| ch.is_ascii_whitespace())
        .map(|(idx, _)| idx)
        .unwrap_or(body.len());
    let tag_name = &body[..name_end];
    let attr_str = body[name_end..].trim();
    if attr_str.is_empty() {
        return if self_closing {
            format!("<{tag_name} />")
        } else {
            format!("<{tag_name}>")
        };
    }

    let mut out = format!("<{tag_name}");
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let attr_name = &attr_str[name_start..i];
        let lower_attr = attr_name.to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let (raw_val, quote_char) =
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let q = bytes[i];
                    i += 1;
                    let v_start = i;
                    while i < bytes.len() && bytes[i] != q {
                        i += 1;
                    }
                    let val = &attr_str[v_start..i];
                    if i < bytes.len() {
                        i += 1;
                    }
                    (val, q as char)
                } else {
                    let v_start = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    (&attr_str[v_start..i], '"')
                };

            // Drop inline event handlers and navigable/network attributes in visual preview.
            if lower_attr.starts_with("on")
                || matches!(
                    lower_attr.as_str(),
                    "href"
                        | "src"
                        | "action"
                        | "poster"
                        | "cite"
                        | "srcset"
                        | "formaction"
                        | "xlink:href"
                        | "background"
                )
            {
                continue;
            }
            if lower_attr == "style" {
                let decoded_style = html_escape::decode_html_entities(raw_val);
                let safe_style = sanitize_css_for_redacted_preview(&decoded_style, redactor);
                let escaped = escape_html_attr(&safe_style, quote_char);
                out.push_str(&format!(" style={quote_char}{escaped}{quote_char}"));
                continue;
            }
            const SAFE_VISUAL_ATTRS: &[&str] = &[
                "colspan",
                "rowspan",
                "align",
                "valign",
                "scope",
                "role",
                "dir",
                "lang",
                "border",
                "cellpadding",
                "cellspacing",
                "width",
                "height",
                "bgcolor",
                "class",
            ];
            if SAFE_VISUAL_ATTRS.contains(&lower_attr.as_str()) {
                let escaped = escape_html_attr(raw_val, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            } else {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_inline_only(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            }
        } else if !attr_name.is_empty() && !lower_attr.starts_with("on") {
            out.push(' ');
            out.push_str(attr_name);
        }
    }
    if self_closing {
        out.push_str(" />");
    } else {
        out.push('>');
    }
    out
}

fn highlight_placeholders_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 32);
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;
    while i < bytes.len() {
        if let Some(end) = skip_placeholder(s, i) {
            if i > plain_start {
                out.push_str(&escape_html_text(&s[plain_start..i]));
            }
            let token = &s[i..end];
            let cls = if token.starts_with("[REDACTED_TERM_") {
                "sv-rp-term"
            } else if token.starts_with("[REDACTED_FIELD_") {
                "sv-rp-field"
            } else if token.starts_with("[REDACTED_EMAIL_") {
                "sv-rp-email"
            } else if token.starts_with("[REDACTED_ID_") {
                "sv-rp-id"
            } else if token.starts_with("[AMOUNT_") {
                "sv-rp-amount"
            } else if token.starts_with("[DATE_") {
                "sv-rp-date"
            } else {
                "sv-rp-url"
            };
            out.push_str("<mark class=\"sv-rp ");
            out.push_str(cls);
            out.push_str("\">");
            out.push_str(&escape_html_text(token));
            out.push_str("</mark>");
            i = end;
            plain_start = end;
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    if plain_start < bytes.len() {
        out.push_str(&escape_html_text(&s[plain_start..]));
    }
    out
}

fn skip_placeholder(s: &str, start: usize) -> Option<usize> {
    if !s.as_bytes().get(start).is_some_and(|&b| b == b'[') {
        return None;
    }
    let tail = &s[start..];
    if !(tail.starts_with("[REDACTED_")
        || tail.starts_with("[AMOUNT_")
        || tail.starts_with("[DATE_")
        || tail.starts_with("[STRIPPED_"))
    {
        return None;
    }
    let end_rel = tail.find(']')?;
    Some(start + end_rel + 1)
}

fn is_only_placeholders(s: &str) -> bool {
    let mut i = 0;
    let bytes = s.as_bytes();
    let mut saw_any = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if let Some(end) = skip_placeholder(s, i) {
            saw_any = true;
            i = end;
            continue;
        }
        return false;
    }
    saw_any
}

fn replace_case_insensitive(
    input: &str,
    needle: &str,
    mut make_replacement: impl FnMut(&str) -> String,
) -> String {
    let lower_in = input.to_lowercase();
    let lower_needle = needle.to_lowercase();
    if lower_needle.is_empty() {
        return input.to_string();
    }
    // Map lowercase char indices back to original char boundaries safely for Unicode
    let in_chars: Vec<(usize, char)> = input.char_indices().collect();
    let needle_chars: Vec<char> = lower_needle.chars().collect();
    if needle_chars.is_empty() || in_chars.len() < needle_chars.len() {
        return input.to_string();
    }
    // Fast ASCII path when both are ASCII
    if input.is_ascii() && needle.is_ascii() {
        let mut out = String::with_capacity(input.len());
        let mut pos = 0usize;
        while let Some(rel) = lower_in[pos..].find(&lower_needle) {
            let abs = pos + rel;
            out.push_str(&input[pos..abs]);
            let end = abs + lower_needle.len();
            out.push_str(&make_replacement(&input[abs..end]));
            pos = end;
        }
        out.push_str(&input[pos..]);
        return out;
    }
    // General Unicode-safe case-insensitive scan
    let lower_chars: Vec<char> = input
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut out = String::with_capacity(input.len());
    let mut ci = 0usize;
    let n_len = needle_chars.len();
    while ci < in_chars.len() {
        if ci + n_len <= lower_chars.len() && lower_chars[ci..ci + n_len] == needle_chars[..] {
            let byte_start = in_chars[ci].0;
            let byte_end = if ci + n_len < in_chars.len() {
                in_chars[ci + n_len].0
            } else {
                input.len()
            };
            out.push_str(&make_replacement(&input[byte_start..byte_end]));
            ci += n_len;
        } else {
            out.push(in_chars[ci].1);
            ci += 1;
        }
    }
    out
}

const ASCII_SENSITIVE_LABELS: &[&str] = &[
    "billing address",
    "billing name",
    "account holder",
    "account email",
    "account name",
    "account id",
    "apple account",
    "your account",
    "customer email",
    "customer name",
    "payment method",
    "card ending in",
    "card ending",
    "cardholder",
    "billed to",
    "bill to",
    "ship to",
    "full name",
    "subscriber",
    "recipient",
    "telephone",
    "customer",
    "username",
    "member id",
    "user id",
    "account",
    "address",
    "street",
    "mobile",
    "tax id",
    "vat id",
    "email",
    "phone",
    "name",
    "city",
    "vat",
    "gst",
    "tin",
];

const CJK_SENSITIVE_LABELS: &[&str] = &[
    "购买方名称",
    "购方名称",
    "买方名称",
    "发票抬头",
    "抬头",
    "名称",
    "纳税人识别号",
    "税号",
    "统一社会信用代码",
    "地址、电话",
    "地址电话",
    "开户行及账号",
    "开户银行",
    "银行账号",
    "开票人",
    "收款人",
    "复核",
    "复核人",
    "身份证号",
    "身份证号码",
    "发票代码",
    "发票号码",
    "校验码",
    "机器编号",
    "订单号",
    "订单编号",
    "交易单号",
    "商户单号",
    "商家订单号",
    "流水号",
    "客户姓名",
    "账单地址",
    "付款方式",
    "收件人",
    "微信昵称",
    "微信号",
    "支付宝账户",
    "支付宝账号",
    "导出账户",
    "导出账号",
    "对方账号",
    "您的账号",
    "你的账号",
    "昵称",
    "姓名",
    "账户",
    "账号",
    "地址",
    "电话",
    "手机",
    "邮箱",
    "卡号",
];

fn is_sensitive_label_raw(raw_label: &str) -> bool {
    let trimmed = raw_label.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().all(|c| c.is_ascii() || c.is_whitespace()) {
        let mut norm = String::with_capacity(trimmed.len());
        let mut prev_ws = false;
        for ch in trimmed.chars() {
            if ch.is_whitespace() {
                if !prev_ws {
                    norm.push(' ');
                    prev_ws = true;
                }
            } else {
                norm.push(ch.to_ascii_lowercase());
                prev_ws = false;
            }
        }
        return ASCII_SENSITIVE_LABELS.contains(&norm.as_str());
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    CJK_SENSITIVE_LABELS.contains(&compact.as_str())
}

fn is_sensitive_label(cell_text: &str) -> bool {
    let stripped = cell_text
        .trim()
        .trim_end_matches(|c: char| matches!(c, ':' | '：') || c.is_whitespace());
    is_sensitive_label_raw(stripped)
}

fn skip_inline_spaces(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if matches!(ch, ' ' | '\t' | '\u{00A0}' | '\u{3000}') {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

fn match_url(s: &str, start: usize) -> Option<usize> {
    let tail = &s[start..];
    let lower = tail.to_ascii_lowercase();
    let matched_scheme = lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
        || (lower.starts_with("www.")
            && (start == 0 || !s.as_bytes()[start - 1].is_ascii_alphanumeric()));
    if !matched_scheme {
        return None;
    }
    let mut end = start;
    for (rel, ch) in tail.char_indices() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']') {
            break;
        }
        end = start + rel + ch.len_utf8();
    }
    while end > start && matches!(s.as_bytes()[end - 1], b'.' | b',' | b';' | b':') {
        end -= 1;
    }
    if end > start + 4 {
        Some(end)
    } else {
        None
    }
}

fn match_ipv4(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut i = start;
    for part in 0..4 {
        let d_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == d_start || i - d_start > 3 {
            return None;
        }
        let val: u16 = s[d_start..i].parse().ok()?;
        if val > 255 {
            return None;
        }
        if part < 3 {
            if bytes.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.') {
        return None;
    }
    Some(i)
}

fn match_email(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && is_email_local(bytes[start - 1]) {
        return None;
    }
    if !is_email_local_start(bytes[start]) {
        return None;
    }
    let mut i = start;
    while i < bytes.len() && is_email_local(bytes[i]) {
        i += 1;
    }
    if i == start || bytes.get(i) != Some(&b'@') {
        return None;
    }
    i += 1;
    let dom_start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'-')) {
        i += 1;
    }
    while i > dom_start && bytes[i - 1] == b'.' {
        i -= 1;
    }
    let domain = &s[dom_start..i];
    let dot = domain.rfind('.')?;
    let tld = &domain[dot + 1..];
    if dot == 0 || tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(i)
}

fn is_email_local_start(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'*')
}

fn is_email_local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-' | b'*')
}

fn match_date(s: &str, start: usize) -> Option<(usize, &'static str)> {
    const MONTHS: &[&str] = &[
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "jan",
        "feb",
        "mar",
        "apr",
        "jun",
        "jul",
        "aug",
        "sep",
        "sept",
        "oct",
        "nov",
        "dec",
    ];

    let bytes = s.as_bytes();
    let prev_alnum = start > 0 && bytes[start - 1].is_ascii_alphanumeric();
    if prev_alnum {
        return None;
    }

    // 1. ISO / dotted: YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD
    if start + 10 <= bytes.len()
        && bytes[start..start + 4].iter().all(u8::is_ascii_digit)
        && matches!(bytes[start + 4], b'-' | b'/' | b'.')
        && bytes[start + 5..start + 7].iter().all(u8::is_ascii_digit)
        && bytes[start + 7] == bytes[start + 4]
        && bytes[start + 8..start + 10].iter().all(u8::is_ascii_digit)
        && !bytes.get(start + 10).is_some_and(u8::is_ascii_alphanumeric)
    {
        let sep = bytes[start + 4];
        let dot_boundary_bad = sep == b'.'
            && ((start > 0 && bytes[start - 1] == b'.')
                || (bytes.get(start + 10) == Some(&b'.')
                    && bytes.get(start + 11).is_some_and(u8::is_ascii_digit)));
        if !dot_boundary_bad {
            if let (Ok(year), Ok(month), Ok(day)) = (
                s[start..start + 4].parse::<u16>(),
                s[start + 5..start + 7].parse::<u8>(),
                s[start + 8..start + 10].parse::<u8>(),
            ) {
                if (1900..=2100).contains(&year)
                    && (1..=12).contains(&month)
                    && (1..=31).contains(&day)
                {
                    return Some((start + 10, "ISO"));
                }
            }
        }
    }

    // 2. Chinese YYYY年MM月DD日
    if start + 4 <= bytes.len() && bytes[start..start + 4].iter().all(u8::is_ascii_digit) {
        let rest = &s[start + 4..];
        if let Some(after_y) = rest.strip_prefix('年') {
            let m_len = after_y.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=2).contains(&m_len) {
                if let Some(after_m) = after_y[m_len..].strip_prefix('月') {
                    let d_len = after_m.bytes().take_while(u8::is_ascii_digit).count();
                    if (1..=2).contains(&d_len) {
                        if let Some(after_d) = after_m[d_len..].strip_prefix('日') {
                            if let (Ok(year), Ok(month), Ok(day)) = (
                                s[start..start + 4].parse::<u16>(),
                                after_y[..m_len].parse::<u8>(),
                                after_m[..d_len].parse::<u8>(),
                            ) {
                                if (1900..=2100).contains(&year)
                                    && (1..=12).contains(&month)
                                    && (1..=31).contains(&day)
                                {
                                    let consumed = s.len() - start - after_d.len();
                                    return Some((start + consumed, "CJK"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Slash MM/DD/YYYY or DD/MM/YYYY
    if start + 8 <= bytes.len() && bytes[start].is_ascii_digit() {
        let mut p = start;
        let a_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if (1..=2).contains(&(p - a_start)) && bytes.get(p) == Some(&b'/') {
            p += 1;
            let b_start = p;
            while p < bytes.len() && bytes[p].is_ascii_digit() {
                p += 1;
            }
            if (1..=2).contains(&(p - b_start)) && bytes.get(p) == Some(&b'/') {
                p += 1;
                let y_start = p;
                while p < bytes.len() && bytes[p].is_ascii_digit() {
                    p += 1;
                }
                if p - y_start == 4 && !bytes.get(p).is_some_and(u8::is_ascii_alphanumeric) {
                    if let (Ok(a), Ok(b), Ok(year)) = (
                        s[a_start..b_start - 1].parse::<u8>(),
                        s[b_start..y_start - 1].parse::<u8>(),
                        s[y_start..p].parse::<u16>(),
                    ) {
                        if (1900..=2100).contains(&year)
                            && (1..=31).contains(&a)
                            && (1..=31).contains(&b)
                            && (a <= 12 || b <= 12)
                        {
                            return Some((p, "SLASH"));
                        }
                    }
                }
            }
        }
    }

    let tail = &s[start..];

    // 4. English text date: `DD Mon YYYY` / `DD Month YYYY` (e.g., `15 Oct 2026`, `3 November 2026`)
    if tail.as_bytes()[0].is_ascii_digit() {
        let mut p = 0usize;
        while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
            p += 1;
        }
        if (1..=2).contains(&p) {
            if let Ok(day) = tail[..p].parse::<u8>() {
                if (1..=31).contains(&day) {
                    if tail.len() >= p + 2 {
                        let ord = &tail.as_bytes()[p..p + 2];
                        if ord.eq_ignore_ascii_case(b"st")
                            || ord.eq_ignore_ascii_case(b"nd")
                            || ord.eq_ignore_ascii_case(b"rd")
                            || ord.eq_ignore_ascii_case(b"th")
                        {
                            p += 2;
                        }
                    }
                    let ws1 = p;
                    p = skip_inline_spaces(tail, p);
                    if p > ws1 {
                        let m_start = p;
                        while tail.as_bytes().get(p).is_some_and(u8::is_ascii_alphabetic) {
                            p += 1;
                        }
                        if p > m_start {
                            let word = tail[m_start..p].to_ascii_lowercase();
                            if MONTHS.contains(&word.as_str()) {
                                if matches!(tail.as_bytes().get(p), Some(b'.' | b',')) {
                                    p += 1;
                                }
                                let ws2 = p;
                                p = skip_inline_spaces(tail, p);
                                if p > ws2 {
                                    let y_start = p;
                                    while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                                        p += 1;
                                    }
                                    if p - y_start == 4
                                        && !tail
                                            .as_bytes()
                                            .get(p)
                                            .is_some_and(u8::is_ascii_alphanumeric)
                                    {
                                        if let Ok(year) = tail[y_start..p].parse::<u16>() {
                                            if (1900..=2100).contains(&year) {
                                                return Some((start + p, "TEXT"));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 5. English text date: `Sep 01, 2026` / `September 1, 2026`
    if tail.as_bytes()[0].is_ascii_alphabetic() {
        let word_len = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
        let word = tail[..word_len].to_ascii_lowercase();
        if MONTHS.contains(&word.as_str()) {
            let mut p = word_len;
            if tail.as_bytes().get(p) == Some(&b'.') {
                p += 1;
            }
            let ws1 = p;
            p = skip_inline_spaces(tail, p);
            if p > ws1 {
                let d_start = p;
                while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                    p += 1;
                }
                if (1..=2).contains(&(p - d_start)) {
                    if let Ok(day) = tail[d_start..p].parse::<u8>() {
                        if (1..=31).contains(&day) {
                            if tail.len() >= p + 2 {
                                let ord = &tail.as_bytes()[p..p + 2];
                                if ord.eq_ignore_ascii_case(b"st")
                                    || ord.eq_ignore_ascii_case(b"nd")
                                    || ord.eq_ignore_ascii_case(b"rd")
                                    || ord.eq_ignore_ascii_case(b"th")
                                {
                                    p += 2;
                                }
                            }
                            if tail.as_bytes().get(p) == Some(&b',') {
                                p += 1;
                            }
                            let ws2 = p;
                            p = skip_inline_spaces(tail, p);
                            if p > ws2 {
                                let y_start = p;
                                while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                                    p += 1;
                                }
                                if p - y_start == 4
                                    && !tail
                                        .as_bytes()
                                        .get(p)
                                        .is_some_and(u8::is_ascii_alphanumeric)
                                {
                                    if let Ok(year) = tail[y_start..p].parse::<u16>() {
                                        if (1900..=2100).contains(&year) {
                                            return Some((start + p, "TEXT"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn match_currency_amount(s: &str, start: usize) -> Option<(&str, &str, &str, usize)> {
    const CODES: &[&str] = &[
        "USD", "EUR", "GBP", "JPY", "CNY", "RMB", "HKD", "CAD", "AUD", "SGD", "CHF", "TWD", "KRW",
        "TRY", "TL",
    ];
    const SYMBOLS: &[&str] = &[
        "US$", "HK$", "CA$", "AU$", "NT$", "$", "€", "£", "¥", "￥", "₩", "₺",
    ];
    const SUFFIX_SYMBOLS: &[&str] = &["元", "€", "$", "£", "¥", "￥", "₩", "₺"];

    let bytes = s.as_bytes();
    let prev_alnum = start > 0 && bytes[start - 1].is_ascii_alphanumeric();
    let tail = &s[start..];

    // 1. Currency code prefix: `USD 15.99` / `EUR -10.00`
    if !prev_alnum {
        for code in CODES {
            if tail.starts_with(code)
                && tail[code.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, ' ' | '\t' | '\u{00A0}'))
            {
                let p = skip_inline_spaces(tail, code.len());
                if let Some((num_end, num_slice)) = scan_money_number(&tail[p..]) {
                    if *code == "TRY" && !num_slice.contains('.') && !num_slice.contains(',') {
                        let rest = tail[p + num_end..].trim_start();
                        let wlen = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                        let w = rest[..wlen].to_ascii_lowercase();
                        if matches!(
                            w.as_str(),
                            "day"
                                | "days"
                                | "week"
                                | "weeks"
                                | "month"
                                | "months"
                                | "year"
                                | "years"
                                | "free"
                                | "for"
                        ) {
                            continue;
                        }
                    }
                    let prefix = &tail[..p];
                    return Some((prefix, num_slice, "", start + p + num_end));
                }
            }
        }
    }

    // 2. Currency symbol prefix: `$15.99`, `US$ 15.99`, `€10,00`
    if !prev_alnum {
        for sym in SYMBOLS {
            if tail.starts_with(sym) {
                let p = skip_inline_spaces(tail, sym.len());
                if let Some((num_end, num_slice)) = scan_money_number(&tail[p..]) {
                    let prefix = &tail[..p];
                    return Some((prefix, num_slice, "", start + p + num_end));
                }
            }
        }
    }

    // 3. Number + currency code/symbol suffix: `15.99 USD`, `98.00元`, `19,99 €`, `20.00 $`, `15.00 £`
    let valid_num_start = bytes[start].is_ascii_digit()
        || (matches!(bytes[start], b'+' | b'-')
            && bytes.get(start + 1).is_some_and(u8::is_ascii_digit));
    if !prev_alnum && valid_num_start {
        if let Some((num_end, num_slice)) = scan_money_number(tail) {
            let p = skip_inline_spaces(tail, num_end);
            if p > num_end {
                for code in CODES {
                    if tail[p..].starts_with(code)
                        && !tail
                            .as_bytes()
                            .get(p + code.len())
                            .is_some_and(u8::is_ascii_alphanumeric)
                    {
                        let suffix = &tail[num_end..p + code.len()];
                        return Some(("", num_slice, suffix, start + p + code.len()));
                    }
                }
            }
            for sym in SUFFIX_SYMBOLS {
                if tail[p..].starts_with(sym) {
                    let after_sym = p + sym.len();
                    // Avoid mistaking a prefix symbol of the next amount (e.g., `Item 1 $9.99`)
                    // for a suffix of the preceding number.
                    if *sym != "元"
                        && tail
                            .as_bytes()
                            .get(after_sym)
                            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-'))
                    {
                        continue;
                    }
                    let suffix = &tail[num_end..after_sym];
                    return Some(("", num_slice, suffix, start + after_sym));
                }
            }
        }
    }

    None
}

fn scan_money_number(tail: &str) -> Option<(usize, &str)> {
    let bytes = tail.as_bytes();
    let mut p = 0usize;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        p += 1;
    }
    let d_start = p;
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut had_comma = false;
    while p < bytes.len() && (bytes[p].is_ascii_digit() || bytes[p] == b',') {
        if bytes[p] == b',' {
            had_comma = true;
        }
        p += 1;
    }
    while p > d_start && bytes[p - 1] == b',' {
        p -= 1;
    }
    if bytes.get(p) == Some(&b'.') && bytes.get(p + 1).is_some_and(u8::is_ascii_digit) {
        p += 1;
        let frac_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        let frac_len = p - frac_start;
        // European thousands + decimal comma: e.g. `1.234,56`
        if !had_comma
            && frac_len == 3
            && bytes.get(p) == Some(&b',')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            let dec_start = p + 1;
            let mut q = dec_start;
            while q < bytes.len() && bytes[q].is_ascii_digit() {
                q += 1;
            }
            if (1..=2).contains(&(q - dec_start))
                && !bytes.get(q).is_some_and(u8::is_ascii_alphanumeric)
            {
                p = q;
            }
        }
    }
    if bytes.get(p).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some((p, &tail[..p]))
}

fn match_uuid(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 36 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 36];
    let valid = seg[0..8].iter().all(u8::is_ascii_hexdigit)
        && seg[8] == b'-'
        && seg[9..13].iter().all(u8::is_ascii_hexdigit)
        && seg[13] == b'-'
        && seg[14..18].iter().all(u8::is_ascii_hexdigit)
        && seg[18] == b'-'
        && seg[19..23].iter().all(u8::is_ascii_hexdigit)
        && seg[23] == b'-'
        && seg[24..36].iter().all(u8::is_ascii_hexdigit);
    if !valid {
        return None;
    }
    if bytes.get(start + 36).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 36)
}

fn match_payment_processor_id(s: &str, start: usize) -> Option<usize> {
    const PREFIXES: &[&str] = &[
        "in_", "cus_", "pi_", "pm_", "ch_", "sub_", "cs_", "py_", "re_",
    ];
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        return None;
    }
    let tail = &s[start..];
    for prefix in PREFIXES {
        if let Some(after_prefix) = tail.strip_prefix(prefix) {
            let mut offset = prefix.len();
            if *prefix == "cs_"
                && (after_prefix.starts_with("test_") || after_prefix.starts_with("live_"))
            {
                offset += 5;
            }
            let body_start = offset;
            let mut p = offset;
            let mut has_digit = false;
            let mut has_upper = false;
            let mut has_lower = false;
            while p < tail.len() && tail.as_bytes()[p].is_ascii_alphanumeric() {
                let b = tail.as_bytes()[p];
                if b.is_ascii_digit() {
                    has_digit = true;
                } else if b.is_ascii_uppercase() {
                    has_upper = true;
                } else if b.is_ascii_lowercase() {
                    has_lower = true;
                }
                p += 1;
            }
            let body_len = p - body_start;
            let is_mixed_case = has_upper && has_lower;
            let trailing_underscore = tail.as_bytes().get(p) == Some(&b'_');
            if body_len >= 8
                && (!trailing_underscore || has_digit)
                && (has_digit || (is_mixed_case && body_len >= 12))
            {
                return Some(start + p);
            }
        }
    }
    None
}

fn match_cn_resident_id(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 18 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 18];
    if !seg[..17].iter().all(u8::is_ascii_digit) {
        return None;
    }
    if !(seg[17].is_ascii_digit() || matches!(seg[17], b'X' | b'x')) {
        return None;
    }
    if bytes.get(start + 18).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 18)
}

fn is_uscc_char(b: u8) -> bool {
    b.is_ascii_digit()
        || matches!(
            b,
            b'A'..=b'H' | b'J'..=b'N' | b'P'..=b'R' | b'T' | b'U' | b'W'..=b'Y'
        )
}

fn match_cn_uscc(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 18 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 18];
    if !(is_uscc_char(seg[0])
        && is_uscc_char(seg[1])
        && seg[2..8].iter().all(u8::is_ascii_digit)
        && seg[8..18].iter().copied().all(is_uscc_char))
    {
        return None;
    }
    if bytes.get(start + 18).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 18)
}

fn match_eu_vat(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let tail = bytes.get(start..)?;
    if tail.len() < 10 {
        return None;
    }
    let is_up_num = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
    let len = match [tail[0], tail[1]] {
        // DE\d{9}
        [b'D', b'E'] if tail.len() >= 11 && tail[2..11].iter().all(u8::is_ascii_digit) => Some(11),
        // FR[A-Z0-9]{2}\d{9}
        [b'F', b'R']
            if tail.len() >= 13
                && is_up_num(tail[2])
                && is_up_num(tail[3])
                && tail[4..13].iter().all(u8::is_ascii_digit) =>
        {
            Some(13)
        }
        // GB\d{12} or GB\d{9}
        [b'G', b'B'] if tail.len() >= 14 && tail[2..14].iter().all(u8::is_ascii_digit) => Some(14),
        [b'G', b'B'] if tail.len() >= 11 && tail[2..11].iter().all(u8::is_ascii_digit) => Some(11),
        // IE\d[A-Z0-9]\d{5}[A-Z]{1,2}
        [b'I', b'E']
            if tail.len() >= 10
                && tail[2].is_ascii_digit()
                && is_up_num(tail[3])
                && tail[4..9].iter().all(u8::is_ascii_digit)
                && tail[9].is_ascii_uppercase() =>
        {
            if tail.get(10).is_some_and(u8::is_ascii_uppercase) {
                Some(11)
            } else {
                Some(10)
            }
        }
        // NL\d{9}B\d{2}
        [b'N', b'L']
            if tail.len() >= 14
                && tail[2..11].iter().all(u8::is_ascii_digit)
                && tail[11] == b'B'
                && tail[12..14].iter().all(u8::is_ascii_digit) =>
        {
            Some(14)
        }
        // ES[A-Z0-9]\d{7}[A-Z0-9]
        [b'E', b'S']
            if tail.len() >= 11
                && is_up_num(tail[2])
                && tail[3..10].iter().all(u8::is_ascii_digit)
                && is_up_num(tail[10]) =>
        {
            Some(11)
        }
        // IT\d{11}
        [b'I', b'T'] if tail.len() >= 13 && tail[2..13].iter().all(u8::is_ascii_digit) => Some(13),
        _ => None,
    }?;
    let end = start + len;
    if bytes.get(end).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(end)
}

fn match_us_ssn(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric() || matches!(bytes[start - 1], b'-' | b'.'))
    {
        return None;
    }
    if start + 11 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 11];
    if !(seg[0..3].iter().all(u8::is_ascii_digit)
        && seg[3] == b'-'
        && seg[4..6].iter().all(u8::is_ascii_digit)
        && seg[6] == b'-'
        && seg[7..11].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = start + 11;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || bytes[end] == b'-'
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    Some(end)
}

fn match_us_ein(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric() || matches!(bytes[start - 1], b'-' | b'.'))
    {
        return None;
    }
    if start + 10 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 10];
    if !(seg[0..2].iter().all(u8::is_ascii_digit)
        && seg[2] == b'-'
        && seg[3..10].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = start + 10;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || bytes[end] == b'-'
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if !has_ein_context(s, start, end) {
        return None;
    }
    Some(end)
}

fn has_ein_context(s: &str, start: usize, end: usize) -> bool {
    let mut win_start = start.saturating_sub(48);
    while win_start > 0 && !s.is_char_boundary(win_start) {
        win_start -= 1;
    }
    let mut win_end = (end + 24).min(s.len());
    while win_end < s.len() && !s.is_char_boundary(win_end) {
        win_end += 1;
    }
    let window = s[win_start..win_end].to_ascii_lowercase();
    window.contains("tax")
        || window.contains("fein")
        || window.contains("employer")
        || window.contains("federal")
        || window.contains("税")
        || contains_ascii_word(&window, "ein")
        || contains_ascii_word(&window, "tin")
        || contains_ascii_word(&window, "irs")
}

fn contains_ascii_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = haystack[pos..].find(word) {
        let abs = pos + rel;
        let end = abs + word.len();
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphabetic();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphabetic();
        if before_ok && after_ok {
            return true;
        }
        pos = end;
    }
    false
}

fn match_last4_card_ref(s: &str, start: usize) -> Option<(&str, &str, usize)> {
    let bytes = s.as_bytes();
    let tail = &s[start..];

    // 1. English last-4 references (word boundary before start)
    if start == 0 || !bytes[start - 1].is_ascii_alphanumeric() {
        const EN_PREFIXES: &[&str] = &["ending in", "ends in", "last 4 digits", "last 4 digit"];
        for prefix in EN_PREFIXES {
            if tail.len() > prefix.len() + 4
                && tail.is_char_boundary(prefix.len())
                && tail[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                let mut p = prefix.len();
                let mut had_colon = false;
                if tail.as_bytes().get(p) == Some(&b':') {
                    p += 1;
                    had_colon = true;
                }
                let ws_start = p;
                p = skip_inline_spaces(tail, p);
                if (p > ws_start || had_colon)
                    && p + 4 <= tail.len()
                    && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                    && !tail
                        .as_bytes()
                        .get(p + 4)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
                }
            }
        }
    }

    // 2. Chinese last-4 references (`卡号尾号`, `尾号`)
    const CJK_PREFIXES: &[&str] = &["卡号尾号", "尾号"];
    for prefix in CJK_PREFIXES {
        if tail.starts_with(prefix) {
            let mut p = prefix.len();
            if let Some(ch @ (':' | '：')) = tail[p..].chars().next() {
                p += ch.len_utf8();
            }
            p = skip_inline_spaces(tail, p);
            if p + 4 <= tail.len()
                && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                && !tail
                    .as_bytes()
                    .get(p + 4)
                    .is_some_and(u8::is_ascii_alphanumeric)
            {
                return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
            }
        }
    }

    // 3. Card network / bank brand + separator + last 4 digits (`Mastercard-4321`, `Visa 9876`, `银联-1234`)
    if start == 0 || !bytes[start - 1].is_ascii_alphanumeric() {
        const BRAND_PREFIXES: &[&str] = &[
            "american express",
            "mastercard",
            "master card",
            "unionpay",
            "discover",
            "diners club",
            "diners",
            "visa",
            "amex",
            "jcb",
            "银联",
            "信用卡",
            "借记卡",
        ];
        for brand in BRAND_PREFIXES {
            let matched = if brand.is_ascii() {
                tail.len() > brand.len() + 4
                    && tail.is_char_boundary(brand.len())
                    && tail[..brand.len()].eq_ignore_ascii_case(brand)
            } else {
                tail.starts_with(brand)
            };
            if matched {
                let mut p = brand.len();
                let mut has_sep = false;
                while p < tail.len() {
                    let ch = tail[p..].chars().next().unwrap();
                    if matches!(ch, '-' | '–' | ':' | '：' | ' ' | '\t' | '\u{00A0}' | '*' | '•' | '＊')
                    {
                        has_sep = true;
                        p += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if has_sep
                    && p + 4 <= tail.len()
                    && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                    && !tail
                        .as_bytes()
                        .get(p + 4)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
                }
            }
        }
    }

    None
}

fn match_prefixed_code(s: &str, start: usize) -> Option<usize> {
    const PREFIXES: &[&str] = &[
        "INV", "ORD", "SUB", "TXN", "REF", "REC", "SYN", "ACCT", "CUST", "PO", "BILL", "CH",
        "INVOICE", "SOP", "GPA",
    ];
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let tail = &s[start..];
    for prefix in PREFIXES {
        let allow_dot = matches!(*prefix, "SOP" | "GPA");
        if tail.len() > prefix.len() + 2
            && tail.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
            && (matches!(tail.as_bytes()[prefix.len()], b'-' | b'_' | b'#')
                || (allow_dot && tail.as_bytes()[prefix.len()] == b'.'))
        {
            let mut p = prefix.len() + 1;
            let body_start = p;
            let mut has_digit = false;
            while p < tail.len()
                && (tail.as_bytes()[p].is_ascii_alphanumeric()
                    || matches!(tail.as_bytes()[p], b'-' | b'_')
                    || (allow_dot && tail.as_bytes()[p] == b'.'))
            {
                if tail.as_bytes()[p].is_ascii_digit() {
                    has_digit = true;
                }
                p += 1;
            }
            if p - body_start >= 3 && has_digit {
                return Some(start + p);
            }
        }
    }
    None
}

fn match_masked_card(s: &str, start: usize) -> Option<usize> {
    let tail = &s[start..];
    if !(tail.starts_with("****")
        || tail.starts_with("••••")
        || tail.starts_with("＊＊＊＊")
        || tail.starts_with("XXXX"))
    {
        return None;
    }
    let mut p = 0usize;
    let mut digits = 0usize;
    for (idx, ch) in tail.char_indices() {
        if matches!(ch, '*' | '•' | '＊' | 'X' | 'x' | '-' | ' ') {
            p = idx + ch.len_utf8();
        } else if ch.is_ascii_digit() {
            digits += 1;
            p = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    while p > 0 && matches!(tail.as_bytes()[p - 1], b' ' | b'-') {
        p -= 1;
    }
    if digits >= 4 {
        Some(start + p)
    } else {
        None
    }
}

fn match_mid_masked_card_or_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'*') {
        return None;
    }
    let tail = &s[start..];
    let mut p = 0usize;

    // Optional international prefix like `+86 ` before `138****8000`
    if bytes[start] == b'+' {
        p += 1;
        let cc_start = p;
        while p < tail.len() && tail.as_bytes()[p].is_ascii_digit() {
            p += 1;
        }
        if !(1..=3).contains(&(p - cc_start)) {
            return None;
        }
        if matches!(tail.as_bytes().get(p), Some(b' ' | b'-')) {
            p += 1;
        } else {
            return None;
        }
    }

    // Leading digits (e.g., `138`, `6222`, `4111 11`)
    let mut lead_digits = 0usize;
    while p < tail.len() {
        let b = tail.as_bytes()[p];
        if b.is_ascii_digit() {
            lead_digits += 1;
            p += 1;
        } else if matches!(b, b' ' | b'-')
            && lead_digits >= 2
            && tail.as_bytes().get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            p += 1;
        } else {
            break;
        }
    }
    if !(2..=8).contains(&lead_digits) {
        return None;
    }

    // Optional single space or hyphen between leading digits and mask
    if matches!(tail.as_bytes().get(p), Some(b' ' | b'-')) {
        p += 1;
    }

    // Mask run: >= 3 mask chars (`*`, `•`, `＊`, `X`, `x`) with optional internal spaces/hyphens
    let mut mask_chars = 0usize;
    let mut mask_end = p;
    while p < tail.len() {
        let ch = tail[p..].chars().next()?;
        if matches!(ch, '*' | '•' | '＊' | 'X' | 'x') {
            mask_chars += 1;
            p += ch.len_utf8();
            mask_end = p;
        } else if matches!(ch, ' ' | '-') && mask_chars > 0 {
            p += 1;
        } else {
            break;
        }
    }
    if mask_chars < 3 || p > mask_end + 1 {
        return None;
    }

    // Trailing digits (e.g., `1234`, `8000`)
    let mut trail_digits = 0usize;
    while p < tail.len() && tail.as_bytes()[p].is_ascii_digit() {
        trail_digits += 1;
        p += 1;
    }
    if !(4..=6).contains(&trail_digits) {
        return None;
    }

    if p < tail.len() && (tail.as_bytes()[p].is_ascii_alphanumeric() || tail.as_bytes()[p] == b'*')
    {
        return None;
    }
    Some(start + p)
}

fn match_parenthesized_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut p = start;
    let mut total_digits = 0usize;

    // Optional `+CC ` or `+CC-` country code prefix before `(`
    if bytes[p] == b'+' {
        p += 1;
        let cc_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        let cc_len = p - cc_start;
        if !(1..=3).contains(&cc_len) {
            return None;
        }
        total_digits += cc_len;
        if matches!(bytes.get(p), Some(b' ' | b'-')) {
            p += 1;
        }
    }

    if bytes.get(p) != Some(&b'(') {
        return None;
    }
    p += 1;
    let area_start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    let area_len = p - area_start;
    if !(2..=4).contains(&area_len) || bytes.get(p) != Some(&b')') {
        return None;
    }
    total_digits += area_len;
    p += 1;

    if matches!(bytes.get(p), Some(b' ' | b'-' | b'.')) {
        p += 1;
    }
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }

    let mut sub_digits = 0usize;
    let mut last_digit_end = p;
    while p < bytes.len() {
        if bytes[p].is_ascii_digit() {
            sub_digits += 1;
            total_digits += 1;
            p += 1;
            last_digit_end = p;
        } else if matches!(bytes[p], b'-' | b' ' | b'.')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            p += 1;
        } else {
            break;
        }
    }

    if last_digit_end < bytes.len()
        && (bytes[last_digit_end].is_ascii_alphanumeric()
            || (bytes[last_digit_end] == b'.'
                && bytes
                    .get(last_digit_end + 1)
                    .is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if total_digits >= 10 && sub_digits >= 6 {
        Some(last_digit_end)
    } else {
        None
    }
}

fn match_dotted_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut p = start;
    if bytes[p] == b'+' {
        p += 1;
        let cc_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if !(1..=3).contains(&(p - cc_start)) || bytes.get(p) != Some(&b'.') {
            return None;
        }
        p += 1;
    } else if bytes[p] == b'1' && bytes.get(p + 1) == Some(&b'.') {
        p += 2;
    }

    if p + 12 > bytes.len() {
        return None;
    }
    if !(bytes[p..p + 3].iter().all(u8::is_ascii_digit)
        && bytes[p + 3] == b'.'
        && bytes[p + 4..p + 7].iter().all(u8::is_ascii_digit)
        && bytes[p + 7] == b'.'
        && bytes[p + 8..p + 12].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = p + 12;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    Some(end)
}

fn match_long_number_or_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric()
            || bytes[start - 1] == b'.'
            || (bytes[start - 1] == b'-' && start >= 2 && bytes[start - 2].is_ascii_digit()))
    {
        return None;
    }
    let has_plus = bytes[start] == b'+';
    if !has_plus && !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut p = if has_plus { start + 1 } else { start };
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut digits = 0usize;
    let mut last_digit_end = p;
    let mut sep_count = 0usize;
    while p < bytes.len() {
        if bytes[p].is_ascii_digit() {
            digits += 1;
            p += 1;
            last_digit_end = p;
        } else if matches!(bytes[p], b'-' | b' ')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            sep_count += 1;
            p += 1;
        } else {
            break;
        }
    }
    if last_digit_end < bytes.len()
        && (bytes[last_digit_end].is_ascii_alphanumeric()
            || (bytes[last_digit_end] == b'.'
                && bytes
                    .get(last_digit_end + 1)
                    .is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if (sep_count == 0 && digits >= 6)
        || (sep_count > 0 && digits >= 10)
        || (has_plus && digits >= 8)
    {
        // Guard against 6/8-digit CSS hex colors like `color: #333333;`
        if sep_count == 0 && matches!(digits, 6 | 8) && start > 0 && bytes[start - 1] == b'#' {
            let mut ctx_start = start.saturating_sub(32);
            while ctx_start > 0 && !s.is_char_boundary(ctx_start) {
                ctx_start -= 1;
            }
            let ctx = s[ctx_start..start - 1].to_ascii_lowercase();
            if ctx.contains("color")
                || ctx.contains("background")
                || ctx.contains("border")
                || ctx.contains("fill")
                || ctx.contains("stroke")
            {
                return None;
            }
        }
        Some(last_digit_end)
    } else {
        None
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    let mut file = match crate::platform::open_new_nofollow(path) {
        Ok(file) => file,
        Err(err)
            if err.kind() == io::ErrorKind::AlreadyExists
                || crate::platform::exclusive_create_refused(&err) =>
        {
            return Err(reject("output_exists"));
        }
        Err(err) => {
            return Err(Fail::new(EXIT_INTEGRITY, "IntegrityAlert", "io_error")
                .extra("during", json!("redact_write"))
                .extra("os_error", json!(err.to_string()))
                .extra("output_written", json!(false))
                .extra("read_only", json!(true)));
        }
    };
    if let Err(err) = file
        .write_all(bytes)
        .and_then(|_| file.flush())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(Fail::new(EXIT_INTEGRITY, "IntegrityAlert", "io_error")
            .extra("during", json!("redact_write"))
            .extra("os_error", json!(err.to_string()))
            .extra("output_written", json!(false))
            .extra("read_only", json!(true)));
    }
    Ok(())
}

fn reject(reason: &'static str) -> Fail {
    Fail::new(EXIT_REJECTED, "Rejected", reason)
        .extra("read_only", json!(true))
        .extra("new_effect", json!(false))
        .extra("output_written", json!(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_chinese_fapiao_fields_uscc_and_yuan_amounts() {
        let input = concat!(
            "名 称：北京星云科技有限公司\n",
            "名\u{3000}称：上海测试网络有限公司\n",
            "购买方名称：深圳示例科技股份有限公司\n",
            "纳税人识别号：91110108MA01ABCD12\n",
            "统一社会信用代码 91310000775785552L 与 91110108MA01ABCD12\n",
            "地址、电话：北京市海淀区中关村大街1号 010-12345678\n",
            "开户行及账号：中国工商银行 6222021001123456789\n",
            "发票代码：011002200111\n",
            "发票号码：24112000000123456789\n",
            "校验码：12345 67890 12345 67890\n",
            "机器编号：661619901234\n",
            "订单号：ORD202610150001\n",
            "开票人：王五\n",
            "收款人：张三\n",
            "复 核：李四\n",
            "价税合计：98.00元\n",
            "优惠：98元\n",
            "标签：ABCDEFGHJKLMNPQRTU\n",
        );

        let mut redactor = Redactor::new(Vec::new());
        let (out, _) = redact_plain_text(input, &mut redactor);

        assert!(out.contains("名 称：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("名\u{3000}称：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("购买方名称：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("纳税人识别号：[REDACTED_FIELD_"), "{out}");
        assert!(
            out.contains("统一社会信用代码 [REDACTED_ID_1] 与 [REDACTED_ID_2]"),
            "{out}"
        );
        assert!(out.contains("地址、电话：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("开户行及账号：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("发票号码：[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("价税合计：[AMOUNT_"), "{out}");
        assert!(out.contains("]元"), "{out}");
        assert!(out.contains("标签：ABCDEFGHJKLMNPQRTU"), "{out}");

        for secret in [
            "北京星云科技有限公司",
            "上海测试网络有限公司",
            "深圳示例科技股份有限公司",
            "91110108MA01ABCD12",
            "91310000775785552L",
            "中关村大街1号",
            "010-12345678",
            "6222021001123456789",
            "011002200111",
            "24112000000123456789",
            "661619901234",
            "ORD202610150001",
            "王五",
            "张三",
            "李四",
            "98.00",
            "98元",
        ] {
            assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
        }
    }

    #[test]
    fn redacts_national_ids_phones_masked_cards_and_last4_refs() {
        let input = concat!(
            "Resident ID 11010119900307123X and 31010119851215002x\n",
            "US SSN 123-45-6789\n",
            "Federal Tax EIN 12-3456789\n",
            "FEIN: 98-7654321\n",
            "Catalog code 12-3456789\n",
            "Phones: (415) 555-0199, +1 (415) 555-0199, 415.555.0199\n",
            "Landlines: 010-12345678 and 0755-88886666.\n",
            "Cards: 6222 **** **** 1234 and **** **** **** 4242\n",
            "Cell numbers: 138****8000 and 138 **** 8000\n",
            "Paid with Visa ending in 4242, card ends in 6184, last 4 digits: 9012\n",
            "银行卡尾号8899 / 卡号尾号 7766\n",
            "Resolution: 1920x1080\n",
        );

        let mut redactor = Redactor::new(Vec::new());
        let (out, _) = redact_plain_text(input, &mut redactor);

        assert_eq!(redactor.counts.header_fields, 0, "{out}");
        assert!(out.contains("Catalog code 12-3456789"), "{out}");
        assert!(out.contains("Resolution: 1920x1080"), "{out}");
        assert!(out.contains("Cell numbers: [REDACTED_ID_"), "{out}");
        assert!(out.contains("Visa ending in [REDACTED_ID_"), "{out}");
        assert!(out.contains("card ends in [REDACTED_ID_"), "{out}");
        assert!(out.contains("last 4 digits: [REDACTED_ID_"), "{out}");
        assert!(out.contains("银行卡尾号[REDACTED_ID_"), "{out}");
        assert!(out.contains("卡号尾号 [REDACTED_ID_"), "{out}");

        for secret in [
            "11010119900307123X",
            "31010119851215002x",
            "123-45-6789",
            "98-7654321",
            "(415) 555-0199",
            "+1 (415) 555-0199",
            "555-0199",
            "415.555.0199",
            "010-12345678",
            "0755-88886666",
            "6222 **** **** 1234",
            "**** **** **** 4242",
            "138****8000",
            "138 **** 8000",
            "4242",
            "6184",
            "9012",
            "8899",
            "7766",
        ] {
            assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
        }
        assert!(!out.contains("Federal Tax EIN 12-3456789"), "{out}");
    }

    #[test]
    fn redacts_uuids_payment_ids_eu_vat_dates_and_suffix_amounts() {
        let input = concat!(
            "Trace: 550e8400-e29b-41d4-a716-446655440000\n",
            "Stripe: in_1Ab2Cd3Ef4Gh5Ij6 cus_NffrFeUfNV2Hib pi_3MtwBwLkdIwHu7ix pm_1CardToken99 ch_3Abcdefgh sub_12345678 cs_test_a1b2c3d4e5f6 py_1A2B3C4D re_9Z8Y7X6W\n",
            "Labels: in_memory sub_total re_authentication\n",
            "Registration: DE123456789 FRXX123456789 GB123456789 IE1A23456B NL123456789B01 ESA1234567B IT12345678901\n",
            "Dates: 15 Oct 2026, 3 November 2026, 2026.05.01, 2026.10.15, 1985-04-20\n",
            "Prices: 10,00 €, 19,99 €, 20.00 $, 15.00 £, 98.00元, 98元, ₺199,99, 149.99 TL, TRY 249.00\n",
            "Promo: Try 7 days free / TRY 30 DAYS FREE\n",
            "Qty: Item 1 $9.99\n",
        );

        let mut redactor = Redactor::new(Vec::new());
        let (out, _) = redact_plain_text(input, &mut redactor);

        assert_eq!(redactor.counts.header_fields, 0, "{out}");
        assert!(
            out.contains("Labels: in_memory sub_total re_authentication"),
            "{out}"
        );
        assert!(out.contains("Promo: Try 7 days free / TRY 30 DAYS FREE"), "{out}");
        assert!(out.contains("Registration: [REDACTED_ID_"), "{out}");
        assert!(out.contains("Qty: Item 1 $[AMOUNT_"), "{out}");
        assert!(out.contains("[DATE_TEXT_"), "{out}");
        assert!(out.contains("[DATE_ISO_"), "{out}");
        assert!(out.contains("] €"), "{out}");
        assert!(out.contains("] $"), "{out}");
        assert!(out.contains("] £"), "{out}");
        assert!(out.contains("]元"), "{out}");
        assert!(out.contains("₺[AMOUNT_"), "{out}");
        assert!(out.contains("] TL"), "{out}");
        assert!(out.contains("TRY [AMOUNT_"), "{out}");
        assert!(!out.contains("199,99"), "{out}");
        assert!(!out.contains("149.99"), "{out}");
        assert!(!out.contains("249.00"), "{out}");

        for secret in [
            "550e8400-e29b-41d4-a716-446655440000",
            "in_1Ab2Cd3Ef4Gh5Ij6",
            "cus_NffrFeUfNV2Hib",
            "pi_3MtwBwLkdIwHu7ix",
            "pm_1CardToken99",
            "ch_3Abcdefgh",
            "sub_12345678",
            "cs_test_a1b2c3d4e5f6",
            "py_1A2B3C4D",
            "re_9Z8Y7X6W",
            "DE123456789",
            "FRXX123456789",
            "GB123456789",
            "IE1A23456B",
            "NL123456789B01",
            "ESA1234567B",
            "IT12345678901",
            "15 Oct 2026",
            "3 November 2026",
            "2026.05.01",
            "2026.10.15",
            "1985-04-20",
            "10,00",
            "19,99",
            "20.00",
            "15.00",
            "98.00",
            "9.99",
        ] {
            assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
        }
    }

    #[test]
    fn redacts_html_adjacent_cells_entities_and_expanded_url_attrs() {
        let html = concat!(
            "<!doctype html><html><body>\n",
            "<table>\n",
            "<tr><th>纳税人识别号</th><td>91110108MA01ABCD12</td></tr>\n",
            "<tr><th>名 称：</th><td>星云科技有限公司</td></tr>\n",
            "<tr><td>Billing Name</td><td>Alice Secret</td><td>订单号</td><td>ORD-889900</td></tr>\n",
            "<tr><th>Amount</th><td>19,99 €</td></tr>\n",
            "</table>\n",
            "<p>Contact: alice&#64;example&#x2E;com for AT&amp;T &lt;Pro&gt;</p>\n",
            "<img srcset=\"https://cdn.example.com/u1-1x.png 1x, https://cdn.example.com/u1-2x.png 2x\" />\n",
            "<button formaction=\"https://pay.example.com/checkout?acct=secret99\">Pay</button>\n",
            "<svg><use xlink:href=\"https://tracker.example.com/icon.svg#user42\" /></svg>\n",
            "</body></html>\n",
        );

        let mut redactor = Redactor::new(Vec::new());
        let (out, lines) = redact_html(html, &mut redactor);

        assert!(!lines.is_empty());
        assert_eq!(redactor.counts.header_fields, 4, "{out}");
        assert_eq!(redactor.counts.amounts, 1, "{out}");
        assert_eq!(redactor.counts.emails, 1, "{out}");
        assert_eq!(redactor.counts.urls_and_ips, 3, "{out}");
        assert!(
            out.contains("<tr><th>纳税人识别号</th><td>[REDACTED_FIELD_"),
            "{out}"
        );
        assert!(
            out.contains("<tr><th>名 称：</th><td>[REDACTED_FIELD_"),
            "{out}"
        );
        assert!(
            out.contains("<td>Billing Name</td><td>[REDACTED_FIELD_"),
            "{out}"
        );
        assert!(out.contains("<td>订单号</td><td>[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("<tr><th>Amount</th><td>[AMOUNT_"), "{out}");
        assert!(
            out.contains("Contact: [REDACTED_EMAIL_1] for AT&amp;T &lt;Pro&gt;"),
            "{out}"
        );
        assert!(out.contains("srcset=\"[REDACTED_URL_"), "{out}");
        assert!(out.contains("formaction=\"[REDACTED_URL_"), "{out}");
        assert!(out.contains("xlink:href=\"[REDACTED_URL_"), "{out}");

        for secret in [
            "91110108MA01ABCD12",
            "星云科技有限公司",
            "Alice Secret",
            "ORD-889900",
            "19,99",
            "alice",
            "example.com",
            "cdn.example.com",
            "pay.example.com",
            "tracker.example.com",
            "secret99",
            "user42",
        ] {
            assert!(!out.contains(secret), "leaked {secret:?} in:\n{out}");
        }
    }

    fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        fn zip_crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }

        let mut out = Vec::new();
        let mut central = Vec::new();
        for &(name, data) in entries {
            let offset = out.len() as u32;
            let crc = zip_crc32(data);
            let len = data.len() as u32;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len() as u16;

            // Local file header (method 0 = stored)
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            // Central directory header
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);

        // End of central directory
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn unwrap_redact(res: Result<RedactedPayload, Fail>) -> RedactedPayload {
        res.unwrap_or_else(|err| panic!("redact_loaded failed: {}", err.into_report().body))
    }

    #[test]
    fn redacts_eml_and_mhtml_headers_qp_base64_and_omits_raw_attachments() {
        // 1. `.eml` with RFC 2047 headers, QP HTML body, base64 plain text, and base64 PDF attachment
        let eml = concat!(
            "From: =?UTF-8?B?S2VzdHJlbCBQYXk=?= <billing@kestrelpay.example>\r\n",
            "To: Alice Secretperson <alice.secret@private.example>\r\n",
            "Subject: Receipt #INV-77889900 for alice.secret@private.example on Oct 5, 2026\r\n",
            "Date: Mon, 05 Oct 2026 10:00:00 +0800\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"mix1\"\r\n\r\n",
            "--mix1\r\n",
            "Content-Type: multipart/alternative; boundary=\"alt1\"\r\n\r\n",
            "--alt1\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "UGxhaW4gdGV4dCBib2R5\r\n",
            "--alt1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n\r\n",
            "<html><body><script>var tok='LEAK_SCRIPT_TOKEN';</script>",
            "<p>Customer Name: Alice Secretperson</p>",
            "<p>Your account: alice.secret@private.example</p>",
            "<p>Amount paid: $29.=\r\n95</p>",
            "<p>Order: ORD-55443322</p>",
            "</body></html>\r\n",
            "--alt1--\r\n",
            "--mix1\r\n",
            "Content-Type: application/pdf; name=\"Alice_Secret_Invoice.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "JVBERi0xLjQKJVNFQ1JFVF9QREZfQkxPQg==\r\n",
            "--mix1--\r\n"
        );
        let loaded_eml = LoadedInput {
            bytes: eml.as_bytes().to_vec(),
            media_type: Some(super::super::html::EML_MEDIA_TYPE.into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        };
        let payload = unwrap_redact(redact_loaded(&loaded_eml, Vec::new()));
        assert_eq!(payload.kind, InputKind::Email);
        let out = &payload.final_output;
        assert!(out.contains("# input_kind: email"), "{out}");
        assert!(out.contains("--- EMAIL HEADERS ---"), "{out}");
        assert!(out.contains("From: [REDACTED_FIELD_"), "{out}");
        assert!(out.contains("To: [REDACTED_FIELD_"), "{out}");
        assert!(out.contains("--- EMAIL BODY ---"), "{out}");
        assert!(out.contains("Amount paid: $[AMOUNT_"), "{out}");
        assert!(
            out.contains("# attachments: pdf_attachment_omitted"),
            "{out}"
        );
        for secret in [
            "Kestrel Pay",
            "billing@kestrelpay.example",
            "Alice Secretperson",
            "alice.secret@private.example",
            "INV-77889900",
            "ORD-55443322",
            "29.95",
            "LEAK_SCRIPT_TOKEN",
            "Alice_Secret_Invoice.pdf",
            "JVBERi0xLjQK",
            "UGxhaW4gdGV4dCBib2R5",
            "=20",
        ] {
            assert!(!out.contains(secret), "EML leaked {secret:?}:\n{out}");
        }

        // 2. `.mhtml` webmail wrapper with embedded iframe receipt
        let mhtml = concat!(
            "From: <Saved by Blink>\r\n",
            "Subject: QQ Mail\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/related; type=\"text/html\"; boundary=\"mht1\"\r\n\r\n",
            "--mht1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Location: https://mail.qq.com/cgi-bin/frame_html\r\n\r\n",
            "<html><body><nav>收件箱</nav><iframe src=\"cid:body\"></iframe></body></html>\r\n",
            "--mht1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Location: cid:body\r\n\r\n",
            "<html><body><p>您的账号：secret.qq@qq.com</p><p>实付金额：¥68.00</p></body></html>\r\n",
            "--mht1--\r\n"
        );
        let loaded_mht = LoadedInput {
            bytes: mhtml.as_bytes().to_vec(),
            media_type: Some(super::super::html::MHTML_MEDIA_TYPE.into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        };
        let payload_mht = unwrap_redact(redact_loaded(&loaded_mht, Vec::new()));
        assert_eq!(payload_mht.kind, InputKind::Email);
        assert!(payload_mht.final_output.contains("¥[AMOUNT_"));
        for secret in ["secret.qq@qq.com", "68.00", "--mht1"] {
            assert!(
                !payload_mht.final_output.contains(secret),
                "MHTML leaked {secret:?}:\n{}",
                payload_mht.final_output
            );
        }
    }

    #[test]
    fn redacts_xlsx_workbook_rows_including_names_emails_bare_amounts_and_order_ids() {
        let shared_strings = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
            "<si><t>微信昵称：[张三丰]</t></si>",
            "<si><t>导出账号：alice.wx@private.cn</t></si>",
            "<si><t>交易时间</t></si>",
            "<si><t>交易对方</t></si>",
            "<si><t>商品</t></si>",
            "<si><t>金额(元)</t></si>",
            "<si><t>交易单号</t></si>",
            "<si><t>备注</t></si>",
            "<si><t>2026-10-01 09:00:00</t></si>",
            "<si><t>Kestrel Cloud</t></si>",
            "<si><t>Pro Plan (bob@secret.dev)</t></si>",
            "<si><t>WX9988776655</t></si>",
            "<si><t>给李四代付</t></si>",
            "</sst>"
        );
        let sheet1 = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
            "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row>",
            "<row r=\"2\"><c r=\"A2\" t=\"s\"><v>1</v></c></row>",
            "<row r=\"3\">",
            "<c r=\"A3\" t=\"s\"><v>2</v></c><c r=\"B3\" t=\"s\"><v>3</v></c>",
            "<c r=\"C3\" t=\"s\"><v>4</v></c><c r=\"D3\" t=\"s\"><v>5</v></c>",
            "<c r=\"E3\" t=\"s\"><v>6</v></c><c r=\"F3\" t=\"s\"><v>7</v></c>",
            "</row>",
            "<row r=\"4\">",
            "<c r=\"A4\" t=\"s\"><v>8</v></c><c r=\"B4\" t=\"s\"><v>9</v></c>",
            "<c r=\"C4\" t=\"s\"><v>10</v></c><c r=\"D4\"><v>68.00</v></c>",
            "<c r=\"E4\" t=\"s\"><v>11</v></c><c r=\"F4\" t=\"s\"><v>12</v></c>",
            "</row>",
            "</sheetData></worksheet>"
        );
        let workbook = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
            "<sheets><sheet name=\"Sheet1\" sheetId=\"1\"/></sheets></workbook>"
        );
        let content_types = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>"
        );
        let xlsx_bytes = build_stored_zip(&[
            ("[Content_Types].xml", content_types.as_bytes()),
            ("xl/workbook.xml", workbook.as_bytes()),
            ("xl/sharedStrings.xml", shared_strings.as_bytes()),
            ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
        ]);

        let loaded = LoadedInput {
            bytes: xlsx_bytes,
            media_type: Some(super::super::csv_ingest::XLSX_MEDIA_TYPE.into()),
            input_mode: "external_file",
            source_id: None,
            vault_format: None,
            protection: None,
        };
        let payload = unwrap_redact(redact_loaded(&loaded, Vec::new()));
        assert_eq!(payload.kind, InputKind::Xlsx);
        let out = &payload.final_output;
        assert!(out.contains("# input_kind: xlsx"), "{out}");
        assert!(
            out.contains("交易时间 | 交易对方 | 商品 | 金额(元)"),
            "{out}"
        );
        assert!(out.contains("[AMOUNT_"), "{out}");
        assert!(out.contains("[REDACTED_FIELD_"), "{out}");
        assert!(out.contains("[REDACTED_EMAIL_"), "{out}");
        for secret in [
            "张三丰",
            "alice.wx@private.cn",
            "bob@secret.dev",
            "68.00",
            "WX9988776655",
            "给李四代付",
            "2026-10-01",
            "PK\x03\x04",
        ] {
            assert!(!out.contains(secret), "XLSX leaked {secret:?}:\n{out}");
        }
    }

    #[test]
    fn redacts_non_utf8_text_csv_html_and_chinese_fapiao_xml() {
        // 1. GB18030 `.txt`
        let txt_zh = "姓名：王小明\n邮箱：wang@secret.cn\n实付金额：¥88.00\n";
        let (gbk_txt, _, _) = encoding_rs::GB18030.encode(txt_zh);
        let p_txt = unwrap_redact(redact_loaded(
            &LoadedInput {
                bytes: gbk_txt.into_owned(),
                media_type: Some("text/plain".into()),
                input_mode: "external_file",
                source_id: None,
                vault_format: None,
                protection: None,
            },
            Vec::new(),
        ));
        assert_eq!(p_txt.kind, InputKind::Text);
        assert!(p_txt.final_output.contains("¥[AMOUNT_"));
        assert!(!p_txt.final_output.contains("王小明"));
        assert!(!p_txt.final_output.contains("wang@secret.cn"));
        assert!(!p_txt.final_output.contains("88.00"));

        // 2. UTF-16LE BOM `.csv`
        let csv_src = "Date,Account,Amount\r\n2026-10-05,alice@corp.dev,$19.99\r\n";
        let mut csv_u16 = vec![0xFFu8, 0xFEu8];
        for u in csv_src.encode_utf16() {
            csv_u16.extend_from_slice(&u.to_le_bytes());
        }
        let p_csv = unwrap_redact(redact_loaded(
            &LoadedInput {
                bytes: csv_u16,
                media_type: Some("text/csv".into()),
                input_mode: "external_file",
                source_id: None,
                vault_format: None,
                protection: None,
            },
            Vec::new(),
        ));
        assert_eq!(p_csv.kind, InputKind::Text);
        assert!(!p_csv.final_output.contains("alice@corp.dev"));
        assert!(!p_csv.final_output.contains("19.99"));
        assert!(!p_csv.final_output.contains("2026-10-05"));

        // 3. GB18030 `.html` decoded via `html_dom::decode_html_bytes_general`
        let html_zh = "<html><head><meta charset=\"gbk\"></head><body><table><tr><th>姓名</th><td>赵钱孙</td></tr><tr><th>实付金额</th><td>¥120.00</td></tr></table></body></html>";
        let (gbk_html, _, _) = encoding_rs::GB18030.encode(html_zh);
        let p_html = unwrap_redact(redact_loaded(
            &LoadedInput {
                bytes: gbk_html.into_owned(),
                media_type: None,
                input_mode: "external_file",
                source_id: None,
                vault_format: None,
                protection: None,
            },
            Vec::new(),
        ));
        assert_eq!(p_html.kind, InputKind::Html);
        assert!(p_html.final_output.contains("¥[AMOUNT_"));
        assert!(!p_html.final_output.contains("赵钱孙"));
        assert!(!p_html.final_output.contains("120.00"));

        // 4. Chinese 数电票 `.xml`
        let fapiao_xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<EInvoice>",
            "<Header><EInvoiceTag>电子发票（普通发票）</EInvoiceTag></Header>",
            "<EInvoiceData>",
            "<SellerInformation><SellerName>星澜算力科技有限公司</SellerName></SellerInformation>",
            "<BuyerInformation><BuyerName>张三个人秘密工作室</BuyerName></BuyerInformation>",
            "<BasicInformation><TotalTax-includedAmount>98.00</TotalTax-includedAmount>",
            "<Remark>订单号ORD-998877 手机13812345678</Remark></BasicInformation>",
            "<IssuItemInformation><ItemName>*信息技术服务*云算力年卡</ItemName></IssuItemInformation>",
            "</EInvoiceData>",
            "<TaxSupervisionInfo><InvoiceNumber>24112000000123456789</InvoiceNumber>",
            "<IssueTime>2026-10-20</IssueTime></TaxSupervisionInfo>",
            "</EInvoice>"
        );
        let p_xml = unwrap_redact(redact_loaded(
            &LoadedInput {
                bytes: fapiao_xml.as_bytes().to_vec(),
                media_type: Some("application/xml".into()),
                input_mode: "external_file",
                source_id: None,
                vault_format: None,
                protection: None,
            },
            Vec::new(),
        ));
        assert_eq!(p_xml.kind, InputKind::Xml);
        let xout = &p_xml.final_output;
        assert!(xout.contains("# input_kind: xml"), "{xout}");
        assert!(xout.contains("发票号码：[REDACTED_FIELD_"), "{xout}");
        assert!(xout.contains("购买方名称：[REDACTED_FIELD_"), "{xout}");
        assert!(xout.contains("价税合计：¥[AMOUNT_"), "{xout}");
        assert!(xout.contains("备注：[REDACTED_FIELD_"), "{xout}");
        for secret in [
            "张三个人秘密工作室",
            "24112000000123456789",
            "2026-10-20",
            "98.00",
            "ORD-998877",
            "13812345678",
        ] {
            assert!(!xout.contains(secret), "XML leaked {secret:?}:\n{xout}");
        }
    }

    #[test]
    fn build_redacted_preview_html_sanitizes_and_highlights_email_and_html() {
        let eml = concat!(
            "From: Billing <secret-sender@example.com>\r\n",
            "To: Alice Zhang <alice@personal.test>\r\n",
            "Subject: Receipt for Alice Zhang Order INV-778899\r\n",
            "Date: Thu, 15 Oct 2026 10:00:00 +0000\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: text/html; charset=\"utf-8\"\r\n",
            "\r\n",
            "<!doctype html><html><head><style>@import url('https://evil.test/x.css'); .box { background: url(https://track.test/p.png); color: #222; }</style></head>",
            "<body><script>alert('xss')</script>",
            "<img src=\"https://track.test/logo.png\" alt=\"Acme Logo alice@personal.test\" onclick=\"evil()\">",
            "<div class=\"box\" style=\"background-image:url('https://evil.test/bg.jpg');padding:8px\">",
            "<table><tr><th>Customer</th><td>Alice Zhang</td></tr>",
            "<tr><th>Total</th><td>$29.99</td></tr></table>",
            "<a href=\"https://billing.example.com/inv/99\" onclick=\"bad()\">View invoice</a>",
            "</div></body></html>"
        );
        let loaded_eml = LoadedInput {
            bytes: eml.as_bytes().to_vec(),
            media_type: Some("message/rfc822".into()),
            input_mode: "vault_source",
            source_id: Some("src_test_eml".into()),
            vault_format: Some(6),
            protection: None,
        };
        let terms = vec!["Alice Zhang".to_string()];
        let preview = build_redacted_preview_html(&loaded_eml, InputKind::Email, &terms)
            .expect("HTML email should produce visual redacted preview");

        assert!(preview.contains("Content-Security-Policy"), "{preview}");
        assert!(preview.contains("img-src 'none'"), "{preview}");
        assert!(preview.contains("sv-mail-hdr"), "{preview}");
        assert!(preview.contains("sv-rp-term"), "{preview}");
        assert!(preview.contains("sv-rp-amount"), "{preview}");
        assert!(preview.contains("sv-img-ph"), "{preview}");
        assert!(preview.contains("padding:8px"), "{preview}");
        for forbidden in [
            "Alice Zhang",
            "alice@personal.test",
            "secret-sender@example.com",
            "INV-778899",
            "29.99",
            "evil.test",
            "track.test",
            "billing.example.com",
            "<script",
            "alert(",
            "onclick",
            "@import",
        ] {
            assert!(
                !preview.contains(forbidden),
                "preview HTML leaked {forbidden:?}:\n{preview}"
            );
        }

        // Plain-text PDF returns None (uses highlighted text viewer instead).
        let loaded_pdf = LoadedInput {
            bytes: b"%PDF-1.4\n".to_vec(),
            media_type: Some("application/pdf".into()),
            input_mode: "vault_source",
            source_id: Some("src_test_pdf".into()),
            vault_format: Some(6),
            protection: None,
        };
        assert!(build_redacted_preview_html(&loaded_pdf, InputKind::Pdf, &terms).is_none());
    }

    #[test]
    fn redacts_google_play_sop_order_mastercard_nested_table_and_preserves_css_hex_colors() {
        let html = concat!(
            "<html><body style=\"color: #333333; background-color: #757575;\">\n",
            "<div style=\"color: #333333; background-color: #757575;\">\n",
            "<p>Dear Alex Chen,</p>\n",
            "<div><b>\n订单号： </b> SOP.3312-4456-7789-12345<br>\n",
            "<b>\n订购时间： </b> 2026年10月1日 GMT+9 18:26:30<br>\n",
            "<b>\n您的账号：</b> buyer@example.com</div>\n",
            "<table><tr><td>付款方式： </td><td><table><tbody><tr><td>Mastercard-4321</td></tr></tbody></table></td></tr></table>\n",
            "<p>Also Visa-9876 and GPA.1111-2222-3333-44444 and ₺699.99/month</p>\n",
            "<table><tr><td><b>Apple Account</b></td><td width=\"10\"></td><td>alice.icloud@example.com</td></tr></table>\n",
            "</div></body></html>\n"
        );
        let mut redactor = Redactor::new(Vec::new());
        let (out, _) = redact_html(html, &mut redactor);

        // CSS hex colors must NOT be corrupted into #[REDACTED_ID_...]
        assert!(out.contains("color: #333333;"), "{out}");
        assert!(out.contains("background-color: #757575;"), "{out}");
        // Sensitive order IDs, card numbers, salutations, emails, and amounts must be redacted
        for secret in [
            "SOP.3312-4456-7789-12345",
            "GPA.1111-2222-3333-44444",
            "Mastercard-4321",
            "4321",
            "9876",
            "Alex Chen",
            "buyer@example.com",
            "alice.icloud@example.com",
            "699.99",
        ] {
            assert!(!out.contains(secret), "HTML redaction leaked {secret:?}:\n{out}");
        }

        // Visual preview must also redact all of the above and preserve CSS hex colors
        let loaded = LoadedInput {
            bytes: html.as_bytes().to_vec(),
            media_type: Some("text/html".into()),
            input_mode: "vault_source",
            source_id: Some("src_gplay_html".into()),
            vault_format: Some(6),
            protection: None,
        };
        let preview = build_redacted_preview_html(&loaded, InputKind::Html, &[]).unwrap();
        assert!(preview.contains("#333333"), "{preview}");
        assert!(preview.contains("#757575"), "{preview}");
        for secret in [
            "SOP.3312-4456-7789-12345",
            "GPA.1111-2222-3333-44444",
            "4321",
            "9876",
            "Alex Chen",
            "buyer@example.com",
            "alice.icloud@example.com",
            "699.99",
        ] {
            assert!(
                !preview.contains(secret),
                "Visual preview leaked {secret:?}:\n{preview}"
            );
        }
    }
}
