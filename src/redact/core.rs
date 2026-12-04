use std::collections::BTreeMap;

use serde_json::json;

use crate::crypto::ProtectionMode;
use crate::model::{Fail, EXIT_REJECTED};

use super::identifiers::{
    match_cn_resident_id, match_cn_uscc, match_dotted_phone, match_eu_vat, match_last4_card_ref,
    match_long_number_or_phone, match_masked_card, match_mid_masked_card_or_phone,
    match_parenthesized_phone, match_payment_processor_id, match_prefixed_code, match_us_ein,
    match_us_ssn, match_uuid,
};
use super::patterns::{
    is_only_placeholders, is_sensitive_label_raw, match_currency_amount, match_date, match_email,
    match_ipv4, match_url, replace_case_insensitive, skip_placeholder,
};

pub(super) const REDACTION_RULES_VERSION: &str = "redact-template-1";
pub(super) const MAX_REDACT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InputKind {
    Pdf,
    Html,
    Email,
    Xlsx,
    Xml,
    Text,
}

impl InputKind {
    pub(super) fn as_str(self) -> &'static str {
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

pub(super) struct LoadedInput {
    pub(super) bytes: Vec<u8>,
    pub(super) media_type: Option<String>,
    pub(super) input_mode: &'static str,
    pub(super) source_id: Option<String>,
    pub(super) vault_format: Option<i64>,
    pub(super) protection: Option<ProtectionMode>,
}

#[derive(Default)]
pub(super) struct RedactionCounts {
    pub(super) custom_terms: usize,
    pub(super) header_fields: usize,
    pub(super) emails: usize,
    pub(super) urls_and_ips: usize,
    pub(super) identifiers: usize,
    pub(super) amounts: usize,
    pub(super) dates: usize,
    pub(super) stripped_scripts: usize,
    pub(super) stripped_styles: usize,
    pub(super) stripped_comments: usize,
}

impl RedactionCounts {
    pub(super) fn total_redactions(&self) -> usize {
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

pub(super) struct Redactor {
    terms_sorted: Vec<String>,
    term_map: BTreeMap<String, usize>,
    field_map: BTreeMap<String, usize>,
    email_map: BTreeMap<String, usize>,
    url_map: BTreeMap<String, usize>,
    id_map: BTreeMap<String, usize>,
    amount_map: BTreeMap<String, usize>,
    date_map: BTreeMap<String, usize>,
    pub(super) counts: RedactionCounts,
}

impl Redactor {
    pub(super) fn new(mut terms: Vec<String>) -> Self {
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

    pub(super) fn field_placeholder(&mut self, value: &str) -> String {
        self.counts.header_fields += 1;
        let idx = Self::slot(&mut self.field_map, value);
        format!("[REDACTED_FIELD_{idx}]")
    }

    fn email_placeholder(&mut self, value: &str) -> String {
        self.counts.emails += 1;
        let idx = Self::slot(&mut self.email_map, value);
        format!("[REDACTED_EMAIL_{idx}]")
    }

    pub(super) fn url_placeholder(&mut self, value: &str) -> String {
        self.counts.urls_and_ips += 1;
        let idx = Self::slot(&mut self.url_map, value);
        format!("[REDACTED_URL_{idx}]")
    }

    fn id_placeholder(&mut self, value: &str) -> String {
        self.counts.identifiers += 1;
        let idx = Self::slot(&mut self.id_map, value);
        format!("[REDACTED_ID_{idx}]")
    }

    pub(super) fn amount_placeholder(&mut self, value: &str) -> String {
        self.counts.amounts += 1;
        let idx = Self::slot(&mut self.amount_map, value);
        format!("[AMOUNT_{idx}]")
    }

    fn date_placeholder(&mut self, shape: &str, value: &str) -> String {
        self.counts.dates += 1;
        let idx = Self::slot(&mut self.date_map, value);
        format!("[DATE_{shape}_{idx}]")
    }

    pub(super) fn redact_line(&mut self, line: &str) -> (String, bool) {
        let before = self.counts.total_redactions();
        let mut s = self.redact_custom_terms(line);
        s = self.redact_header_field(&s);
        s = self.redact_inline_patterns(&s);
        let changed = self.counts.total_redactions() > before;
        (s, changed)
    }

    pub(super) fn redact_text_node(&mut self, text: &str) -> (String, bool) {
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

    pub(super) fn redact_inline_only(&mut self, text: &str) -> String {
        let s = self.redact_custom_terms(text);
        self.redact_inline_patterns(&s)
    }

    /// CSS-safe redaction for `style="..."` attributes and `<style>` blocks:
    /// strips URLs, emails, and custom terms without corrupting hex colors like `#333333`.
    pub(super) fn redact_css_value(&mut self, css: &str) -> String {
        let s = self.redact_custom_terms(css);
        let s = self.redact_urls_and_ips(&s);
        self.redact_emails(&s)
    }

    pub(super) fn redact_custom_terms(&mut self, input: &str) -> String {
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

    pub(super) fn redact_inline_patterns(&mut self, input: &str) -> String {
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

pub(super) fn reject(reason: &'static str) -> Fail {
    Fail::new(EXIT_REJECTED, "Rejected", reason)
        .extra("read_only", json!(true))
        .extra("new_effect", json!(false))
        .extra("output_written", json!(false))
}
