//! Real-world bilingual (English & Chinese) static bill/invoice/CSV extraction for Format 6.
//!
//! Strictly deterministic, bounded-memory, zero JavaScript execution, zero network calls,
//! and epistemically honest:
//! - Credit notes / refunds (`红字` / `退款` / `credit note`) and unpaid orders/quotes are never
//!   adopted as paid amounts.
//! - Multiple distinct paid amounts on the same document produce `status = "conflict"` rather
//!   than guessing.
//! - Supports major currencies (`USD`, `CNY`, `EUR`, `GBP`, `JPY`, `HKD`, `CAD`, `AUD`, `SGD`,
//!   `TWD`, `KRW`, `CHF`, `TRY`).
//! - Supports UTF-8 (with/without BOM), UTF-16LE/BE BOM, and GB18030/GBK CSVs (Alipay / WeChat / Bank / Store).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

pub const REAL_RULES_VERSION: &str = "real-bilingual-2";
pub const REAL_HTML_RULES_VERSION: &str = "real-html-bilingual-3";
pub const REAL_OCR_RULES_VERSION: &str = "real-ocr-bilingual-1";
#[allow(dead_code)]
pub const REAL_CSV_RULES_VERSION: &str = "real-csv-bilingual-1";
pub const MAX_REAL_HTML_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_CSV_BYTES: u64 = 8 * 1024 * 1024;
#[allow(dead_code)]
pub const MAX_CSV_CANDIDATES: usize = 500;
const MAX_REAL_CANDIDATES: usize = 64;

pub const SUPPORTED_CURRENCIES: &[&str] = &[
    "USD", "CNY", "EUR", "GBP", "JPY", "HKD", "CAD", "AUD", "SGD", "TWD", "KRW", "CHF", "TRY",
];

pub fn normalize_currency(raw: &str) -> Option<&'static str> {
    let up = raw.trim().to_ascii_uppercase();
    match up.as_str() {
        "RMB" => Some("CNY"),
        "TL" => Some("TRY"),
        other => SUPPORTED_CURRENCIES
            .iter()
            .copied()
            .find(|&code| code == other),
    }
}

pub fn normalize_amount_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Accept optional comma thousands separators and either `.` or European `,` decimals.
    let mut cleaned = trimmed.replace([' ', '\u{00a0}'], "");
    if let Some(stripped) = cleaned.strip_prefix('+') {
        cleaned = stripped.to_string();
    }
    if cleaned.starts_with('-') || cleaned.is_empty() {
        return None;
    }
    // Determine decimal separator (compare last `.` vs last `,` so `1.299,50` works cleanly)
    let dot_pos = cleaned.rfind('.');
    let comma_pos = cleaned.rfind(',');
    let normalized = match (dot_pos, comma_pos) {
        (Some(d), c) if c.is_none_or(|cp| d > cp) => {
            let frac = &cleaned[d + 1..];
            let whole_raw = &cleaned[..d];
            if !frac.bytes().all(|b| b.is_ascii_digit()) || frac.is_empty() || frac.len() > 2 {
                return None;
            }
            let whole = strip_grouping_sep(whole_raw, ',')?;
            let frac_padded = if frac.len() == 1 {
                format!("{frac}0")
            } else {
                frac.to_string()
            };
            format!("{whole}.{frac_padded}")
        }
        (d, Some(c)) if d.is_none_or(|dp| c > dp) => {
            let after = &cleaned[c + 1..];
            let before = &cleaned[..c];
            if after.len() == 2
                && after.bytes().all(|b| b.is_ascii_digit())
                && !before.contains(',')
                && !before.is_empty()
            {
                // European decimal comma like `12,99` or `1.299,50` with strict dot grouping
                let whole = strip_grouping_sep(before, '.')?;
                format!("{whole}.{after}")
            } else {
                // Thousands separator comma like `1,200`
                let whole = strip_grouping_sep(&cleaned, ',')?;
                format!("{whole}.00")
            }
        }
        _ => {
            if !cleaned.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let whole = trim_leading_zeros(&cleaned);
            format!("{whole}.00")
        }
    };
    // Sanity bound: reject absurdly long digit sequences (e.g. order IDs mistaken for money)
    let (whole, frac) = normalized.split_once('.')?;
    if whole.len() > 10 || frac.len() != 2 {
        return None;
    }
    Some(normalized)
}

fn strip_grouping_sep(raw: &str, sep: char) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    if !raw.contains(sep) {
        if !raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return Some(trim_leading_zeros(raw));
    }
    let parts: Vec<&str> = raw.split(sep).collect();
    if parts[0].is_empty() || parts[0].len() > 3 || !parts[0].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    for part in &parts[1..] {
        if part.len() != 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let joined: String = parts.concat();
    Some(trim_leading_zeros(&joined))
}

fn trim_leading_zeros(digits: &str) -> String {
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedPromoSchedule {
    pub intro_kind: String, // "promo" | "trial"
    pub intro_currency: String,
    pub intro_amount_text: String,
    pub intro_cycles: Option<u32>,
    pub regular_currency: String,
    pub regular_amount_text: String,
    pub step_up_date: Option<String>,
}

impl ExtractedPromoSchedule {
    pub fn to_json(&self) -> Value {
        json!({
            "intro_kind": self.intro_kind,
            "intro_currency": self.intro_currency,
            "intro_amount_text": self.intro_amount_text,
            "intro_cycles": self.intro_cycles,
            "regular_currency": self.regular_currency,
            "regular_amount_text": self.regular_amount_text,
            "step_up_date": self.step_up_date,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let intro_kind = obj.get("intro_kind")?.as_str()?.to_string();
        if !matches!(intro_kind.as_str(), "promo" | "trial") {
            return None;
        }
        let intro_currency = obj.get("intro_currency")?.as_str()?.to_string();
        let intro_amount_text = obj.get("intro_amount_text")?.as_str()?.to_string();
        let intro_cycles = obj
            .get("intro_cycles")
            .and_then(|c| c.as_u64())
            .and_then(|n| u32::try_from(n).ok());
        let regular_currency = obj.get("regular_currency")?.as_str()?.to_string();
        let regular_amount_text = obj.get("regular_amount_text")?.as_str()?.to_string();
        let step_up_date = obj
            .get("step_up_date")
            .and_then(|d| d.as_str())
            .map(str::to_string);
        if intro_cycles.is_none() && step_up_date.is_none() {
            return None;
        }
        Some(Self {
            intro_kind,
            intro_currency,
            intro_amount_text,
            intro_cycles,
            regular_currency,
            regular_amount_text,
            step_up_date,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExtractedHints {
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub account_label: Option<String>,
    pub billing_cycle: Option<String>,
    pub category: Option<String>,
    pub bill_date: Option<String>,
    pub promo_schedule: Option<ExtractedPromoSchedule>,
}

impl ExtractedHints {
    pub fn is_empty(&self) -> bool {
        self.vendor.is_none()
            && self.plan_name.is_none()
            && self.account_label.is_none()
            && self.billing_cycle.is_none()
            && self.category.is_none()
            && self.bill_date.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct RealCandidate {
    pub kind: String,
    pub usable: bool,
    pub excerpt: String,
    pub value: Map<String, Value>,
    pub locator: Value,
}

#[derive(Clone, Debug)]
pub struct RealBillExtraction {
    pub status: &'static str, // "matched" | "no_match" | "conflict" | "unsupported"
    pub reason: Option<&'static str>,
    pub page_count: usize,
    pub candidates: Vec<RealCandidate>,
    pub adopt_amount_idx: Option<usize>,
    pub adopt_period_idx: Option<usize>,
    pub hints: ExtractedHints,
}

#[derive(Clone, Debug)]
pub struct RealLine {
    pub text: String,
    pub locator: Value,
}

pub fn extract_real_pdf_from_pages(pages: Vec<(usize, Vec<String>)>) -> RealBillExtraction {
    let page_count = pages.len();
    let mut lines = Vec::new();
    for (page_num, page_lines) in pages {
        for (idx, text) in page_lines.into_iter().enumerate() {
            let page_line = idx + 1;
            lines.push(RealLine {
                locator: json!({
                    "kind": "pdf_real_line",
                    "rules_version": REAL_RULES_VERSION,
                    "pdf_page": page_num,
                    "line_no": page_line,
                    "excerpt": text,
                }),
                text,
            });
        }
    }
    extract_from_lines(&lines, page_count, REAL_RULES_VERSION)
}

#[derive(Default)]
struct DocContext<'a> {
    title: Option<String>,
    headings: Vec<String>,
    header_img_alts: Vec<String>,
    tables: Vec<crate::html_dom::HtmlTable>,
    line_sections: Vec<crate::html_dom::LineSection>,
    email_headers: Option<&'a crate::mime::EmailHeaders>,
    webmail_shell_iframe_only: bool,
}

pub fn extract_real_html(html: &str) -> RealBillExtraction {
    let doc = crate::html_dom::parse_html_doc(html);
    extract_from_parsed_html_doc(doc, None, REAL_HTML_RULES_VERSION)
}

/// Extracts billing facts and metadata hints from raw `.eml` or `.mhtml`/`.mht` email bytes.
pub fn extract_real_email_bytes(bytes: &[u8]) -> RealBillExtraction {
    let Some(parsed) = crate::mime::parse_email_or_mhtml(bytes) else {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("email_unparsed"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    };

    let mut result = if let Some(ref html) = parsed.html_body {
        let doc = crate::html_dom::parse_html_doc(html);
        let html_res = if !doc.lines.is_empty() || doc.webmail_shell_iframe_only {
            Some(extract_from_parsed_html_doc(
                doc,
                Some(&parsed.headers),
                REAL_HTML_RULES_VERSION,
            ))
        } else {
            None
        };
        let should_try_plain = match &html_res {
            None => true,
            Some(r) => {
                r.status == "no_match"
                    && r.candidates.is_empty()
                    && !matches!(
                        r.reason,
                        Some(
                            "webmail_shell_iframe_only"
                                | "credit_note_total"
                                | "unjudged_order_total"
                        )
                    )
            }
        };
        if should_try_plain {
            if let Some(ref plain) = parsed.text_body {
                let plain_res =
                    extract_from_plain_text(plain, Some(&parsed.headers), REAL_HTML_RULES_VERSION);
                if plain_res.status != "no_match" || !plain_res.candidates.is_empty() {
                    plain_res
                } else {
                    html_res.unwrap_or(plain_res)
                }
            } else {
                html_res.unwrap_or_else(|| RealBillExtraction {
                    status: "no_match",
                    reason: Some("no_matching_lines"),
                    page_count: 1,
                    candidates: Vec::new(),
                    adopt_amount_idx: None,
                    adopt_period_idx: None,
                    hints: ExtractedHints::default(),
                })
            }
        } else {
            html_res.unwrap()
        }
    } else if let Some(ref plain) = parsed.text_body {
        extract_from_plain_text(plain, Some(&parsed.headers), REAL_HTML_RULES_VERSION)
    } else {
        RealBillExtraction {
            status: "no_match",
            reason: Some("no_matching_lines"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        }
    };

    if result.adopt_amount_idx.is_none()
        && result.status == "no_match"
        && parsed.has_pdf_attachment
        && result.reason != Some("webmail_shell_iframe_only")
    {
        result.reason = Some("email_has_pdf_attachment");
    }
    result
}

/// Extracts billing facts and metadata hints from Format 6 plain-text `.txt` bytes
/// (supports UTF-8, UTF-16 BOM, GB18030, Windows-1252).
#[allow(dead_code)]
pub fn extract_real_text_bytes(bytes: &[u8]) -> RealBillExtraction {
    let Some((decoded, _)) = crate::html_dom::decode_html_bytes_general(bytes) else {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("invalid_utf8"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    };
    extract_from_plain_text(&decoded, None, REAL_RULES_VERSION)
}

/// Extracts billing facts and metadata hints from local OCR lines (images / screenshots).
pub fn extract_real_ocr_lines(raw_lines: &[String]) -> RealBillExtraction {
    let mut lines = Vec::with_capacity(raw_lines.len());
    for (idx, raw) in raw_lines.iter().enumerate() {
        let trimmed = crate::html_dom::collapse_ws(raw);
        if trimmed.is_empty() {
            continue;
        }
        lines.push(RealLine {
            locator: json!({
                "kind": "ocr_real_line",
                "rules_version": REAL_OCR_RULES_VERSION,
                "line_no": idx + 1,
                "excerpt": trimmed,
            }),
            text: trimmed,
        });
    }
    let ctx = DocContext::default();
    extract_from_lines_with_ctx(&lines, 1, REAL_OCR_RULES_VERSION, &ctx)
}

fn extract_from_plain_text(
    text: &str,
    email_headers: Option<&crate::mime::EmailHeaders>,
    rules_version: &'static str,
) -> RealBillExtraction {
    let mut lines = Vec::new();
    for (idx, raw_line) in text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .enumerate()
    {
        let trimmed = crate::html_dom::collapse_ws(raw_line);
        if trimmed.is_empty() {
            continue;
        }
        lines.push(RealLine {
            locator: json!({
                "kind": "text_real_line",
                "rules_version": rules_version,
                "line_no": idx + 1,
                "excerpt": trimmed,
            }),
            text: trimmed,
        });
    }
    let ctx = DocContext {
        email_headers,
        ..Default::default()
    };
    extract_from_lines_with_ctx(&lines, 1, rules_version, &ctx)
}

fn extract_from_parsed_html_doc(
    doc: crate::html_dom::ParsedHtmlDoc,
    email_headers: Option<&crate::mime::EmailHeaders>,
    rules_version: &'static str,
) -> RealBillExtraction {
    if doc.webmail_shell_iframe_only {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("webmail_shell_iframe_only"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    }
    let mut lines = Vec::with_capacity(doc.lines.len());
    let mut line_sections = Vec::with_capacity(doc.lines.len());
    for (idx, dl) in doc.lines.into_iter().enumerate() {
        line_sections.push(dl.section);
        lines.push(RealLine {
            locator: json!({
                "kind": "html_real_line",
                "rules_version": rules_version,
                "line_no": idx + 1,
                "excerpt": dl.text,
            }),
            text: dl.text,
        });
    }
    let ctx = DocContext {
        title: doc.title,
        headings: doc.headings,
        header_img_alts: doc.header_img_alts,
        tables: doc.tables,
        line_sections,
        email_headers,
        webmail_shell_iframe_only: false,
    };
    extract_from_lines_with_ctx(&lines, 1, rules_version, &ctx)
}

// --- Core Bilingual Extraction Logic ---

fn is_cjk_or_fullwidth(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
    )
}

/// Removes ASCII spaces strictly between two CJK / fullwidth punctuation characters
/// (e.g., `价 税 合 计（小 写）` -> `价税合计（小写）`, `名 称：` -> `名称：`),
/// while preserving ASCII word spacing and spaces separating money columns.
fn collapse_cjk_spaces(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == ' ' {
            let prev_cjk = idx > 0 && is_cjk_or_fullwidth(chars[idx - 1]);
            let next_cjk = idx + 1 < chars.len() && is_cjk_or_fullwidth(chars[idx + 1]);
            if prev_cjk && next_cjk {
                continue;
            }
        }
        out.push(ch);
    }
    out
}

pub fn extract_from_lines(
    lines: &[RealLine],
    page_count: usize,
    rules_version: &'static str,
) -> RealBillExtraction {
    extract_from_lines_with_ctx(lines, page_count, rules_version, &DocContext::default())
}

fn extract_from_lines_with_ctx(
    lines: &[RealLine],
    page_count: usize,
    rules_version: &'static str,
    ctx: &DocContext<'_>,
) -> RealBillExtraction {
    if ctx.webmail_shell_iframe_only {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("webmail_shell_iframe_only"),
            page_count,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    }

    let joined_lower: String = lines
        .iter()
        .map(|l| l.text.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    let joined_raw: String = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let joined_cjk_norm = collapse_cjk_spaces(&joined_raw);

    let title_subject_lower = [
        ctx.title.as_deref().unwrap_or(""),
        ctx.email_headers
            .and_then(|h| h.subject.as_deref())
            .unwrap_or(""),
    ]
    .join(" ")
    .to_ascii_lowercase();
    let title_subject_raw = [
        ctx.title.as_deref().unwrap_or(""),
        ctx.email_headers
            .and_then(|h| h.subject.as_deref())
            .unwrap_or(""),
    ]
    .join(" ");

    let is_credit_or_refund = joined_lower.contains("credit note")
        || joined_lower.contains("credit memo")
        || joined_lower.contains("refund receipt")
        || joined_lower.contains("refund confirmation")
        || joined_lower.contains("amount refunded")
        || joined_lower.contains("total refunded")
        || joined_lower.contains("refund issued")
        || joined_lower.contains("refund has been")
        || joined_lower.contains("has been refunded")
        || joined_lower.contains("we refunded")
        || joined_lower.contains("we have refunded")
        || joined_lower.contains("refunded to your")
        || joined_lower.contains("order refunded")
        || joined_lower.contains("refund processed")
        || joined_lower.contains("this total is a credit-note total")
        || title_subject_lower.contains("credit note")
        || title_subject_lower.contains("refund")
        || joined_cjk_norm.contains("红字发票")
        || joined_cjk_norm.contains("红字")
        || joined_cjk_norm.contains("负数发票")
        || joined_cjk_norm.contains("销项负数")
        || joined_cjk_norm.contains("已退款")
        || joined_cjk_norm.contains("退款成功")
        || joined_cjk_norm.contains("退款金额")
        || joined_cjk_norm.contains("退款凭证")
        || joined_cjk_norm.contains("退款通知")
        || joined_cjk_norm.contains("退款详情")
        || joined_cjk_norm.contains("原路退回")
        || joined_cjk_norm.contains("退款至")
        || title_subject_raw.contains("退款");

    let is_failed_or_unpaid_doc = joined_lower.contains("order confirmation")
        || joined_lower.contains("payment nature is not stated")
        || joined_lower.contains("proforma")
        || joined_lower.contains("payment failed")
        || joined_lower.contains("payment was declined")
        || joined_lower.contains("payment declined")
        || joined_lower.contains("could not be renewed")
        || joined_lower.contains("could not be processed")
        || joined_lower.contains("unable to process your payment")
        || joined_lower.contains("payment unsuccessful")
        || joined_lower.contains("charge failed")
        || joined_lower.contains("card was declined")
        || joined_lower.contains("unpaid invoice")
        || title_subject_lower.contains("payment failed")
        || title_subject_lower.contains("payment declined")
        || joined_cjk_norm.contains("待付款")
        || joined_cjk_norm.contains("未支付")
        || joined_cjk_norm.contains("待支付")
        || joined_cjk_norm.contains("报价单")
        || joined_cjk_norm.contains("扣款失败")
        || joined_cjk_norm.contains("续费失败")
        || joined_cjk_norm.contains("支付失败")
        || joined_cjk_norm.contains("付款失败");

    // Strip future-tense receipt disclaimers so unpaid invoices or upcoming renewal reminders
    // saying "You will receive a receipt after payment" do not trigger `has_paid_doc_signal`.
    let paid_probe_lower = joined_lower
        .replace("receive a receipt", "")
        .replace("receipt will be", "")
        .replace("receipt available after", "")
        .replace("receipt once paid", "")
        .replace("receipt after payment", "");

    let is_explicit_upcoming_notice = joined_lower.contains("upcoming charge")
        || joined_lower.contains("upcoming renewal")
        || joined_lower.contains("upcoming payment")
        || joined_lower.contains("renewal reminder")
        || joined_lower.contains("due today; ")
        || title_subject_lower.contains("upcoming")
        || title_subject_lower.contains("reminder")
        || joined_cjk_norm.contains("续费提醒")
        || joined_cjk_norm.contains("即将自动续费")
        || joined_cjk_norm.contains("即将扣款")
        || title_subject_raw.contains("续费提醒");

    let is_free_trial_deferral = joined_lower.contains("free trial")
        || joined_lower.contains("no charge today")
        || joined_lower.contains("won't be charged until")
        || joined_lower.contains("will not be charged until");
    let is_subscription_confirmed_doc = !is_free_trial_deferral
        && (paid_probe_lower.contains("subscription confirmed")
            || paid_probe_lower.contains("your subscription is confirmed")
            || paid_probe_lower.contains("confirms your subscription purchase")
            || title_subject_lower.contains("subscription is confirmed")
            || title_subject_lower.contains("subscription confirmed"));

    let title_subject_cjk = collapse_cjk_spaces(&title_subject_raw);
    let has_past_tense_paid_signal = is_subscription_confirmed_doc
        || paid_probe_lower.contains("receipt")
        || paid_probe_lower.contains("order receipt")
        || paid_probe_lower.contains("payment confirmation")
        || paid_probe_lower.contains("invoice paid")
        || paid_probe_lower.contains("status: paid")
        || paid_probe_lower.contains("payment status: paid")
        || paid_probe_lower.contains("invoice status: paid")
        || paid_probe_lower.contains("paid in full")
        || paid_probe_lower.contains("payment successful")
        || paid_probe_lower.contains("charge succeeded")
        || paid_probe_lower.contains("you've been charged")
        || paid_probe_lower.contains("you have been charged")
        || paid_probe_lower.contains("thank you for your payment")
        || paid_probe_lower.contains("thank you for your purchase")
        || paid_probe_lower.contains("thanks for your payment")
        || paid_probe_lower.contains("you sent a payment")
        || paid_probe_lower.contains("has been renewed")
        || paid_probe_lower.contains("successfully renewed")
        || paid_probe_lower.contains("paid on")
        || title_subject_lower.contains("receipt")
        || title_subject_cjk.contains("收据")
        || title_subject_cjk.contains("电子发票")
        || title_subject_cjk.contains("数电票")
        || title_subject_cjk.contains("普通发票")
        || title_subject_cjk.contains("增值税发票")
        || title_subject_cjk.contains("付款成功")
        || title_subject_cjk.contains("支付成功")
        || title_subject_cjk.contains("已续订")
        || title_subject_cjk.contains("购买成功")
        || title_subject_cjk.contains("扣款成功")
        || title_subject_cjk.contains("交易成功")
        || joined_cjk_norm.contains("数电票")
        || joined_cjk_norm.contains("电子发票")
        || joined_cjk_norm.contains("电子普通发票")
        || joined_cjk_norm.contains("增值税普通发票")
        || joined_cjk_norm.contains("增值税专用发票")
        || joined_cjk_norm.contains("普通发票")
        || joined_cjk_norm.contains("支付成功")
        || joined_cjk_norm.contains("付款成功")
        || joined_cjk_norm.contains("交易成功")
        || joined_cjk_norm.contains("购买成功")
        || joined_cjk_norm.contains("扣款成功")
        || joined_cjk_norm.contains("已扣费")
        || joined_cjk_norm.contains("收款成功")
        || joined_cjk_norm.contains("已续订")
        || joined_cjk_norm.contains("续订成功")
        || joined_cjk_norm.contains("续费成功")
        || joined_cjk_norm.contains("已付款")
        || joined_cjk_norm.contains("已支付")
        || joined_cjk_norm.contains("收据");

    let is_soft_upcoming_only = !has_past_tense_paid_signal
        && (joined_lower.contains("will be charged on") || joined_lower.contains("will renew on"));
    let is_upcoming_notice = is_explicit_upcoming_notice || is_soft_upcoming_only;
    let has_paid_doc_signal = !is_explicit_upcoming_notice && has_past_tense_paid_signal;

    let is_unpaid_order = is_failed_or_unpaid_doc || is_upcoming_notice;
    let yen_currency = infer_yen_currency(&joined_lower, &joined_cjk_norm);
    let has_nonzero_amount_due = document_has_nonzero_amount_due(lines, yen_currency);

    let mut candidates: Vec<RealCandidate> = Vec::new();
    let mut explicit_paid: Vec<(usize, String, String)> = Vec::new();
    let mut fallback_totals: Vec<(usize, String, String)> = Vec::new();
    let mut periods: Vec<(usize, String, String)> = Vec::new();

    let mut skip_next = false;
    for i in 0..lines.len() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if candidates.len() >= MAX_REAL_CANDIDATES {
            break;
        }
        let line = &lines[i];
        let text = line.text.trim();
        let is_footer = ctx
            .line_sections
            .get(i)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer);

        // 1. Explicit paid amount (same line, inline `$20.00 paid on <date>`, or label on line i + money on line i+1)
        if !is_footer {
            if let Some((cur, amt, used_next)) =
                match_explicit_paid_amount(lines, i, yen_currency, is_subscription_confirmed_doc)
            {
                let excerpt = if used_next {
                    format!("{} {}", text, lines[i + 1].text.trim())
                } else {
                    text.to_string()
                };
                if is_credit_or_refund {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("credit_note_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "credit_note_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if is_failed_or_unpaid_doc
                    || is_upcoming_notice
                    || (amt == "0.00" && has_nonzero_amount_due)
                {
                    // Suppress `$0.00` explicit-paid when a non-zero `Amount due` exists (unpaid invoice!)
                    // or when the document explicitly states payment failed / upcoming renewal.
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unjudged_order_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unjudged_order_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("stated_amount_paid"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    value.insert("rules_version".into(), json!(rules_version));
                    let idx = candidates.len();
                    explicit_paid.push((idx, cur.to_string(), amt));
                    candidates.push(RealCandidate {
                        kind: "stated_amount_paid".into(),
                        usable: true,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                }
                if used_next {
                    skip_next = true;
                }
                continue;
            }
        }

        // 2. Service / billing period
        if !is_footer {
            if let Some((start, end)) = match_period_line(text) {
                let mut value = Map::new();
                value.insert("kind".into(), json!("stated_service_period"));
                value.insert("period_start".into(), json!(start));
                value.insert("period_end".into(), json!(end));
                value.insert("rules_version".into(), json!(rules_version));
                let idx = candidates.len();
                periods.push((idx, start, end));
                candidates.push(RealCandidate {
                    kind: "stated_service_period".into(),
                    usable: true,
                    excerpt: text.to_string(),
                    value,
                    locator: line.locator.clone(),
                });
                continue;
            }
        }

        // 3. Generic Total line (honestly classified!)
        if !is_footer {
            if let Some((cur, amt, used_next)) =
                match_total_amount(lines, i, yen_currency, is_subscription_confirmed_doc)
            {
                let excerpt = if used_next {
                    format!("{} {}", text, lines[i + 1].text.trim())
                } else {
                    text.to_string()
                };
                if is_credit_or_refund {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("credit_note_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "credit_note_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if is_unpaid_order || (amt == "0.00" && has_nonzero_amount_due) {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unjudged_order_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unjudged_order_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if has_paid_doc_signal {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("stated_amount_paid"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    value.insert("derived_from".into(), json!("paid_document_total"));
                    value.insert("rules_version".into(), json!(rules_version));
                    let idx = candidates.len();
                    fallback_totals.push((idx, cur.to_string(), amt));
                    candidates.push(RealCandidate {
                        kind: "stated_amount_paid".into(),
                        usable: true,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unresolved_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unresolved_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                }
                if used_next {
                    skip_next = true;
                }
                continue;
            }
        }

        // 4. Account email candidate (same line or bounded 1..=5 lookahead after customer header)
        if let Some((email, lines_consumed)) = match_email_at(lines, i, None) {
            let excerpt = if lines_consumed > 0 && i + lines_consumed < lines.len() {
                format!("{} {}", text, lines[i + lines_consumed].text.trim())
            } else {
                text.to_string()
            };
            let masked = email.contains('*');
            let kind = if masked {
                "masked_account_email"
            } else {
                "account_email"
            };
            let mut value = Map::new();
            value.insert("kind".into(), json!(kind));
            value.insert("email".into(), json!(email));
            value.insert("masked".into(), json!(masked));
            value.insert("attributed".into(), json!(false));
            candidates.push(RealCandidate {
                kind: kind.into(),
                usable: false,
                excerpt,
                value,
                locator: line.locator.clone(),
            });
            if lines_consumed == 1 {
                skip_next = true;
            }
        }
    }

    // Resolve amount: prefer explicit paid labels over fallback invoice totals
    let active_amounts = if !explicit_paid.is_empty() {
        for (idx, _, _) in &fallback_totals {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("superseded_by_explicit_paid"));
        }
        &explicit_paid
    } else {
        &fallback_totals
    };

    let mut has_conflict = false;
    let distinct_amounts: BTreeSet<(&str, &str)> = active_amounts
        .iter()
        .map(|(_, c, a)| (c.as_str(), a.as_str()))
        .collect();
    let adopt_amount_idx = if distinct_amounts.len() == 1 {
        let first = active_amounts[0].0;
        for (idx, _, _) in active_amounts.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_amounts.len() > 1 {
        has_conflict = true;
        for (idx, _, _) in active_amounts {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_amounts"));
        }
        None
    } else {
        None
    };

    // Resolve period
    let distinct_periods: BTreeSet<(&str, &str)> = periods
        .iter()
        .map(|(_, s, e)| (s.as_str(), e.as_str()))
        .collect();
    let adopt_period_idx = if distinct_periods.len() == 1 {
        let first = periods[0].0;
        for (idx, _, _) in periods.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_periods.len() > 1 {
        has_conflict = true;
        for (idx, _, _) in &periods {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_periods"));
        }
        None
    } else {
        None
    };

    let period_pair = adopt_period_idx.and_then(|idx| {
        let v = &candidates[idx].value;
        Some((
            v.get("period_start")?.as_str()?.to_string(),
            v.get("period_end")?.as_str()?.to_string(),
        ))
    });
    let adopted_amount = adopt_amount_idx.and_then(|idx| {
        let c = &candidates[idx];
        Some((
            c.value.get("currency")?.as_str()?.to_string(),
            c.value.get("amount_text")?.as_str()?.to_string(),
            c.excerpt.clone(),
        ))
    });
    let hints = extract_hints_with_ctx(
        lines,
        period_pair.as_ref(),
        adopted_amount.as_ref(),
        yen_currency,
        ctx,
    );

    let (status, reason) = if has_conflict {
        ("conflict", Some("conflicting_candidates"))
    } else if adopt_amount_idx.is_some() || adopt_period_idx.is_some() {
        ("matched", None)
    } else if !candidates.is_empty() {
        ("no_match", Some("no_adoptable_statement"))
    } else {
        ("no_match", Some("no_matching_lines"))
    };

    RealBillExtraction {
        status,
        reason,
        page_count,
        candidates,
        adopt_amount_idx,
        adopt_period_idx,
        hints,
    }
}

fn document_has_nonzero_amount_due(lines: &[RealLine], yen_currency: &'static str) -> bool {
    const DUE_LABELS: &[&str] = &["amount due", "balance due", "total due"];
    for (idx, line) in lines.iter().enumerate() {
        let t = line.text.trim();
        for &lbl in DUE_LABELS {
            if let Some(rest) = strip_label_ascii(t, lbl) {
                let cand = if rest.is_empty() && idx + 1 < lines.len() {
                    lines[idx + 1].text.trim()
                } else {
                    rest
                };
                if let Some((_, amt)) = find_money_in_str_with_options(cand, None, yen_currency) {
                    if amt != "0.00" {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn contains_ascii_word(haystack_lower: &str, word_lower: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = haystack_lower[start..].find(word_lower) {
        let abs = start + pos;
        let end = abs + word_lower.len();
        let left_ok = abs == 0
            || haystack_lower[..abs]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphabetic());
        let right_ok = end == haystack_lower.len()
            || haystack_lower[end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphabetic());
        if left_ok && right_ok {
            return true;
        }
        start = abs + word_lower.len();
    }
    false
}

fn infer_yen_currency(joined_lower: &str, joined_raw: &str) -> &'static str {
    let has_cny_signal = contains_ascii_word(joined_lower, "cny")
        || contains_ascii_word(joined_lower, "rmb")
        || joined_raw.contains("人民币")
        || joined_raw.contains('元');
    if has_cny_signal {
        return "CNY";
    }
    let has_kana = joined_raw
        .chars()
        .any(|c| matches!(c as u32, 0x3040..=0x30FF));
    let has_strong_jpy = contains_ascii_word(joined_lower, "jpy")
        || joined_raw.contains('円')
        || joined_raw.contains("消費税")
        || joined_raw.contains("税込")
        || joined_lower.contains("gmt+9")
        || joined_lower.contains("utc+9")
        || joined_lower.contains("+0900")
        || joined_lower.contains("+09:00")
        || contains_ascii_word(joined_lower, "jst")
        || has_kana;
    if has_strong_jpy {
        return "JPY";
    }
    let has_zh_bill_signal = joined_raw.contains("总计")
        || joined_raw.contains("实付")
        || joined_raw.contains("发票")
        || joined_raw.contains("收据")
        || joined_raw.contains("账单")
        || joined_raw.contains("微信")
        || joined_raw.contains("支付宝");
    if has_zh_bill_signal {
        return "CNY";
    }
    if joined_raw.contains("日本")
        || contains_ascii_word(joined_lower, "japan")
        || contains_ascii_word(joined_lower, "tokyo")
    {
        "JPY"
    } else {
        "CNY"
    }
}

fn is_empty_or_tax_note(rest: &str) -> bool {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.chars().any(|c| c.is_ascii_digit()) || trimmed.chars().count() > 48 {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains("excl")
        || low.contains("before")
        || low.contains("pre-tax")
        || trimmed.contains("不含")
        || trimmed.contains("税前")
    {
        return false;
    }
    low.contains("tax")
        || low.contains("vat")
        || low.contains("gst")
        || low.contains("hst")
        || trimmed.contains("含税")
        || trimmed.contains("税费")
        || trimmed.contains("增值税")
}

/// Matches hero inline paid sentences like `"$20.00 paid on October 5, 2026"`
/// or `"¥98.00 paid on 2026-10-05"`.
fn match_inline_money_paid_on(
    line: &str,
    yen_currency: &'static str,
) -> Option<(&'static str, String, Option<String>)> {
    let low = line.to_ascii_lowercase();
    let paid_pos = low.find(" paid on ").or_else(|| low.find(" paid "))?;
    if paid_pos == 0 || paid_pos > 40 {
        return None;
    }
    let left = line[..paid_pos].trim();
    if left.chars().count() > 30 {
        return None;
    }
    let (cur, amt) = find_money_in_str_with_options(left, None, yen_currency)?;
    let after = if low[paid_pos..].starts_with(" paid on ") {
        line[paid_pos + " paid on ".len()..].trim()
    } else {
        line[paid_pos + " paid ".len()..].trim()
    };
    let date = parse_date_token(after);
    if date.is_some() || after.is_empty() {
        Some((cur, amt, date))
    } else {
        None
    }
}

fn match_explicit_paid_amount(
    lines: &[RealLine],
    idx: usize,
    yen_currency: &'static str,
    is_subscription_confirmed_doc: bool,
) -> Option<(&'static str, String, bool)> {
    const EN_LABELS: &[&str] = &[
        "amount paid",
        "total paid",
        "payment amount",
        "amount charged",
        "total charged",
        "balance paid",
        "payment received",
        "billed amount",
        "total billed",
        "you paid",
        "charged",
        "paid",
    ];
    const ZH_LABELS: &[&str] = &[
        "价税合计（小写）",
        "价税合计(小写)",
        "价税合计",
        "（小写）",
        "(小写)",
        "实际支付",
        "实付金额",
        "实付款",
        "支付金额",
        "已付金额",
        "已支付金额",
        "扣款金额",
        "已扣款",
        "付款金额",
        "小写",
    ];

    let line = lines[idx].text.trim();
    let lower = line.to_ascii_lowercase();

    // Avoid false positives like "Unpaid", "Not paid", or "Amount due: $0.00"
    if lower.contains("unpaid")
        || lower.contains("not paid")
        || lower.contains("amount due")
        || lower.contains("balance due")
        || lower.contains("total due")
    {
        return None;
    }

    // Hero inline paid line: `$20.00 paid on October 5, 2026`
    if let Some((cur, amt, _)) = match_inline_money_paid_on(line, yen_currency) {
        return Some((cur, amt, false));
    }

    // PayPal/payment confirmation sentence: `You sent a payment of $25.00 USD to ...`
    if lower.starts_with("you sent a payment of ") || lower.starts_with("you paid ") {
        let tail = if lower.starts_with("you sent a payment of ") {
            &line["you sent a payment of ".len()..]
        } else {
            &line["you paid ".len()..]
        };
        if let Some((cur, amt)) = try_parse_money_at(tail.trim_start(), 0, yen_currency) {
            return Some((cur, amt, false));
        }
    }

    // Confirmed subscription intro/promo charge sentence (e.g. Apple Subscription Confirmed):
    // `You will be charged ₺699.99/month for 3 months, then ₺2,049.99/month.`
    // (Also handles flat table rows like `Details You will be charged ...`.)
    if is_subscription_confirmed_doc {
        if let Some(pos) = lower.find("you will be charged ") {
            if let Some(tail) = line.get(pos + "you will be charged ".len()..) {
                if let Some((cur, amt)) = try_parse_money_at(tail.trim_start(), 0, yen_currency) {
                    return Some((cur, amt, false));
                }
            }
        }
    }

    for &label in EN_LABELS {
        if let Some(rest) = strip_label_ascii(line, label) {
            // For bare "paid" / "charged" without `:`, require money directly at start of `rest`
            // (or empty for next line) so prose like "Paid via card ($1.50 fee)" or
            // "Charged automatically at $19.99/mo after your trial" never false-matches.
            let bare_prose_risk = matches!(label, "paid" | "charged")
                && !line[label.len()..]
                    .trim_start()
                    .starts_with([':', '：', '\t']);
            if bare_prose_risk {
                if !rest.is_empty() {
                    if let Some((cur, amt)) = try_parse_money_at(rest, 0, yen_currency) {
                        return Some((cur, amt, false));
                    }
                    continue;
                }
            } else if let Some((cur, amt)) =
                find_money_in_str_with_options(rest, None, yen_currency)
            {
                return Some((cur, amt, false));
            }
            if is_empty_or_tax_note(rest) && idx + 1 < lines.len() {
                if let Some((cur, amt)) =
                    parse_cross_line_amount_value(lines[idx + 1].text.trim(), None, yen_currency)
                {
                    return Some((cur, amt, true));
                }
            }
        }
    }

    let cjk_norm = collapse_cjk_spaces(line);
    let is_zh_promo_prose = cjk_norm.contains("满")
        || cjk_norm.contains("免运费")
        || cjk_norm.contains("赠券")
        || cjk_norm.contains("立减")
        || cjk_norm.contains("返现");

    for &label in ZH_LABELS {
        if let Some(rest) = strip_label_zh(&cjk_norm, label) {
            if is_zh_promo_prose
                && !matches!(
                    label,
                    "价税合计（小写）" | "价税合计(小写)" | "价税合计" | "（小写）" | "(小写)"
                )
            {
                continue;
            }
            if let Some((cur, amt)) =
                find_money_in_str_with_options(rest, Some("CNY"), yen_currency)
            {
                return Some((cur, amt, false));
            }
            if is_empty_or_tax_note(rest) && idx + 1 < lines.len() {
                if let Some((cur, amt)) = parse_cross_line_amount_value(
                    lines[idx + 1].text.trim(),
                    Some("CNY"),
                    yen_currency,
                ) {
                    return Some((cur, amt, true));
                }
            }
        }
    }

    // Inline Chinese invoice pattern: `（小写）¥98.00`, `（小写）98.00`, `(小写)￥128.00` anywhere in line
    for marker in [
        "（小写）",
        "(小写)",
        "实付金额",
        "实付款",
        "实付",
        "支付金额",
        "价税合计",
    ] {
        if is_zh_promo_prose && !matches!(marker, "（小写）" | "(小写)" | "价税合计") {
            continue;
        }
        if let Some(pos) = cjk_norm.find(marker) {
            let tail = &cjk_norm[pos + marker.len()..];
            // Require money within the immediate tail (<= 24 chars) to avoid matching distant clauses
            let probe: String = tail.chars().take(32).collect();
            if let Some((cur, amt)) =
                find_money_in_str_with_options(&probe, Some("CNY"), yen_currency)
            {
                return Some((cur, amt, false));
            }
        }
    }

    None
}

fn match_total_amount(
    lines: &[RealLine],
    idx: usize,
    yen_currency: &'static str,
    is_subscription_confirmed_doc: bool,
) -> Option<(&'static str, String, bool)> {
    const EN_TOTALS: &[&str] = &[
        "grand total",
        "invoice total",
        "order total",
        "total amount",
        "total",
    ];
    const EN_SUB_CONFIRMED_TOTALS: &[&str] = &["renewal price", "subscription price"];
    const ZH_TOTALS: &[&str] = &["合计金额", "总计金额", "总计", "合计", "总额"];
    const EXCLUDE_LOWER: &[&str] = &[
        "subtotal",
        "sub-total",
        "sub total",
        "total excluding tax",
        "total excl",
        "excluding tax",
        "excl. tax",
        "excl tax",
        "total tax",
        "total vat",
        "total gst",
        "total hst",
        "total sales tax",
        "total consumption tax",
        "total savings",
        "total discount",
        "total credit",
        "total credits",
        "total refund",
        "total balance",
        "total remaining",
        "total points",
        "total reward",
        "total net",
        "total adjustments",
        "total usage",
        "total for ",
        "pre-tax",
        "before tax",
        "total due",
        "amount due",
        "balance due",
    ];

    let line = lines[idx].text.trim();
    let cjk_norm = collapse_cjk_spaces(line);
    let lower = line.to_ascii_lowercase();
    if EXCLUDE_LOWER.iter().any(|k| lower.contains(k)) {
        return None;
    }
    // Exclude Chinese subtotal / tax-only / unpaid-due lines WITHOUT blocking tax-inclusive totals
    // like `总计（内含相关税费）：US$9.99` or `总计（含税费）¥68.00`!
    if cjk_norm.contains("不含税")
        || cjk_norm.contains("税前")
        || cjk_norm.contains("小计")
        || cjk_norm.contains("应付")
        || cjk_norm.contains("待付")
        || cjk_norm.starts_with("税额")
        || cjk_norm.starts_with("税费")
        || cjk_norm.starts_with("税金")
        || cjk_norm.starts_with("增值税")
        || cjk_norm.starts_with("总税额")
    {
        return None;
    }

    for &label in EN_TOTALS {
        if let Some(rest) = strip_label_ascii(line, label) {
            if let Some((cur, amt)) = find_money_in_str_with_options(rest, None, yen_currency) {
                return Some((cur, amt, false));
            }
            if is_empty_or_tax_note(rest) && idx + 1 < lines.len() {
                if let Some((cur, amt)) =
                    parse_cross_line_amount_value(lines[idx + 1].text.trim(), None, yen_currency)
                {
                    return Some((cur, amt, true));
                }
            }
        }
    }

    if is_subscription_confirmed_doc {
        for &label in EN_SUB_CONFIRMED_TOTALS {
            if let Some(rest) = strip_label_ascii(line, label) {
                if let Some((cur, amt)) = find_money_in_str_with_options(rest, None, yen_currency) {
                    return Some((cur, amt, false));
                }
                if is_empty_or_tax_note(rest) && idx + 1 < lines.len() {
                    if let Some((cur, amt)) = parse_cross_line_amount_value(
                        lines[idx + 1].text.trim(),
                        None,
                        yen_currency,
                    ) {
                        return Some((cur, amt, true));
                    }
                }
            }
        }
    }

    for &label in ZH_TOTALS {
        if let Some(rest) = strip_label_zh(&cjk_norm, label) {
            // Chinese e-fapiao pre-tax summary row `合 计 ¥92.45 ¥5.55` contains >= 2 distinct
            // money tokens (net + tax): skip it so pre-tax net is never adopted as grand total!
            if label == "合计" && count_distinct_money_tokens(rest, yen_currency) >= 2 {
                return None;
            }
            if let Some((cur, amt)) =
                find_money_in_str_with_options(rest, Some("CNY"), yen_currency)
            {
                return Some((cur, amt, false));
            }
            if is_empty_or_tax_note(rest) && idx + 1 < lines.len() {
                let next_line = lines[idx + 1].text.trim();
                if label == "合计" && count_distinct_money_tokens(next_line, yen_currency) >= 2 {
                    return None;
                }
                if let Some((cur, amt)) =
                    parse_cross_line_amount_value(next_line, Some("CNY"), yen_currency)
                {
                    return Some((cur, amt, true));
                }
            }
        }
    }

    None
}

/// Validates a cross-line lookahead (`idx + 1`) candidate for a bare total/paid label so a
/// multi-column header cell like `Total` cannot falsely pair with the next row's item description
/// such as `Team Workspace ($19.00/seat/month)`.
fn parse_cross_line_amount_value(
    next_line: &str,
    default_currency: Option<&'static str>,
    yen_currency: &'static str,
) -> Option<(&'static str, String)> {
    let trimmed = next_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let found = find_money_in_str_with_options(trimmed, default_currency, yen_currency)?;
    if let Some(prefix) = split_prefix_before_money(trimmed, yen_currency) {
        let p_norm = collapse_cjk_spaces(prefix)
            .trim_matches(['(', ')', '（', '）', ' ', ':', '：', '~', '≈'])
            .to_string();
        let p_low = p_norm.to_ascii_lowercase();
        let allowed_prefix = p_norm.is_empty()
            || matches!(
                p_low.as_str(),
                "usd"
                    | "cny"
                    | "rmb"
                    | "eur"
                    | "gbp"
                    | "jpy"
                    | "hkd"
                    | "cad"
                    | "aud"
                    | "sgd"
                    | "twd"
                    | "krw"
                    | "chf"
                    | "us"
                    | "hk"
                    | "au"
                    | "ca"
                    | "nz"
                    | "nt"
                    | "sg"
                    | "cn"
            )
            || matches!(
                p_norm.as_str(),
                "小写" | "约" | "人民币" | "港币" | "美元" | "日元"
            );
        if !allowed_prefix {
            return None;
        }
    }
    Some(found)
}

fn count_distinct_money_tokens(s: &str, yen_currency: &'static str) -> usize {
    let mut found: BTreeSet<(&'static str, String)> = BTreeSet::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if let Some((cur, amt)) = try_parse_money_at(s, i, yen_currency) {
            found.insert((cur, amt));
            // Advance past this token start
            i += s[i..].chars().next().map_or(1, char::len_utf8);
            while i < bytes.len()
                && s.is_char_boundary(i)
                && !s[i..].starts_with([' ', '\t', ',', ';'])
            {
                i += s[i..].chars().next().map_or(1, char::len_utf8);
            }
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    found.len()
}

fn strip_label_ascii<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    if line.len() < label.len() {
        return None;
    }
    if !line.is_char_boundary(label.len()) {
        return None;
    }
    if !line[..label.len()].eq_ignore_ascii_case(label) {
        return None;
    }
    let rest = &line[label.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if matches!(first, ':' | '：' | ' ' | '\t' | '-' | '–') {
        Some(rest.trim_start_matches([':', '：', ' ', '\t', '-', '–']))
    } else {
        None
    }
}

/// Strict key-value ASCII label matcher that avoids matching English prose
/// sentences like `"Subscription will renew..."` or `"From your account..."`.
fn strip_label_ascii_kv<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    if line.len() < label.len() || !line.is_char_boundary(label.len()) {
        return None;
    }
    if !line[..label.len()].eq_ignore_ascii_case(label) {
        return None;
    }
    let rest = &line[label.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if matches!(first, ':' | '：' | '\t' | '-' | '–') || rest.starts_with("  ") {
        Some(rest.trim_start_matches([':', '：', ' ', '\t', '-', '–']))
    } else {
        None
    }
}

fn strip_prefix_ignore_ascii_case<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    if line.len() < label.len() || !line.is_char_boundary(label.len()) {
        return None;
    }
    if line[..label.len()].eq_ignore_ascii_case(label) {
        Some(&line[label.len()..])
    } else {
        None
    }
}

fn strip_label_zh<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let rest = strip_prefix_ignore_ascii_case(line, label)?;
    Some(rest.trim_start_matches([':', '：', ' ', '\t', '（', '(', '）', ')']))
}

fn strip_label_zh_delimited<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let rest = strip_prefix_ignore_ascii_case(line, label)?;
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if matches!(first, ':' | '：' | ' ' | '\t') {
        Some(rest.trim_start_matches([':', '：', ' ', '\t']))
    } else {
        None
    }
}

fn strip_label_zh_strict_colon<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let rest = strip_prefix_ignore_ascii_case(line, label)?;
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if matches!(first, ':' | '：' | '\t') || rest.starts_with("  ") {
        Some(rest.trim_start_matches([':', '：', ' ', '\t']))
    } else {
        None
    }
}

pub fn find_money_in_str(s: &str) -> Option<(&'static str, String)> {
    find_money_in_str_with_options(s, None, "CNY")
}

fn find_money_in_str_with_options(
    s: &str,
    default_currency: Option<&'static str>,
    yen_currency: &'static str,
) -> Option<(&'static str, String)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if let Some((cur, amt)) = try_parse_money_at(s, i, yen_currency) {
            return Some((cur, amt));
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    if let Some(cur) = default_currency {
        // Fallback: bare decimal number like `98.00` right after a Chinese label
        let trimmed = s
            .trim_start_matches([':', '：', ' ', '\t'])
            .trim_end_matches(['元', '圆', ' ']);
        if let Some((num_raw, _)) = take_number_prefix(trimmed) {
            if num_raw.contains('.') {
                if let Some(amt) = normalize_amount_text(num_raw) {
                    return Some((cur, amt));
                }
            }
        }
    }
    None
}

const CURRENCY_SYMBOLS: &[(&str, &str)] = &[
    ("RMB¥", "CNY"),
    ("RMB￥", "CNY"),
    ("RMB ¥", "CNY"),
    ("RMB ￥", "CNY"),
    ("US $", "USD"),
    ("HK $", "HKD"),
    ("CA $", "CAD"),
    ("AU $", "AUD"),
    ("NT $", "TWD"),
    ("SG $", "SGD"),
    ("CN ¥", "CNY"),
    ("CN ￥", "CNY"),
    ("JP ¥", "JPY"),
    ("JP ￥", "JPY"),
    ("US$", "USD"),
    ("HK$", "HKD"),
    ("CA$", "CAD"),
    ("AU$", "AUD"),
    ("NT$", "TWD"),
    ("SG$", "SGD"),
    ("CN¥", "CNY"),
    ("CN￥", "CNY"),
    ("JP¥", "JPY"),
    ("JP￥", "JPY"),
    ("A$", "AUD"),
    ("C$", "CAD"),
    ("S$", "SGD"),
    ("$", "USD"),
    ("€", "EUR"),
    ("£", "GBP"),
    ("¥", "CNY"),
    ("￥", "CNY"),
    ("₩", "KRW"),
    ("₺", "TRY"),
];

fn try_parse_money_at(
    s: &str,
    start: usize,
    yen_currency: &'static str,
) -> Option<(&'static str, String)> {
    let tail = &s[start..];
    let prev_char = s[..start].chars().next_back();
    let prev_ok = prev_char.is_none_or(|c| !c.is_ascii_alphanumeric());
    let prev_is_minus = matches!(prev_char, Some('-' | '\u{2212}'));

    // 1. Multi-char & single-char prefix currency symbols (ordered longest first!)
    if !prev_is_minus {
        for &(sym, default_code) in CURRENCY_SYMBOLS {
            if sym.as_bytes()[0].is_ascii_alphabetic() && !prev_ok {
                continue;
            }
            if let Some(after) = tail.strip_prefix(sym) {
                let after_ws = after.trim_start();
                if let Some((num_raw, rest)) = take_number_prefix(after_ws) {
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        let base_code = if sym == "¥" || sym == "￥" {
                            yen_currency
                        } else {
                            default_code
                        };
                        // Override code if explicit trailing ISO code exists, e.g., `$20.00 CAD`
                        let final_cur =
                            leading_iso_currency(rest.trim_start()).unwrap_or(base_code);
                        return Some((final_cur, amt));
                    }
                }
            }
        }
    }

    // 2. Prefix ISO currency code (`USD 19.99`, `CNY 98.00`, `RMB 98.00`, `TRY 199.99`)
    if prev_ok && !prev_is_minus {
        if let Some((code, after_code)) = strip_leading_iso_currency(tail) {
            let after_ws =
                after_code.trim_start_matches([' ', ':', '：', '$', '¥', '￥', '€', '£', '₺']);
            if let Some((num_raw, after_num)) = take_number_prefix(after_ws) {
                let is_try_banner = code == "TRY"
                    && tail.starts_with("TRY")
                    && !after_code.trim_start().starts_with('₺')
                    && !num_raw.contains('.')
                    && !num_raw.contains(',')
                    && starts_with_english_try_non_money_unit(after_num);
                if !is_try_banner {
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        return Some((code, amt));
                    }
                }
            }
        }
    }

    // 3. Number + suffix currency (`19.99 USD`, `19,99 €`, `20.00 $`, `98.00元`, `9.99美元`, `150港币`, `1200円`)
    let num_prev_ok = prev_char.is_none_or(|c| {
        !c.is_ascii_alphanumeric() && !matches!(c, '.' | ',' | '-' | '\u{2212}' | '/')
    });
    if num_prev_ok {
        if let Some((num_raw, after_num)) = take_number_prefix(tail) {
            let had_ws = after_num.starts_with(|c: char| c.is_whitespace() || c == '\u{00a0}');
            let after_ws = after_num.trim_start();
            if let Some((code, _)) = strip_leading_iso_currency(after_ws) {
                if let Some(amt) = normalize_amount_text(num_raw) {
                    return Some((code, amt));
                }
            }
            const CJK_SUFFIX_CURRENCIES: &[(&str, &str)] = &[
                ("土耳其里拉", "TRY"),
                ("新加坡元", "SGD"),
                ("新台币", "TWD"),
                ("人民币", "CNY"),
                ("美元", "USD"),
                ("美金", "USD"),
                ("港币", "HKD"),
                ("港元", "HKD"),
                ("台币", "TWD"),
                ("欧元", "EUR"),
                ("英镑", "GBP"),
                ("日元", "JPY"),
                ("日圆", "JPY"),
                ("韩元", "KRW"),
                ("韩圆", "KRW"),
                ("加元", "CAD"),
                ("澳元", "AUD"),
                ("新元", "SGD"),
                ("里拉", "TRY"),
                ("元", "CNY"),
                ("圆", "CNY"),
                ("円", "JPY"),
            ];
            for &(sfx, code) in CJK_SUFFIX_CURRENCIES {
                if after_ws.starts_with(sfx) {
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        return Some((code, amt));
                    }
                }
            }
            for &(sym, default_code) in CURRENCY_SYMBOLS {
                if let Some(after_sym) = after_ws.strip_prefix(sym) {
                    // Do not steal a prefix symbol belonging to a following number (e.g. `Qty 1 $20.00`)
                    if after_sym.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                        continue;
                    }
                    if had_ws
                        && !num_raw.contains('.')
                        && !num_raw.contains(',')
                        && after_sym
                            .trim_start()
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit())
                    {
                        continue;
                    }
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        let base_code = if sym == "¥" || sym == "￥" {
                            yen_currency
                        } else {
                            default_code
                        };
                        return Some((base_code, amt));
                    }
                }
            }
        }
    }

    None
}

fn leading_iso_currency(s: &str) -> Option<&'static str> {
    strip_leading_iso_currency(s).map(|(c, _)| c)
}

fn starts_with_english_try_non_money_unit(rest: &str) -> bool {
    let trimmed = rest.trim_start();
    if trimmed.starts_with('%') {
        return true;
    }
    let word_len = trimmed
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    if word_len == 0 {
        return false;
    }
    let word = &trimmed[..word_len];
    matches!(
        word.to_ascii_lowercase().as_str(),
        "day"
            | "days"
            | "week"
            | "weeks"
            | "month"
            | "months"
            | "year"
            | "years"
            | "hour"
            | "hours"
            | "minute"
            | "minutes"
            | "time"
            | "times"
            | "free"
            | "for"
    )
}

fn strip_leading_iso_currency(s: &str) -> Option<(&'static str, &str)> {
    const CODES: &[(&str, &str, bool)] = &[
        ("USD", "USD", false),
        ("CNY", "CNY", false),
        ("RMB", "CNY", false),
        ("EUR", "EUR", false),
        ("GBP", "GBP", false),
        ("JPY", "JPY", false),
        ("HKD", "HKD", false),
        ("CAD", "CAD", false),
        ("AUD", "AUD", false),
        ("SGD", "SGD", false),
        ("TWD", "TWD", false),
        ("KRW", "KRW", false),
        ("CHF", "CHF", false),
        // Case-sensitive to avoid colliding with the English verb "Try"/"try" or lowercase "tl"
        ("TRY", "TRY", true),
        ("TL", "TRY", true),
    ];
    for &(token, code, exact_case) in CODES {
        let matched = s.len() >= token.len()
            && s.is_char_boundary(token.len())
            && if exact_case {
                &s[..token.len()] == token
            } else {
                s[..token.len()].eq_ignore_ascii_case(token)
            };
        if matched {
            let rest = &s[token.len()..];
            let boundary = rest
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            if boundary {
                return Some((code, rest));
            }
        }
    }
    None
}

fn is_billing_suffix(rest: &str) -> bool {
    let Some(after_slash_raw) = rest.strip_prefix('/') else {
        return false;
    };
    let after_slash = after_slash_raw.trim_start();
    for zh in [
        "每月", "每年", "每季", "每周", "月度", "年度", "季度", "年", "月", "季", "周", "人", "席",
    ] {
        if after_slash.starts_with(zh) {
            return true;
        }
    }
    for en in [
        "monthly",
        "month",
        "mth",
        "mo",
        "yearly",
        "year",
        "yr",
        "annually",
        "annum",
        "quarterly",
        "quarter",
        "qtr",
        "weekly",
        "week",
        "wk",
        "daily",
        "day",
        "seat",
        "user",
        "member",
        "license",
        "device",
    ] {
        if after_slash.len() >= en.len()
            && after_slash.is_char_boundary(en.len())
            && after_slash[..en.len()].eq_ignore_ascii_case(en)
        {
            let next = after_slash[en.len()..].chars().next();
            if next.is_none_or(|c| !c.is_ascii_alphabetic()) {
                return true;
            }
        }
    }
    false
}

fn take_number_prefix(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    let mut end = 0usize;
    while end < bytes.len()
        && (bytes[end].is_ascii_digit() || bytes[end] == b',' || bytes[end] == b'.')
    {
        end += 1;
    }
    while end > 0 && (bytes[end - 1] == b',' || bytes[end - 1] == b'.') {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let rest = &s[end..];
    // Reject dates (`2026-10-01`, `2026/10/01`) and times (`09:30`), while allowing
    // billing suffixes (`/mo`, `/month`, `/yr`, `/quarter`, `/seat/mo`, `/年`, `/每月`) and punctuation.
    if rest.starts_with('-') {
        return None;
    }
    if rest.starts_with('/') && !is_billing_suffix(rest) {
        return None;
    }
    if rest.starts_with(':') && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    Some((&s[..end], rest))
}

// --- Bilingual Date & Period Parsing ---

pub fn match_period_line(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    // Strip optional prefix label
    let body = strip_period_prefix(trimmed).unwrap_or(trimmed);

    // Split on range connectors
    for sep in [
        " through ",
        " to ",
        " - ",
        " – ",
        " — ",
        " ~ ",
        " 至 ",
        "至",
        "–",
        "—",
        "~",
    ] {
        if let Some((left, right)) = body.split_once(sep) {
            if let Some(end) = parse_date_token(right.trim()) {
                if let Some(start) = parse_date_token(left.trim()) {
                    if start <= end {
                        return Some((start, end));
                    }
                } else if let Some(year) = end.get(0..4).and_then(|y| y.parse::<u32>().ok()) {
                    // Handle `Jan 15 - Feb 15, 2026` and year-crossing `Dec 15 - Jan 15, 2026`
                    if let Some(start) = parse_month_day_with_year(left.trim(), year) {
                        if start <= end {
                            return Some((start, end));
                        }
                    }
                    if let Some(start) =
                        parse_month_day_with_year(left.trim(), year.saturating_sub(1))
                    {
                        if start <= end {
                            return Some((start, end));
                        }
                    }
                }
            }
        }
    }
    // Tight hyphen between ISO/slash dates `2026-01-01-2026-01-31` or `2026/01/01-2026/01/31`
    if body.len() >= 21
        && body.is_char_boundary(10)
        && body.is_char_boundary(11)
        && body.as_bytes()[10] == b'-'
    {
        if let (Some(s), Some(e)) = (parse_date_token(&body[..10]), parse_date_token(&body[11..])) {
            if s <= e {
                return Some((s, e));
            }
        }
    }
    None
}

fn strip_period_prefix(line: &str) -> Option<&str> {
    const EN: &[&str] = &[
        "service period",
        "billing period",
        "subscription period",
        "coverage period",
        "period",
        "term",
        "from",
    ];
    const ZH: &[&str] = &["服务周期", "账单周期", "计费周期", "有效期", "订阅周期"];
    for &label in EN {
        if let Some(rest) = strip_label_ascii(line, label) {
            return Some(rest);
        }
    }
    for &label in ZH {
        if let Some(rest) = strip_label_zh(line, label) {
            return Some(rest);
        }
    }
    None
}

fn strip_leading_weekday(s: &str) -> &str {
    const EN_DAYS: &[&str] = &[
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "thurs",
        "thur",
        "mon",
        "tue",
        "tues",
        "wed",
        "thu",
        "fri",
        "sat",
        "sun",
    ];
    for &day in EN_DAYS {
        if s.len() > day.len()
            && s.is_char_boundary(day.len())
            && s[..day.len()].eq_ignore_ascii_case(day)
        {
            let rest = &s[day.len()..];
            if rest.starts_with([',', '.', ' ', '\t']) {
                return rest.trim_start_matches([',', '.', ' ', '\t']);
            }
        }
    }
    const ZH_DAYS: &[&str] = &[
        "星期一",
        "星期二",
        "星期三",
        "星期四",
        "星期五",
        "星期六",
        "星期日",
        "星期天",
        "礼拜一",
        "礼拜二",
        "礼拜三",
        "礼拜四",
        "礼拜五",
        "礼拜六",
        "礼拜日",
        "礼拜天",
        "周一",
        "周二",
        "周三",
        "周四",
        "周五",
        "周六",
        "周日",
        "周天",
    ];
    for &day in ZH_DAYS {
        if let Some(rest) = s.strip_prefix(day) {
            return rest.trim_start_matches([',', '，', '、', ' ', '\t']);
        }
    }
    s
}

pub fn parse_date_token(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '(' | ')' | '（' | '）' | '[' | ']' | '.' | ',' | ';'));
    if trimmed.is_empty() {
        return None;
    }
    let s = strip_leading_weekday(trimmed);
    if s.is_empty() {
        return None;
    }

    // 1. ISO `YYYY-MM-DD`, `YYYY/MM/DD`, or `YYYY.MM.DD` (with optional trailing timestamp)
    let bytes = s.as_bytes();
    if bytes.len() >= 10
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && matches!(bytes[4], b'-' | b'/' | b'.')
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[7] == bytes[4]
        && bytes[8..10].iter().all(|b| b.is_ascii_digit())
        && bytes
            .get(10)
            .is_none_or(|&b| !b.is_ascii_digit() && b != b'.')
    {
        let y: u32 = s[0..4].parse().ok()?;
        let m: u32 = s[5..7].parse().ok()?;
        let d: u32 = s[8..10].parse().ok()?;
        return format_ymd(y, m, d);
    }

    // 2. Chinese `YYYY年M月D日` / `YYYY年M月D号`
    if let Some((y_str, rest)) = s.split_once('年') {
        if let Some((m_str, rest2)) = rest.split_once('月') {
            let d_str = rest2.split(['日', '号']).next().unwrap_or(rest2).trim();
            if let (Ok(y), Ok(m), Ok(d)) = (
                y_str.trim().parse::<u32>(),
                m_str.trim().parse::<u32>(),
                d_str.parse::<u32>(),
            ) {
                return format_ymd(y, m, d);
            }
        }
    }

    // 3. `YYYY-M-D`, `YYYY/M/D`, `YYYY.M.D`, OR unambiguous `M/D/YYYY` / `D/M/YYYY` / `D.M.YYYY`
    //    (Ambiguous `<= 12 / <= 12` like `10/01/2026` strictly returns None for epistemic honesty!)
    let head = s.split([' ', '\t', 'T']).next().unwrap_or(s);
    for sep in ['-', '/', '.'] {
        let parts: Vec<&str> = head.split(sep).collect();
        if parts.len() == 3 {
            if parts[0].len() == 4
                && !parts[1].is_empty()
                && parts[1].len() <= 2
                && !parts[2].is_empty()
                && parts[2].len() <= 2
            {
                if let (Ok(y), Ok(m), Ok(d)) = (
                    parts[0].parse::<u32>(),
                    parts[1].parse::<u32>(),
                    parts[2].parse::<u32>(),
                ) {
                    return format_ymd(y, m, d);
                }
            } else if parts[2].len() == 4
                && !parts[0].is_empty()
                && parts[0].len() <= 2
                && !parts[1].is_empty()
                && parts[1].len() <= 2
            {
                if let (Ok(a), Ok(b), Ok(y)) = (
                    parts[0].parse::<u32>(),
                    parts[1].parse::<u32>(),
                    parts[2].parse::<u32>(),
                ) {
                    if a > 12 && (1..=12).contains(&b) {
                        return format_ymd(y, b, a);
                    }
                    if b > 12 && (1..=12).contains(&a) {
                        return format_ymd(y, a, b);
                    }
                }
            }
        }
    }

    // 4. English `Oct 1, 2026` / `October 1, 2026` / `1 Oct 2026` / RFC 5322 `15 Oct 2026 10:23:14 +0800`
    let tokens: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() >= 3 {
        // Month Day Year
        if let Some(m) = parse_english_month(tokens[0]) {
            if let (Ok(d), Ok(y)) = (
                tokens[1]
                    .trim_end_matches(['s', 't', 'n', 'd', 'r', 'h'])
                    .parse::<u32>(),
                tokens[2].trim_end_matches(['.', ';', ')']).parse::<u32>(),
            ) {
                return format_ymd(y, m, d);
            }
        }
        // Day Month Year
        if let Some(m) = parse_english_month(tokens[1]) {
            if let (Ok(d), Ok(y)) = (
                tokens[0]
                    .trim_end_matches(['s', 't', 'n', 'd', 'r', 'h'])
                    .parse::<u32>(),
                tokens[2].trim_end_matches(['.', ';', ')']).parse::<u32>(),
            ) {
                return format_ymd(y, m, d);
            }
        }
    }

    None
}

fn parse_month_day_with_year(raw: &str, year: u32) -> Option<String> {
    let tokens: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() == 2 {
        if let Some(m) = parse_english_month(tokens[0]) {
            if let Ok(d) = tokens[1].parse::<u32>() {
                return format_ymd(year, m, d);
            }
        }
        if let Some(m) = parse_english_month(tokens[1]) {
            if let Ok(d) = tokens[0].parse::<u32>() {
                return format_ymd(year, m, d);
            }
        }
    }
    None
}

fn parse_english_month(tok: &str) -> Option<u32> {
    match tok.trim_end_matches('.').to_ascii_lowercase().as_str() {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

fn format_ymd(y: u32, m: u32, d: u32) -> Option<String> {
    if !(1990..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return None;
    }
    let is_leap = (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    let max_day = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if d > max_day {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn is_customer_block_stop_line(line: &str) -> bool {
    let trimmed = line.trim().trim_end_matches([':', '：']).trim();
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "invoice"
            | "receipt"
            | "summary"
            | "item"
            | "items"
            | "description"
            | "date"
            | "date paid"
            | "order date"
            | "total"
            | "subtotal"
            | "amount"
            | "amount paid"
            | "payment method"
            | "from"
            | "seller"
            | "merchant"
    ) || matches!(
        trimmed,
        "总计" | "合计" | "小计" | "项目" | "商品" | "金额" | "付款方式" | "销售方" | "销方"
    )
}

fn match_email_at(
    lines: &[RealLine],
    idx: usize,
    sender_domain: Option<&str>,
) -> Option<(String, usize)> {
    const EN: &[&str] = &[
        "account email",
        "buyer email",
        "customer email",
        "subscriber email",
        "member email",
        "billed to",
        "bill to",
        "customer",
        "your account",
        "google account",
        "apple account",
        "apple id",
        "user account",
        "account",
        "email",
    ];
    const ZH: &[&str] = &[
        "账号邮箱",
        "绑定邮箱",
        "您的账号",
        "你的账号",
        "您的账户",
        "你的账户",
        "google 账号",
        "google账号",
        "apple 账户",
        "apple账户",
        "apple 账号",
        "apple账号",
        "购买账号",
        "登录账号",
        "订阅账号",
        "付款账号",
        "用户账号",
        "账户信息",
        "用户信息",
        "邮箱",
        "账号",
        "账户",
    ];
    let text = lines[idx].text.trim();
    let mut matched_rest: Option<&str> = None;
    let mut allow_multiline_block = false;

    for &label in EN {
        if let Some(rest) = strip_label_ascii(text, label) {
            matched_rest = Some(rest);
            allow_multiline_block = matches!(
                label,
                "bill to"
                    | "billed to"
                    | "customer"
                    | "your account"
                    | "apple id"
                    | "apple account"
            );
            break;
        }
    }
    if matched_rest.is_none() {
        for &label in ZH {
            let stripped = if label.is_ascii() {
                strip_label_ascii(text, label)
            } else {
                strip_label_zh_delimited(text, label)
            };
            if let Some(rest) = stripped {
                matched_rest = Some(rest);
                allow_multiline_block = matches!(
                    label,
                    "账户信息" | "用户信息" | "apple 账户" | "apple账户" | "您的账号" | "你的账号"
                );
                break;
            }
        }
    }

    let rest = matched_rest?;
    if let Some(email) = first_email_token(rest) {
        if !is_non_customer_email(&email, sender_domain) {
            return Some((email, 0));
        }
    }
    let max_lookahead = if allow_multiline_block { 5 } else { 1 };
    if rest.is_empty() || allow_multiline_block {
        for step in 1..=max_lookahead {
            let Some(next_line) = lines.get(idx + step) else {
                break;
            };
            let next = next_line.text.trim();
            if step > 1 && is_customer_block_stop_line(next) {
                break;
            }
            if let Some(email) = first_email_token(next) {
                if !is_non_customer_email(&email, sender_domain) {
                    return Some((email, step));
                }
            }
        }
    }
    None
}

fn is_free_webmail_domain(domain: &str) -> bool {
    matches!(
        domain,
        "gmail.com"
            | "googlemail.com"
            | "outlook.com"
            | "hotmail.com"
            | "live.com"
            | "icloud.com"
            | "me.com"
            | "mac.com"
            | "qq.com"
            | "foxmail.com"
            | "163.com"
            | "126.com"
            | "yeah.net"
            | "sina.com"
            | "sohu.com"
            | "yahoo.com"
            | "proton.me"
            | "protonmail.com"
            | "fastmail.com"
            | "example.com"
            | "example.org"
            | "example.net"
    )
}

fn is_non_customer_email(email: &str, sender_domain: Option<&str>) -> bool {
    let low = email.to_ascii_lowercase();
    let Some((local, domain)) = low.split_once('@') else {
        return false;
    };
    let local_norm: String = local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if local_norm.contains("noreply")
        || local_norm.contains("donotreply")
        || local_norm.contains("noemail")
        || local_norm.contains("postmaster")
        || local_norm.contains("mailerdaemon")
    {
        return true;
    }
    // Check base local part before `+` tag (`invoice+statements@...`)
    let base_local = local.split('+').next().unwrap_or(local);
    let base_norm: String = base_local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if matches!(
        base_norm.as_str(),
        "support"
            | "help"
            | "helpdesk"
            | "billing"
            | "invoice"
            | "invoices"
            | "receipt"
            | "receipts"
            | "payment"
            | "payments"
            | "service"
            | "services"
            | "customer"
            | "customercare"
            | "customerservice"
            | "info"
            | "hello"
            | "contact"
            | "team"
            | "admin"
            | "system"
            | "notice"
            | "notify"
            | "notification"
            | "notifications"
            | "mailer"
            | "mail"
            | "bounce"
            | "accounts"
            | "security"
            | "privacy"
            | "legal"
            | "feedback"
            | "sales"
            | "orders"
            | "order"
            | "store"
            | "auto"
            | "automated"
            | "reply"
            | "confirm"
            | "confirmation"
            | "subscriptions"
            | "newsletter"
            | "marketing"
            | "ar"
    ) {
        return true;
    }
    if let Some(sdom) = sender_domain {
        if !is_free_webmail_domain(sdom) && domain_matches_root(domain, sdom) {
            return true;
        }
    }
    false
}

fn domain_matches_root(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

fn first_email_token(s: &str) -> Option<String> {
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；')) {
        let cleaned = tok.trim_matches(|c: char| {
            matches!(
                c,
                '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '.' | ':' | '：' | '。'
            )
        });
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !cleaned.contains("..")
            {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

// --- Metadata Hint Extraction ---

fn extract_sender_domain(from_header: Option<&str>) -> Option<String> {
    let email = first_email_token(from_header?)?;
    let (_, domain) = email.split_once('@')?;
    Some(domain.to_ascii_lowercase())
}

fn extract_sender_display_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip `<email@domain>` or `(email@domain)` suffix if present
    let base = if let Some(lt) = trimmed.find('<') {
        trimmed[..lt].trim()
    } else if let Some(lp) = trimmed.find('(') {
        if trimmed[lp..].contains('@') {
            trimmed[..lp].trim()
        } else {
            trimmed
        }
    } else if trimmed.contains('@') {
        // Bare email address -> derive brand from non-webmail/non-ESP domain
        if let Some(email) = first_email_token(trimmed) {
            return brand_from_sender_domain(&email);
        }
        return None;
    } else {
        trimmed
    };

    let unquoted = base
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '“' | '”' | '<' | '>'))
        .trim();
    if unquoted.is_empty() {
        if let Some(email) = first_email_token(trimmed) {
            return brand_from_sender_domain(&email);
        }
        return None;
    }

    // Strip generic transactional department suffixes when preceded by a real brand name
    let mut name = unquoted.to_string();
    for suffix in [
        " Billing",
        " Receipts",
        " Receipt",
        " Payments",
        " Payment",
        " Support",
        " Notifications",
        " Notification",
        " No-Reply",
        " NoReply",
        " Team",
        " Accounts",
        " 账单",
        " 通知",
        " 客服",
    ] {
        if name.len() > suffix.len()
            && name.is_char_boundary(name.len() - suffix.len())
            && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        {
            let stem = name[..name.len() - suffix.len()].trim();
            if stem.chars().count() >= 2 {
                name = stem.to_string();
            }
        }
    }
    let cleaned = clean_hint_value(&name);
    if is_plausible_vendor(&cleaned) {
        Some(cleaned)
    } else {
        None
    }
}

fn brand_from_sender_domain(email: &str) -> Option<String> {
    let (_, domain_raw) = email.split_once('@')?;
    let domain = domain_raw.to_ascii_lowercase();
    if is_free_webmail_domain(&domain) {
        return None;
    }
    let parts: Vec<&str> = domain.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    // Pick registrable SLD (handle `.co.uk`, `.com.cn`, etc.)
    let sld_idx = if parts.len() >= 3
        && matches!(
            parts[parts.len() - 2],
            "co" | "com" | "net" | "org" | "gov" | "edu"
        )
        && parts[parts.len() - 1].len() == 2
    {
        parts.len() - 3
    } else {
        parts.len() - 2
    };
    let sld = parts[sld_idx];
    if matches!(
        sld,
        "amazonses"
            | "sendgrid"
            | "mailgun"
            | "postmarkapp"
            | "mandrillapp"
            | "sparkpostmail"
            | "mailchimp"
            | "resend"
            | "stripe"
            | "paypal"
            | "paddle"
    ) || sld.len() < 2
    {
        return None;
    }
    let mut chars = sld.chars();
    let first = chars.next()?.to_ascii_uppercase();
    let titled = format!("{first}{}", chars.as_str());
    if is_plausible_vendor(&titled) {
        Some(titled)
    } else {
        None
    }
}

fn extract_vendor_from_title_or_heading(raw: &str) -> Option<String> {
    let cleaned_title = crate::html_dom::strip_webmail_title_suffix(raw);
    let mut s = cleaned_title.trim();
    for hdr in ["subject:", "subject：", "主题:", "主题："] {
        if s.len() >= hdr.len()
            && s.is_char_boundary(hdr.len())
            && s[..hdr.len()].eq_ignore_ascii_case(hdr)
        {
            s = s[hdr.len()..].trim();
            break;
        }
    }
    if s.is_empty() || s.chars().count() > 140 {
        return None;
    }
    let low = s.to_ascii_lowercase();

    // Pattern 1 (EN): `Receipt from <V>`, `Invoice from <V>`, `Your receipt from <V>`, `Payment to <V>`, `You sent a payment ... to <V>`
    for prefix in [
        "payment receipt from ",
        "order receipt from ",
        "your receipt from ",
        "your invoice from ",
        "tax invoice from ",
        "receipt from ",
        "invoice from ",
        "thanks for your payment to ",
        "thank you for your payment to ",
        "payment to ",
        "your subscription to ",
    ] {
        if let Some(pos) = low.find(prefix) {
            let tail = &s[pos + prefix.len()..];
            if let Some(v) = clean_extracted_title_vendor(tail) {
                return Some(v);
            }
        }
    }
    if let Some(pos) = low.find("you sent a payment of ") {
        let tail = &s[pos + "you sent a payment of ".len()..];
        let tail_low = tail.to_ascii_lowercase();
        if let Some(to_pos) = tail_low.find(" to ") {
            if let Some(v) = clean_extracted_title_vendor(&tail[to_pos + 4..]) {
                return Some(v);
            }
        }
    }

    // Pattern 2 (EN): `Your <V> receipt` / `Your <V> invoice` / `<V> Payment Receipt` / `<V> Receipt`
    let stripped_your = if low.starts_with("your ") { &s[5..] } else { s };
    let stripped_low = stripped_your.to_ascii_lowercase();
    for suffix in [
        " order receipt",
        " payment receipt",
        " payment confirmation",
        " billing statement",
        " store receipt",
        " tax invoice",
        " receipt",
        " invoice",
    ] {
        if let Some(pos) = stripped_low.find(suffix) {
            let before = stripped_your[..pos].trim();
            if !before.is_empty() && before.chars().count() <= 48 {
                if let Some(v) = clean_extracted_title_vendor(before) {
                    return Some(v);
                }
            }
        }
    }

    // Pattern 3 (ZH): `您来自 <V> 的收据` / `来自 <V> 的 <P> 订阅` / `您的 <V> 收据` / `<V> 电子收据`
    if let Some(pos) = s.find("来自") {
        let after = s[pos + "来自".len()..].trim();
        if let Some((mid, rest)) = after.split_once('的') {
            let mid_clean = clean_extracted_title_vendor(mid);
            // Special structure: `您已续订来自 Google LLC 的 Google One 订阅` -> prefer the product name when seller is a processor!
            let rest_trimmed = rest.trim();
            if let Some(prod_before) = rest_trimmed
                .strip_suffix("订阅")
                .or_else(|| rest_trimmed.split_once("订阅").map(|(l, _)| l))
            {
                if let Some(prod) = clean_extracted_title_vendor(prod_before) {
                    if mid_clean.as_deref().is_some_and(is_payment_processor_name) {
                        return Some(prod);
                    }
                }
            }
            if let Some(v) = mid_clean {
                return Some(v);
            }
        }
    }
    let zh_body = s
        .strip_prefix("您的")
        .or_else(|| s.strip_prefix("你的"))
        .unwrap_or(s)
        .trim();
    for suffix in [
        "订单收据",
        "电子收据",
        "付款收据",
        "收据",
        "账单",
        "支付凭证",
    ] {
        if let Some(pos) = zh_body.find(suffix) {
            let before = zh_body[..pos].trim();
            if !before.is_empty() && before.chars().count() <= 40 {
                if let Some(v) = clean_extracted_title_vendor(before) {
                    return Some(v);
                }
            }
        }
    }

    None
}

fn clean_extracted_title_vendor(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    // Cut at trailing metadata separators: `#1234`, `from Oct 15`, `on Google Play`, `for ...`, sentence period
    for stopper in [
        " #",
        " (#",
        " on google play",
        " from ",
        " for ",
        " - ",
        " | ",
        " (",
        "（",
        ". ",
        "。",
        "!",
        "！",
    ] {
        let low = s.to_ascii_lowercase();
        if let Some(pos) = low.find(stopper) {
            if pos >= 2 {
                s = &s[..pos];
            }
        }
    }
    let cleaned = clean_hint_value(s.trim_matches(|c: char| {
        matches!(c, '"' | '\'' | '.' | ',' | ':' | '：' | '-' | '–' | '—')
    }));
    if is_plausible_vendor(&cleaned) {
        Some(cleaned)
    } else {
        None
    }
}

fn extract_date_from_title_or_subject(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    // Check parenthesized date like `您的 Google Play 订单收据（2026年10月15日）`
    for (open, close) in [('（', '）'), ('(', ')')] {
        if let Some(start) = s.find(open) {
            let tail = &s[start + open.len_utf8()..];
            if let Some(end) = tail.find(close) {
                if let Some(d) = parse_date_token(&tail[..end]) {
                    return Some(d);
                }
            }
        }
    }
    // Check `from <date>` / `on <date>` / `for <date>`
    let low = s.to_ascii_lowercase();
    for marker in [" from ", " on ", " - ", ": "] {
        if let Some(pos) = low.rfind(marker) {
            if let Some(d) = parse_date_token(&s[pos + marker.len()..]) {
                return Some(d);
            }
        }
    }
    None
}

fn is_implicit_footer_marker(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    low.starts_with("© ")
        || low.starts_with("copyright ")
        || low.starts_with("all rights reserved")
        || low.starts_with("unsubscribe")
        || low.starts_with("manage your notification")
        || low.starts_with("this email was sent to ")
        || low.starts_with("you received this email because")
        || line.starts_with("本邮件由系统自动发送")
        || line.starts_with("请勿直接回复")
        || line.starts_with("版权所有")
}

fn extract_recipient_email_from_sentence(
    line: &str,
    sender_domain: Option<&str>,
) -> Option<String> {
    let low = line.to_ascii_lowercase();
    let is_sent_to = low.contains("this email was sent to ")
        || low.contains("email was sent to ")
        || low.contains("receipt sent to ")
        || low.contains("sent to ")
        || low.contains("subscribed with ")
        || line.contains("此邮件发送至")
        || line.contains("已发送至")
        || line.contains("邮件发送至");
    if !is_sent_to {
        return None;
    }
    let email = first_email_token(line)?;
    if !email.contains('*') && !is_non_customer_email(&email, sender_domain) {
        Some(email)
    } else {
        None
    }
}

fn extract_hints_with_ctx(
    lines: &[RealLine],
    period: Option<&(String, String)>,
    adopted_amount: Option<&(String, String, String)>,
    yen_currency: &'static str,
    ctx: &DocContext<'_>,
) -> ExtractedHints {
    let mut hints = ExtractedHints::default();
    let mut processor_vendor_fallback: Option<String> = None;
    let mut app_vendor: Option<String> = None;
    let mut email_account: Option<String> = None;
    let mut fallback_account: Option<String> = None;
    let mut header_to_email: Option<String> = None;
    let mut sentence_recipient_email: Option<String> = None;
    let mut tier1_date: Option<String> = None;
    let mut tier2_date: Option<String> = None;

    let sender_domain = extract_sender_domain(ctx.email_headers.and_then(|h| h.from.as_deref()));

    const VENDOR_LABELS_EN: &[&str] = &[
        "merchant",
        "vendor",
        "billed by",
        "issued by",
        "seller",
        "from",
        "provider",
        "company",
    ];
    const VENDOR_LABELS_ZH: &[&str] = &[
        "收款方名称",
        "收款方",
        "商户名称",
        "商家名称",
        "销售方名称",
        "销方名称",
        "卖方名称",
        "服务提供方",
        "开票单位",
        "开票方",
        "销售方",
        "销方",
        "卖方",
        "商户",
        "商家",
        "服务商",
    ];
    const PLAN_LABELS_EN: &[&str] = &[
        "plan",
        "subscription",
        "product",
        "item",
        "description",
        "service",
        "membership",
    ];
    const PLAN_LABELS_ZH: &[&str] = &[
        "套餐",
        "订阅项目",
        "订阅方案",
        "订阅名称",
        "货物或应税劳务、服务名称",
        "项目名称",
        "商品名称",
        "服务名称",
        "服务项目",
        "商品说明",
        "购买项目",
        "订阅",
    ];
    // Tier 1: explicit payment / order / invoice / issue dates (NEVER future renewal dates!)
    const DATE_LABELS_EN_T1: &[&str] = &[
        "date paid",
        "payment date",
        "date of issue",
        "date issued",
        "issue date",
        "issued on",
        "invoice date",
        "receipt date",
        "order date",
        "purchase date",
        "date of purchase",
        "purchased on",
        "transaction date",
        "billing date",
        "statement date",
        "billed on",
        "charged on",
        "paid on",
        "renewed on",
    ];
    const DATE_LABELS_EN_T2: &[&str] = &["date", "issued", "created", "sent on", "sent"];
    const DATE_LABELS_ZH_T1: &[&str] = &[
        "开票日期",
        "订购时间",
        "订购日期",
        "订单时间",
        "订单日期",
        "购买日期",
        "购买时间",
        "下单日期",
        "下单时间",
        "支付完成时间",
        "支付时间",
        "支付日期",
        "付款时间",
        "付款日期",
        "交易时间",
        "交易日期",
        "成交时间",
        "账单日期",
        "账单时间",
        "扣款时间",
        "扣款日期",
        "扣费时间",
        "扣费日期",
        "消费时间",
        "消费日期",
        "开具日期",
        "收据日期",
    ];
    const DATE_LABELS_ZH_T2: &[&str] = &["日期", "发件时间", "发送时间", "创建时间", "时间"];

    let mut in_implicit_footer = false;
    let mut party_block: u8 = 0; // 0 = neutral, 1 = buyer (购买方), 2 = seller (销售方)

    for idx in 0..lines.len() {
        let t = lines[idx].text.trim();
        let cjk_t = collapse_cjk_spaces(t);
        let next_line = lines.get(idx + 1).map(|l| l.text.trim());

        let is_footer = ctx
            .line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if is_implicit_footer_marker(t) {
            in_implicit_footer = true;
        }

        // Capture footer "This email was sent to <email>" recipient fallback before skipping footer!
        if sentence_recipient_email.is_none() {
            sentence_recipient_email =
                extract_recipient_email_from_sentence(t, sender_domain.as_deref());
        }
        if is_footer {
            continue;
        }

        // Track Chinese e-fapiao buyer vs seller sections (`购买方信息` vs `销售方信息`)
        if cjk_t.starts_with("购买方") || cjk_t == "购方" || cjk_t == "购方信息" {
            party_block = 1;
        } else if cjk_t.starts_with("销售方") || cjk_t == "销方" || cjk_t == "销方信息" {
            party_block = 2;
        } else if cjk_t.starts_with("项目名称")
            || cjk_t.starts_with("价税合计")
            || cjk_t.starts_with("备注")
        {
            party_block = 0;
        }

        // 1. Vendor KV extraction
        if hints.vendor.is_none() {
            for &lbl in VENDOR_LABELS_EN {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let extracted = extract_sender_display_name(candidate)
                        .unwrap_or_else(|| clean_hint_value(candidate));
                    if is_plausible_vendor(&extracted) {
                        if is_payment_processor_name(&extracted) {
                            processor_vendor_fallback.get_or_insert(extracted);
                        } else {
                            hints.vendor = Some(extracted);
                            break;
                        }
                    }
                }
            }
        }
        if hints.vendor.is_none() {
            for &lbl in VENDOR_LABELS_ZH {
                // Strictly require `:` / `：` / standalone header so `销售方信息` NEVER yields `"信息"`!
                if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_vendor(&v) {
                        if is_payment_processor_name(&v) {
                            processor_vendor_fallback.get_or_insert(v);
                        } else {
                            hints.vendor = Some(v);
                            break;
                        }
                    }
                }
            }
        }
        // Inside Chinese e-fapiao seller block (`销售方信息`), `名称：某某公司` is the seller!
        if hints.vendor.is_none() && party_block == 2 {
            if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, "名称") {
                let candidate = if rest.is_empty() {
                    next_line.unwrap_or("")
                } else {
                    rest
                };
                let v = clean_hint_value(candidate);
                if is_plausible_vendor(&v) {
                    hints.vendor = Some(v);
                }
            }
        }

        // Capture explicit App / Application KV row (e.g. Apple App Store `App | Google One`)
        if app_vendor.is_none() {
            for &lbl in ["app", "application"].iter() {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_vendor(&v) && !is_payment_processor_name(&v) {
                        app_vendor = Some(v);
                        break;
                    }
                }
            }
        }

        // Capture Thunderbird / exported-HTML `To: <email>` header recipient fallback (top 15 lines only)
        if header_to_email.is_none() && idx < 15 {
            let rest_opt = strip_label_ascii_kv(t, "to")
                .or_else(|| strip_label_zh_strict_colon(&cjk_t, "收件人"));
            if let Some(rest) = rest_opt {
                let candidate = if rest.is_empty() {
                    next_line.unwrap_or("")
                } else {
                    rest
                };
                if let Some(email) = first_email_token(candidate) {
                    if !email.contains('*') && !is_non_customer_email(&email, sender_domain.as_deref())
                    {
                        header_to_email = Some(email);
                    }
                }
            }
        }

        // 2. Plan KV extraction
        if hints.plan_name.is_none() {
            for &lbl in PLAN_LABELS_EN {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_plan_name(&v) {
                        hints.plan_name = Some(v);
                        break;
                    }
                }
            }
        }
        if hints.plan_name.is_none() {
            for &lbl in PLAN_LABELS_ZH {
                if let Some(rest) = strip_label_zh_delimited(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_plan_name(&v) {
                        hints.plan_name = Some(v);
                        break;
                    }
                }
            }
        }

        // 3. Account email & label
        if email_account.is_none() {
            if let Some((email, _)) = match_email_at(lines, idx, sender_domain.as_deref()) {
                if !email.contains('*') {
                    email_account = Some(email);
                }
            }
        }
        if fallback_account.is_none() {
            if let Some(lbl) = match_account_label_at(lines, idx, sender_domain.as_deref()) {
                fallback_account = Some(lbl);
            }
        }

        // 4. Tiered bill_date extraction
        if tier1_date.is_none() {
            if let Some((_, _, Some(inline_d))) = match_inline_money_paid_on(t, yen_currency) {
                tier1_date = Some(inline_d);
            }
        }
        if tier1_date.is_none() {
            for &lbl in DATE_LABELS_EN_T1 {
                if let Some(rest) = strip_label_ascii(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier1_date = Some(d);
                        break;
                    }
                }
            }
        }
        if tier1_date.is_none() {
            for &lbl in DATE_LABELS_ZH_T1 {
                if let Some(rest) = strip_label_zh(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier1_date = Some(d);
                        break;
                    }
                }
            }
        }
        if tier1_date.is_none() && tier2_date.is_none() && !is_future_or_renewal_date_line(t) {
            for &lbl in DATE_LABELS_EN_T2 {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier2_date = Some(d);
                        break;
                    }
                }
            }
            if tier2_date.is_none() {
                for &lbl in DATE_LABELS_ZH_T2 {
                    if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, lbl) {
                        let candidate = if rest.is_empty() {
                            next_line.unwrap_or("")
                        } else {
                            rest
                        };
                        if let Some(d) = parse_date_token(candidate) {
                            tier2_date = Some(d);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Tier 3 date fallbacks: MIME Date header or Subject/Title date
    let tier3_date = ctx
        .email_headers
        .and_then(|h| h.date.as_deref())
        .and_then(parse_date_token)
        .or_else(|| {
            ctx.email_headers
                .and_then(|h| h.subject.as_deref())
                .and_then(extract_date_from_title_or_subject)
        })
        .or_else(|| {
            ctx.title
                .as_deref()
                .and_then(extract_date_from_title_or_subject)
        });
    hints.bill_date = tier1_date.or(tier2_date).or(tier3_date);

    // Account label fallback chain: explicit email -> explicit label -> MIME recipient -> footer "sent to"
    let mime_recipient_email = ctx.email_headers.and_then(|h| {
        h.delivered_to
            .as_deref()
            .and_then(first_email_token)
            .or_else(|| h.to.as_deref().and_then(first_email_token))
            .filter(|e| !e.contains('*') && !is_non_customer_email(e, sender_domain.as_deref()))
    });
    hints.account_label = email_account
        .or(fallback_account)
        .or(mime_recipient_email)
        .or(header_to_email)
        .or(sentence_recipient_email);

    // Structured 2D HTML table -> flat table -> Chinese `*类别*商品` -> amount-row plan extraction
    let mut item_price_line: Option<String> = None;
    if let Some((table_plan, price_ctx)) = extract_plan_from_html_tables(&ctx.tables, yen_currency)
    {
        if should_prefer_plan_candidate(hints.plan_name.as_deref(), &table_plan) {
            hints.plan_name = Some(table_plan);
        }
        item_price_line = price_ctx;
    }
    if let Some((table_plan, price_ctx)) = extract_plan_from_item_table(lines, yen_currency) {
        if should_prefer_plan_candidate(hints.plan_name.as_deref(), &table_plan) {
            hints.plan_name = Some(table_plan);
        }
        if item_price_line.is_none() {
            item_price_line = price_ctx;
        }
    }
    if hints.plan_name.is_none() {
        if let Some(fapiao_plan) = extract_chinese_tax_category_item(lines) {
            hints.plan_name = Some(fapiao_plan);
        }
    }
    if hints.plan_name.is_none() {
        if let Some((row_plan, price_ctx)) =
            extract_plan_from_amount_row(lines, adopted_amount, yen_currency, &ctx.line_sections)
        {
            hints.plan_name = Some(row_plan);
            if item_price_line.is_none() {
                item_price_line = price_ctx;
            }
        }
    }

    // Prefer explicit third-party `App` row (e.g. `App: Google One`) over storefront `From: Apple`
    if let Some(app) = app_vendor {
        let current_is_storefront = hints
            .vendor
            .as_deref()
            .is_none_or(|v| v.eq_ignore_ascii_case("apple") || is_payment_processor_name(v));
        if current_is_storefront && !app.eq_ignore_ascii_case("apple") {
            hints.vendor = Some(app);
        }
    }

    // Tiered general vendor resolution (structural sources BEFORE any dictionary fallback!)
    // Tier 2: Title / MIME Subject / HTML headings / top 12 body lines (`Receipt from <V>`, `Payment to <V>`, `来自 <V> 的...`)
    if hints.vendor.is_none() {
        let mut title_sources: Vec<&str> = Vec::new();
        if let Some(subj) = ctx.email_headers.and_then(|h| h.subject.as_deref()) {
            title_sources.push(subj);
        }
        if let Some(title) = ctx.title.as_deref() {
            title_sources.push(title);
        }
        for h in &ctx.headings {
            title_sources.push(h.as_str());
        }
        for (idx, l) in lines.iter().take(12).enumerate() {
            if ctx
                .line_sections
                .get(idx)
                .is_none_or(|&s| s != crate::html_dom::LineSection::Footer)
            {
                title_sources.push(l.text.as_str());
            }
        }
        for src in title_sources {
            if let Some(v) = extract_vendor_from_title_or_heading(src) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                    break;
                }
            }
        }
    }

    // Tier 3: MIME `From:` header display name / sender domain
    if hints.vendor.is_none() {
        if let Some(from_hdr) = ctx.email_headers.and_then(|h| h.from.as_deref()) {
            if let Some(v) = extract_sender_display_name(from_hdr) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                }
            }
        }
    }

    // Tier 4: Header `<img alt="...">` logo brand name
    if hints.vendor.is_none() {
        for alt in &ctx.header_img_alts {
            let v = clean_hint_value(alt);
            if is_plausible_vendor(&v) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                    break;
                }
            }
        }
    }

    // Tier 4.5: Unlabeled top-left sender organization block appearing before `Bill to` /
    // `Billed to` / `Invoice to` / `Customer` on Stripe-style & generic SaaS PDFs/HTMLs.
    if hints.vendor.is_none() {
        if let Some(v) = extract_vendor_before_bill_to(lines, &ctx.line_sections) {
            hints.vendor = Some(v);
        }
    }

    // Tier 5: Word-boundary `KNOWN_VENDORS` strictly scoped to non-footer text (primarily for
    // category enrichment & last-resort vendor resolution when structural cues are absent)
    let non_footer_text = collect_non_footer_text(lines, ctx);
    let non_footer_lower = non_footer_text.to_ascii_lowercase();
    let non_footer_no_powered = non_footer_lower
        .replace("powered by stripe", "")
        .replace("download on the apple app store", "")
        .replace("get it on google play", "")
        .replace("apple pay", "")
        .replace("google pay", "");

    const KNOWN_VENDORS: &[(&str, &str, &str)] = &[
        ("openai", "OpenAI", "AI 工具"),
        ("chatgpt", "OpenAI", "AI 工具"),
        ("anthropic", "Anthropic", "AI 工具"),
        ("claude", "Anthropic", "AI 工具"),
        ("xai", "xAI", "AI 工具"),
        ("grok", "xAI", "AI 工具"),
        ("cursor", "Cursor", "开发工具"),
        ("github", "GitHub", "开发工具"),
        ("jetbrains", "JetBrains", "开发工具"),
        ("vercel", "Vercel", "云服务"),
        ("cloudflare", "Cloudflare", "云服务"),
        ("amazon web services", "AWS", "云服务"),
        ("google cloud", "Google Cloud", "云服务"),
        ("google one", "Google One", "云存储"),
        ("icloud", "Apple iCloud", "云存储"),
        ("apple", "Apple", "数字服务"),
        ("netflix", "Netflix", "影音娱乐"),
        ("spotify", "Spotify", "影音娱乐"),
        ("youtube", "YouTube", "影音娱乐"),
        ("notion", "Notion", "办公效率"),
        ("figma", "Figma", "设计办公"),
        ("adobe", "Adobe", "设计办公"),
        ("microsoft 365", "Microsoft 365", "办公效率"),
        ("dropbox", "Dropbox", "云存储"),
        ("1password", "1Password", "安全工具"),
        ("steam", "Steam", "游戏娱乐"),
        ("阿里云", "阿里云", "云服务"),
        ("腾讯云", "腾讯云", "云服务"),
        ("华为云", "华为云", "云服务"),
        ("百度网盘", "百度网盘", "云存储"),
        ("金山办公", "WPS", "办公效率"),
        ("wps", "WPS", "办公效率"),
        ("哔哩哔哩", "哔哩哔哩", "影音娱乐"),
        ("腾讯视频", "腾讯视频", "影音娱乐"),
        ("爱奇艺", "爱奇艺", "影音娱乐"),
        ("网易云音乐", "网易云音乐", "影音娱乐"),
        ("qq音乐", "QQ音乐", "影音娱乐"),
        ("京东", "京东", "购物会员"),
        ("stripe", "Stripe", "软件服务"),
    ];
    let vendor_and_plan_lower = format!(
        "{} {}",
        hints.vendor.as_deref().unwrap_or(""),
        hints.plan_name.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();
    for &(needle, display, cat) in KNOWN_VENDORS {
        let matched_vp = if needle.is_ascii() {
            contains_ascii_word(&vendor_and_plan_lower, needle)
        } else {
            vendor_and_plan_lower.contains(needle)
        };
        let matched_doc = if needle.is_ascii() {
            contains_ascii_word(&non_footer_no_powered, needle)
        } else {
            non_footer_text.contains(needle)
        };
        if matched_vp || (hints.vendor.is_none() && matched_doc) {
            if hints.vendor.is_none() {
                if needle == "stripe" {
                    if let Some(proc_vendor) = processor_vendor_fallback.take() {
                        hints.vendor = Some(proc_vendor);
                    } else {
                        hints.vendor = Some(display.to_string());
                    }
                } else {
                    hints.vendor = Some(display.to_string());
                }
            }
            if hints.category.is_none() {
                hints.category = Some(cat.to_string());
            }
            break;
        }
    }
    if hints.vendor.is_none() {
        hints.vendor = processor_vendor_fallback;
    }

    // Tiered billing cycle inference:
    // 1. Adopted period length -> 2. Priority snippets (amount/item/plan) -> 3. Non-footer billing lines (conflict -> None)
    let mut priority_snippets: Vec<&str> = Vec::new();
    if let Some((_, _, excerpt)) = adopted_amount {
        priority_snippets.push(excerpt.as_str());
    }
    if let Some(ref price_ctx) = item_price_line {
        priority_snippets.push(price_ctx.as_str());
    }
    if let Some(ref plan) = hints.plan_name {
        priority_snippets.push(plan.as_str());
    }
    hints.billing_cycle =
        infer_billing_cycle(lines, &ctx.line_sections, period, &priority_snippets);
    hints.promo_schedule = extract_promo_schedule(
        lines,
        &ctx.line_sections,
        adopted_amount,
        hints.bill_date.as_deref(),
        hints.billing_cycle.as_deref(),
        yen_currency,
    );
    hints
}

fn find_all_money_tokens_in_str(s: &str, yen_currency: &'static str) -> Vec<(usize, &'static str, String)> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if let Some((cur, amt)) = try_parse_money_at(s, i, yen_currency) {
            out.push((i, cur, amt));
            // Advance past the entire matched money expression (prefix symbol/code + number + suffix code)
            // without stopping at internal thousand commas (`2,049.99`) or decimals.
            let mut j = i;
            let mut seen_digit = false;
            while j < bytes.len() {
                if !s.is_char_boundary(j) {
                    j += 1;
                    continue;
                }
                let ch = s[j..].chars().next().unwrap();
                if ch.is_ascii_digit() {
                    seen_digit = true;
                    j += ch.len_utf8();
                    continue;
                }
                if !seen_digit {
                    // Prefix currency symbol / code / space before first digit
                    if ch.is_ascii_alphabetic()
                        || matches!(ch, '$' | '€' | '£' | '¥' | '￥' | '₩' | '₺' | ' ' | '\t')
                    {
                        j += ch.len_utf8();
                        continue;
                    }
                    break;
                }
                // Inside numeric part: consume `.` or `,` only when followed by a digit
                if matches!(ch, '.' | ',')
                    && s[j + 1..]
                        .chars()
                        .next()
                        .is_some_and(|n| n.is_ascii_digit())
                {
                    j += 1;
                    continue;
                }
                break;
            }
            // Optional trailing currency code / unit (e.g. ` TL`, ` USD`, `元`, `円`)
            let mut k = j;
            while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                k += 1;
            }
            let suffix_tail = &s[k..];
            let alpha_len = suffix_tail
                .bytes()
                .take_while(|b| b.is_ascii_alphabetic())
                .count();
            if (2..=3).contains(&alpha_len)
                && normalize_currency(&suffix_tail[..alpha_len]).is_some()
                && suffix_tail[alpha_len..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphabetic())
            {
                j = k + alpha_len;
            } else if let Some(ch) = suffix_tail.chars().next() {
                if matches!(ch, '元' | '圆' | '円' | '₺') {
                    j = k + ch.len_utf8();
                }
            }
            i = j.max(i + s[i..].chars().next().map_or(1, char::len_utf8));
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn find_date_in_str(s: &str) -> Option<String> {
    let mut prev: Option<char> = None;
    for (pos, ch) in s.char_indices() {
        let is_boundary = prev.is_none_or(|p| !p.is_ascii_alphanumeric());
        prev = Some(ch);
        if !is_boundary {
            continue;
        }
        if ch.is_ascii_digit() {
            if let Some(iso) = parse_date_token(&s[pos..]) {
                return Some(iso);
            }
        } else if ch.is_ascii_alphabetic() {
            let word_end = s[pos..]
                .find(|c: char| !c.is_ascii_alphabetic() && c != '.')
                .unwrap_or(s.len() - pos);
            if word_end >= 3 && parse_english_month(&s[pos..pos + word_end]).is_some() {
                if let Some(iso) = parse_date_token(&s[pos..]) {
                    return Some(iso);
                }
            }
        }
    }
    None
}

fn convert_duration_to_cycles(n: u32, unit: &str, billing_cycle: Option<&str>) -> Option<u32> {
    if n == 0 || n > 120 {
        return None;
    }
    let cycles = match unit {
        "cycle" => n,
        "month" => match billing_cycle {
            None | Some("monthly") => n,
            Some("quarterly") if n % 3 == 0 => n / 3,
            Some("yearly") if n % 12 == 0 => n / 12,
            _ => return None,
        },
        "week" => match billing_cycle {
            None | Some("weekly") => n,
            _ => return None,
        },
        "year" => match billing_cycle {
            None | Some("yearly") => n,
            Some("monthly") => n.saturating_mul(12),
            Some("quarterly") => n.saturating_mul(4),
            _ => return None,
        },
        _ => return None,
    };
    if (1..=60).contains(&cycles) {
        Some(cycles)
    } else {
        None
    }
}

fn parse_en_count_prefix(s: &str) -> Option<(u32, &str)> {
    let s = s.trim_start();
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let n = s[..digit_len].parse::<u32>().ok()?;
        let rest = &s[digit_len..];
        if rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        return Some((n, rest));
    }
    let word_len = s.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if word_len == 0 {
        return None;
    }
    let word = s[..word_len].to_ascii_lowercase();
    let n = match word.as_str() {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        _ => return None,
    };
    Some((n, &s[word_len..]))
}

fn parse_en_duration_unit(s: &str) -> Option<&'static str> {
    let mut rest = s.trim_start_matches([' ', '\t', '-']);
    if let Some(after_billing) = strip_prefix_ignore_ascii_case(rest, "billing") {
        if after_billing
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_whitespace() || c == '-')
        {
            rest = after_billing.trim_start_matches([' ', '\t', '-']);
        }
    }
    let word_len = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if word_len == 0 {
        return None;
    }
    match rest[..word_len].to_ascii_lowercase().as_str() {
        "month" | "months" | "mo" | "mos" => Some("month"),
        "week" | "weeks" | "wk" | "wks" => Some("week"),
        "year" | "years" | "yr" | "yrs" => Some("year"),
        "cycle" | "cycles" => Some("cycle"),
        _ => None,
    }
}

fn parse_zh_count_prefix(s: &str) -> Option<(u32, &str)> {
    let s = s.trim_start();
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let n = s[..digit_len].parse::<u32>().ok()?;
        return Some((n, &s[digit_len..]));
    }
    const ZH_NUMS: &[(&str, u32)] = &[
        ("十二", 12),
        ("十一", 11),
        ("十", 10),
        ("九", 9),
        ("八", 8),
        ("七", 7),
        ("六", 6),
        ("五", 5),
        ("四", 4),
        ("三", 3),
        ("两", 2),
        ("二", 2),
        ("一", 1),
    ];
    for &(tok, n) in ZH_NUMS {
        if let Some(rest) = s.strip_prefix(tok) {
            return Some((n, rest));
        }
    }
    None
}

fn parse_zh_duration_unit(s: &str) -> Option<&'static str> {
    let s = s.trim_start();
    if s.starts_with("个月") || s.starts_with('月') {
        Some("month")
    } else if s.starts_with("周") || s.starts_with("星期") {
        Some("week")
    } else if s.starts_with('年') {
        Some("year")
    } else if s.starts_with('期') || s.starts_with("个账单周期") || s.starts_with("个计费周期") {
        Some("cycle")
    } else {
        None
    }
}

fn extract_promo_cycle_count(text: &str, billing_cycle: Option<&str>) -> Option<u32> {
    let norm = text.replace('\u{00a0}', " ");
    let lower = norm.to_ascii_lowercase();

    // 1. English duration phrases (`for 3 months`, `for the first 6 months`, `first 3 billing cycles`)
    const EN_PREFIXES: &[&str] = &[
        "for the first ",
        "for your first ",
        "for first ",
        "for ",
        "first ",
    ];
    for &prefix in EN_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(prefix) {
            let abs = search_from + rel;
            let left_ok = abs == 0
                || lower[..abs]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_ascii_alphabetic());
            if left_ok {
                let tail = &norm[abs + prefix.len()..];
                if let Some((n, after_n)) = parse_en_count_prefix(tail) {
                    if let Some(unit) = parse_en_duration_unit(after_n) {
                        if let Some(cycles) = convert_duration_to_cycles(n, unit, billing_cycle) {
                            return Some(cycles);
                        }
                    }
                }
            }
            search_from = abs + prefix.len();
        }
    }

    // 2. Chinese single-period shorthands (`首月` / `首周` / `首年` / `首期`)
    let cjk = collapse_cjk_spaces(&norm);
    for &(tok, unit) in &[
        ("首月", "month"),
        ("首周", "week"),
        ("首年", "year"),
        ("首期", "cycle"),
    ] {
        if cjk.contains(tok) {
            if let Some(cycles) = convert_duration_to_cycles(1, unit, billing_cycle) {
                return Some(cycles);
            }
        }
    }

    // 3. Chinese explicit numeric promo durations (`收取 3 个月的费用`, `前 3 个月`, `享 6 个月`, `连续 3 期`)
    const ZH_PREFIXES: &[&str] = &["收取", "前", "享", "连续", "持续", "为期", "优惠"];
    for &prefix in ZH_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = cjk[search_from..].find(prefix) {
            let tail = &cjk[search_from + rel + prefix.len()..];
            if let Some((n, after_n)) = parse_zh_count_prefix(tail) {
                if let Some(unit) = parse_zh_duration_unit(after_n) {
                    if let Some(cycles) = convert_duration_to_cycles(n, unit, billing_cycle) {
                        return Some(cycles);
                    }
                }
            }
            search_from += rel + prefix.len();
        }
    }

    None
}

fn find_transition_split_pos(text: &str) -> Option<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    const EN_MARKERS: &[&str] = &[
        ", then ",
        "; then ",
        " then ",
        " followed by ",
        " after which ",
        " thereafter ",
        " afterwards ",
    ];
    for &m in EN_MARKERS {
        if let Some(pos) = lower.find(m) {
            return Some((pos, pos + m.len()));
        }
    }
    const ZH_MARKERS: &[&str] = &[
        "之后",
        "此后",
        "到期后",
        "优惠期后",
        "试用期后",
        "次月起",
        "随后",
        "然后",
    ];
    for &m in ZH_MARKERS {
        if let Some(pos) = text.find(m) {
            // Preserve `次月起` semantics while splitting intro (left) from regular (right)
            return Some((pos, pos + m.len()));
        }
    }
    None
}

fn try_extract_promo_from_text(
    text: &str,
    adopted_cur: &str,
    adopted_amt: &str,
    billing_cycle: Option<&str>,
    yen_currency: &'static str,
) -> Option<ExtractedPromoSchedule> {
    let norm = text.replace('\u{00a0}', " ");
    let (split_start, split_end) = find_transition_split_pos(&norm)?;
    let left = &norm[..split_start];
    let right = &norm[split_end..];

    let left_money = find_all_money_tokens_in_str(left, yen_currency);
    let right_money = find_all_money_tokens_in_str(right, yen_currency);
    // Use the intro amount closest to the transition marker on the left,
    // and the regular amount closest to the transition marker on the right.
    let (_, intro_cur, intro_amt) = left_money.last()?;
    let (_, reg_cur, reg_amt) = right_money.first()?;

    if *intro_cur != adopted_cur || intro_amt != adopted_amt {
        return None;
    }
    if *reg_cur != *intro_cur || reg_amt == intro_amt || reg_amt == "0.00" {
        return None;
    }

    let intro_cycles = extract_promo_cycle_count(left, billing_cycle);
    let step_up_date = find_date_in_str(right);
    if intro_cycles.is_none() && step_up_date.is_none() {
        return None;
    }

    Some(ExtractedPromoSchedule {
        intro_kind: if intro_amt == "0.00" {
            "trial".to_string()
        } else {
            "promo".to_string()
        },
        intro_currency: (*intro_cur).to_string(),
        intro_amount_text: intro_amt.clone(),
        intro_cycles,
        regular_currency: (*reg_cur).to_string(),
        regular_amount_text: reg_amt.clone(),
        step_up_date,
    })
}

fn find_companion_step_up_date(
    non_footer_lines: &[String],
    reg_cur: &str,
    reg_amt: &str,
    bill_date: Option<&str>,
    yen_currency: &'static str,
) -> Option<String> {
    for line in non_footer_lines {
        let lower = line.to_ascii_lowercase();
        let has_cue = lower.contains("continues for")
            || lower.contains("renews at")
            || lower.contains("renews for")
            || lower.contains("will renew")
            || lower.contains("starting ")
            || lower.contains("beginning ")
            || line.contains("续订")
            || line.contains("续费")
            || line.contains("恢复")
            || (line.contains('自') && line.contains('起'));
        if !has_cue {
            continue;
        }
        let tokens = find_all_money_tokens_in_str(line, yen_currency);
        if !tokens.iter().any(|(_, c, a)| *c == reg_cur && a == reg_amt) {
            continue;
        }
        if let Some(date) = find_date_in_str(line) {
            if bill_date.is_none_or(|bd| date.as_str() > bd) {
                return Some(date);
            }
        }
    }
    None
}

fn extract_promo_schedule(
    lines: &[RealLine],
    line_sections: &[crate::html_dom::LineSection],
    adopted_amount: Option<&(String, String, String)>,
    bill_date: Option<&str>,
    billing_cycle: Option<&str>,
    yen_currency: &'static str,
) -> Option<ExtractedPromoSchedule> {
    let (adopted_cur, adopted_amt, _) = adopted_amount?;
    if billing_cycle.is_some_and(|c| !crate::subscriptions::is_billing_cycle_recurring(c)) {
        return None;
    }

    let mut non_footer_lines: Vec<String> = Vec::new();
    let mut in_implicit_footer = false;
    for (idx, line) in lines.iter().enumerate() {
        let raw = line.text.trim();
        if is_implicit_footer_marker(raw) {
            in_implicit_footer = true;
        }
        let is_footer = line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if !is_footer && !raw.is_empty() {
            non_footer_lines.push(raw.replace('\u{00a0}', " "));
        }
    }

    // Pass 1: Explicit single-line promo -> regular transition sentence
    let mut found: Option<ExtractedPromoSchedule> = None;
    for line in &non_footer_lines {
        if let Some(sched) =
            try_extract_promo_from_text(line, adopted_cur, adopted_amt, billing_cycle, yen_currency)
        {
            found = Some(sched);
            break;
        }
    }

    // Pass 2: Adjacent-line fallback (when HTML `<br>` splits intro and `then`/`之后` across two lines)
    if found.is_none() && non_footer_lines.len() >= 2 {
        for pair in non_footer_lines.windows(2) {
            let joined = format!("{} {}", pair[0], pair[1]);
            if let Some(sched) = try_extract_promo_from_text(
                &joined,
                adopted_cur,
                adopted_amt,
                billing_cycle,
                yen_currency,
            ) {
                found = Some(sched);
                break;
            }
        }
    }

    // Pass 3: Split-sentence fallback (line A states `<intro> for N months`, line B states
    // `continues for <regular> starting <date>` or `Renewal Price: <regular>`)
    if found.is_none() {
        let mut intro_cycles: Option<u32> = None;
        for line in &non_footer_lines {
            // Never misread the post-transition half of `X for N months, then Y` as an intro line!
            if find_transition_split_pos(line).is_some() {
                continue;
            }
            let tokens = find_all_money_tokens_in_str(line, yen_currency);
            if tokens
                .iter()
                .any(|(_, c, a)| *c == adopted_cur && a == adopted_amt)
            {
                if let Some(c) = extract_promo_cycle_count(line, billing_cycle) {
                    intro_cycles = Some(c);
                    break;
                }
            }
        }
        if let Some(cycles) = intro_cycles {
            for (idx, line) in non_footer_lines.iter().enumerate() {
                let lower = line.to_ascii_lowercase();
                let is_reg_cue = lower.contains("continues for")
                    || lower.contains("renews at")
                    || lower.contains("renews for")
                    || lower.starts_with("renewal price")
                    || line.contains("续订价格")
                    || line.contains("恢复原价");
                if !is_reg_cue {
                    continue;
                }
                let next_val = non_footer_lines.get(idx + 1).map(String::as_str).unwrap_or("");
                let tokens = find_all_money_tokens_in_str(line, yen_currency);
                let had_inline_money = !tokens.is_empty();
                let picked = tokens
                    .into_iter()
                    .find(|(_, c, a)| *c == adopted_cur && a != adopted_amt && a != "0.00")
                    .or_else(|| {
                        if !had_inline_money && lower.starts_with("renewal price") {
                            find_all_money_tokens_in_str(next_val, yen_currency)
                                .into_iter()
                                .find(|(_, c, a)| *c == adopted_cur && a != adopted_amt && a != "0.00")
                        } else {
                            None
                        }
                    });
                if let Some((_, reg_cur, reg_amt)) = picked {
                    let step_up_date = find_date_in_str(line)
                        .filter(|d| bill_date.is_none_or(|bd| d.as_str() > bd));
                    found = Some(ExtractedPromoSchedule {
                        intro_kind: if adopted_amt == "0.00" {
                            "trial".to_string()
                        } else {
                            "promo".to_string()
                        },
                        intro_currency: adopted_cur.to_string(),
                        intro_amount_text: adopted_amt.to_string(),
                        intro_cycles: Some(cycles),
                        regular_currency: reg_cur.to_string(),
                        regular_amount_text: reg_amt,
                        step_up_date,
                    });
                    break;
                }
            }
        }
    }

    let mut sched = found?;
    // Validate any extracted step_up_date against bill_date (must be strictly after purchase date)
    if let (Some(bd), Some(ref sd)) = (bill_date, &sched.step_up_date) {
        if sd.as_str() <= bd {
            sched.step_up_date = None;
        }
    }
    // Enrich missing step_up_date from companion body sentence (e.g. Apple's
    // `Your subscription continues for ₺2,049.99/month starting 25 February 2027 until cancelled.`)
    if sched.step_up_date.is_none() {
        sched.step_up_date = find_companion_step_up_date(
            &non_footer_lines,
            &sched.regular_currency,
            &sched.regular_amount_text,
            bill_date,
            yen_currency,
        );
    }
    if sched.intro_cycles.is_none() && sched.step_up_date.is_none() {
        return None;
    }
    Some(sched)
}

fn should_prefer_plan_candidate(existing: Option<&str>, new_plan: &str) -> bool {
    match existing {
        None => true,
        Some(ex) => {
            let ex_low = ex.to_ascii_lowercase();
            let np_low = new_plan.to_ascii_lowercase();
            np_low.len() > ex_low.len() && np_low.contains(&ex_low)
        }
    }
}

fn collect_non_footer_text(lines: &[RealLine], ctx: &DocContext<'_>) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(subj) = ctx.email_headers.and_then(|h| h.subject.as_deref()) {
        parts.push(subj);
    }
    if let Some(title) = ctx.title.as_deref() {
        parts.push(title);
    }
    let mut in_implicit_footer = false;
    for (idx, l) in lines.iter().enumerate() {
        if is_implicit_footer_marker(l.text.trim()) {
            in_implicit_footer = true;
        }
        let is_footer = ctx
            .line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if !is_footer {
            parts.push(l.text.as_str());
        }
    }
    parts.join("\n")
}

fn is_future_or_renewal_date_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    low.contains("next ")
        || low.contains("renews")
        || low.contains("renewal")
        || low.contains("expires")
        || low.contains("expiry")
        || low.contains("due date")
        || line.contains("下次")
        || line.contains("续订日期")
        || line.contains("续费日期")
        || line.contains("到期")
        || line.contains("截止")
}

/// Extracts primary line-item plan name directly from structured 2D HTML tables
/// (works with or without `Item | Price` headers, handles `Summary` sections,
/// multi-line item cells, 2/3/4-column tables, and taxed/discounted bills where
/// item price differs from grand total).
fn extract_plan_from_html_tables(
    tables: &[crate::html_dom::HtmlTable],
    yen_currency: &'static str,
) -> Option<(String, Option<String>)> {
    for table in tables {
        if table.section == crate::html_dom::LineSection::Footer {
            continue;
        }
        // Skip pure 2-row columnar metadata grids (e.g. `AMOUNT PAID | DATE PAID | PAYMENT METHOD`)
        if table.rows.len() == 2 {
            let r0_ne: Vec<&crate::html_dom::HtmlTableCell> = table.rows[0]
                .cells
                .iter()
                .filter(|c| !c.lines.is_empty())
                .collect();
            if r0_ne.len() >= 2
                && r0_ne.iter().all(|c| {
                    c.lines.len() == 1 && crate::html_dom::is_metadata_column_header(&c.lines[0])
                })
            {
                continue;
            }
        }

        for row in &table.rows {
            let ne: Vec<&crate::html_dom::HtmlTableCell> =
                row.cells.iter().filter(|c| !c.lines.is_empty()).collect();
            if ne.len() < 2 {
                continue;
            }
            // Skip pure header rows (`<th>Item</th><th>Price</th>`)
            if ne.iter().all(|c| c.is_header) {
                continue;
            }
            let last_cell = ne[ne.len() - 1];
            let last_joined = last_cell.lines.join(" ");
            if find_money_in_str_with_options(&last_joined, None, yen_currency).is_none() {
                continue;
            }
            // Pick the first text-bearing description cell (skipping leading numeric Qty cell like `1` or `1x`)
            let desc_cell = ne[..ne.len() - 1].iter().find(|c| {
                let first = c.lines[0].trim();
                !is_pure_money_or_qty(first, yen_currency)
                    && !first
                        .strip_suffix(['x', 'X'])
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            });
            let Some(desc_cell) = desc_cell else {
                continue;
            };
            let first_line = desc_cell.lines[0].trim();
            if is_non_item_row_label(first_line) {
                continue;
            }
            let plan = clean_hint_value(first_line);
            if is_plausible_plan_name(&plan) {
                // Include any cycle/subtext lines inside the description cell + price cell as cycle context
                let mut ctx_parts: Vec<&str> = Vec::new();
                ctx_parts.push(last_joined.as_str());
                for extra in desc_cell.lines.iter().skip(1) {
                    ctx_parts.push(extra.as_str());
                }
                return Some((plan, Some(ctx_parts.join(" "))));
            }
        }
    }
    None
}

/// Parses Chinese e-fapiao standardized `*类别*商品名称` line items, stripping trailing
/// numeric quantity/unit-price/amount/tax-rate columns cleanly.
fn extract_chinese_tax_category_item(lines: &[RealLine]) -> Option<String> {
    for line in lines {
        let t = line.text.trim();
        let trimmed = t.strip_prefix('*').or_else(|| t.strip_prefix('＊'));
        let Some(after_first) = trimmed else {
            continue;
        };
        let Some(second_pos) = after_first.find(['*', '＊']) else {
            continue;
        };
        let cat_chars = after_first[..second_pos].chars().count();
        if !(1..=30).contains(&cat_chars) {
            continue;
        }
        let star_len = after_first[second_pos..].chars().next()?.len_utf8();
        let rest_after_cat = &after_first[second_pos + star_len..];
        // Stop at pipe table delimiter (` | `) emitted by multi-column PDF tables first
        let before_pipe = rest_after_cat.split('|').next().unwrap_or(rest_after_cat);
        // Truncate before trailing multi-column numeric fields (e.g. ` 1 92.45 92.45 6% 5.55`)
        let item_part = before_pipe
            .split_whitespace()
            .enumerate()
            .take_while(|&(idx, tok)| {
                let bare_int = idx > 0 && tok.bytes().all(|b| b.is_ascii_digit());
                !(tok == "|"
                    || bare_int
                    || normalize_amount_text(tok).is_some()
                    || tok.ends_with('%')
                    || find_money_in_str(tok).is_some())
            })
            .map(|(_, tok)| tok)
            .collect::<Vec<_>>()
            .join(" ");
        let full = if item_part.is_empty() {
            continue;
        } else {
            format!("*{}*{item_part}", &after_first[..second_pos])
        };
        let cleaned = clean_hint_value(&full);
        if is_plausible_plan_name(&cleaned) {
            return Some(cleaned);
        }
    }
    None
}

fn is_item_column_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "item"
            | "items"
            | "description"
            | "product"
            | "products"
            | "service"
            | "services"
            | "plan"
            | "subscription"
    ) || matches!(
        trimmed,
        "项" | "项目"
            | "项目名称"
            | "商品"
            | "商品名称"
            | "商品说明"
            | "商品/服务"
            | "服务名称"
            | "服务项目"
            | "套餐"
            | "订阅项目"
            | "购买项目"
    )
}

fn is_price_or_qty_column_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "price"
            | "unit price"
            | "amount"
            | "cost"
            | "total"
            | "subtotal"
            | "qty"
            | "quantity"
            | "tax"
            | "rate"
            | "period"
    ) || matches!(
        trimmed,
        "价格"
            | "单价"
            | "金额"
            | "费用"
            | "总计"
            | "小计"
            | "数量"
            | "税费"
            | "税额"
            | "规格型号"
            | "单位"
            | "税率"
    )
}

fn is_summary_section_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "summary"
            | "order summary"
            | "receipt summary"
            | "invoice summary"
            | "charge summary"
            | "billing summary"
            | "purchase details"
            | "order details"
    ) || matches!(
        trimmed,
        "摘要" | "订单明细" | "购买明细" | "消费明细" | "账单明细" | "商品明细"
    )
}

fn is_space_separated_table_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let has_item = contains_ascii_word(&low, "description")
        || contains_ascii_word(&low, "item")
        || contains_ascii_word(&low, "items")
        || contains_ascii_word(&low, "product")
        || line.contains("项目名称")
        || line.contains("货物或应税劳务")
        || line.contains("商品名称");
    let has_col2 = contains_ascii_word(&low, "amount")
        || contains_ascii_word(&low, "price")
        || contains_ascii_word(&low, "qty")
        || contains_ascii_word(&low, "total")
        || line.contains("单价")
        || line.contains("金额")
        || line.contains("规格型号")
        || line.contains("数量");
    has_item && has_col2 && find_money_in_str(line).is_none()
}

fn is_non_item_row_label(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']).trim();
    if trimmed.is_empty() {
        return true;
    }
    if is_item_column_header(trimmed)
        || is_price_or_qty_column_header(trimmed)
        || is_summary_section_header(trimmed)
    {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    const NON_ITEM_EN_PREFIXES: &[&str] = &[
        "total",
        "grand total",
        "order total",
        "invoice total",
        "subtotal",
        "sub-total",
        "sub total",
        "amount",
        "balance",
        "paid",
        "charged",
        "payment",
        "tax",
        "estimated tax",
        "sales tax",
        "consumption tax",
        "vat",
        "gst",
        "hst",
        "fee",
        "fees",
        "service fee",
        "handling fee",
        "shipping",
        "delivery",
        "discount",
        "promo",
        "coupon",
        "credit",
        "applied balance",
        "starting balance",
        "ending balance",
        "gift card",
        "store credit",
        "refund",
        "savings",
        "price",
        "auto-renew",
        "auto renew",
        "renewal price",
        "recurring price",
        "next charge",
        "you paid",
        "billed",
        "order number",
        "order id",
        "order date",
        "invoice number",
        "invoice date",
        "receipt",
        "date",
        "your account",
        "apple id",
        "apple account",
        "account",
        "email",
        "from",
        "to",
        "merchant",
        "vendor",
        "seller",
        "visa",
        "mastercard",
        "amex",
        "paypal",
    ];
    for &p in NON_ITEM_EN_PREFIXES {
        if low == p
            || low.starts_with(&format!("{p} "))
            || low.starts_with(&format!("{p}:"))
            || low.starts_with(&format!("{p}("))
            || low.starts_with(&format!("{p}-"))
        {
            return true;
        }
    }
    const NON_ITEM_ZH_PREFIXES: &[&str] = &[
        "总计",
        "合计",
        "总额",
        "小计",
        "税费",
        "税额",
        "税金",
        "税率",
        "增值税",
        "价税合计",
        "开票金额",
        "应付金额",
        "应付款",
        "实付",
        "实际支付",
        "支付金额",
        "已付",
        "已支付",
        "付款金额",
        "扣款金额",
        "已扣款",
        "优惠",
        "折扣",
        "减免",
        "满减",
        "余额抵扣",
        "退款",
        "运费",
        "手续费",
        "自动续订价格",
        "续订价格",
        "续费价格",
        "续订费用",
        "下次扣款",
        "小写",
        "大写",
        "付款方式",
        "支付方式",
        "订单号",
        "订单编号",
        "发票号",
        "发票代码",
        "发票号码",
        "订购日期",
        "订单日期",
        "开票日期",
        "账单日期",
        "支付时间",
        "交易时间",
        "您的账号",
        "你的账号",
        "账号",
        "账户",
        "邮箱",
        "收款方",
        "销售方",
        "销方",
        "购买方",
        "购方",
    ];
    let cjk_norm = collapse_cjk_spaces(trimmed);
    NON_ITEM_ZH_PREFIXES
        .iter()
        .any(|&p| trimmed.starts_with(p) || cjk_norm.starts_with(p))
}

fn looks_like_order_id(v: &str) -> bool {
    let trimmed = v.trim();
    if trimmed.contains(' ') {
        return false;
    }
    let up = trimmed.to_ascii_uppercase();
    if up.starts_with("GPA.")
        || up.starts_with("SOP.")
        || up.starts_with("INV-")
        || up.starts_with("ORD-")
    {
        return true;
    }
    let digit_count = trimmed.bytes().filter(u8::is_ascii_digit).count();
    let alpha_count = trimmed.bytes().filter(u8::is_ascii_alphabetic).count();
    digit_count >= 6
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && alpha_count <= 6
}

fn is_pure_money_or_qty(v: &str, yen_currency: &'static str) -> bool {
    let trimmed = v.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if normalize_amount_text(trimmed).is_some() {
        return true;
    }
    if find_money_in_str_with_options(trimmed, None, yen_currency).is_some() {
        if let Some(prefix) = split_prefix_before_money(trimmed, yen_currency) {
            if prefix.is_empty() {
                return true;
            }
        }
    }
    false
}

fn split_prefix_before_money<'a>(line: &'a str, yen_currency: &'static str) -> Option<&'a str> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !line.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if try_parse_money_at(line, i, yen_currency).is_some() {
            let prefix = line[..i]
                .trim()
                .trim_end_matches([':', '：', '-', '–', '—', '|', '·', '(', '（'])
                .trim();
            return Some(prefix);
        }
        i += line[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

fn looks_like_table_header_row_text(trimmed: &str) -> bool {
    let low = trimmed.to_ascii_lowercase();
    let zh_hits = [
        "规格型号",
        "单位",
        "数量",
        "单价",
        "金额",
        "税率",
        "征收率",
        "税额",
        "项目名称",
    ]
    .iter()
    .filter(|&&tok| trimmed.contains(tok))
    .count();
    if zh_hits >= 2 {
        return true;
    }
    let en_hits = [
        "unit price",
        "qty",
        "quantity",
        "amount",
        "subtotal",
        "price",
        "tax",
        "description",
    ]
    .iter()
    .filter(|&&tok| contains_ascii_word(&low, tok))
    .count();
    en_hits >= 2
}

fn is_plausible_plan_name(v: &str) -> bool {
    let trimmed = v.trim();
    let char_len = trimmed.chars().count();
    if !(2..=100).contains(&char_len) {
        return false;
    }
    if trimmed.contains('@') || trimmed.contains("http://") || trimmed.contains("https://") {
        return false;
    }
    if parse_date_token(trimmed).is_some() || match_period_line(trimmed).is_some() {
        return false;
    }
    if is_non_item_row_label(trimmed)
        || looks_like_order_id(trimmed)
        || looks_like_table_header_row_text(trimmed)
    {
        return false;
    }
    if is_pure_money_or_qty(trimmed, "CNY") {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if char_len > 30 && (trimmed.ends_with('.') || trimmed.ends_with('。')) {
        return false;
    }
    const PROSE_STARTS: &[&str] = &[
        "will ",
        "is ",
        "are ",
        "was ",
        "has ",
        "have ",
        "can ",
        "may ",
        "renews ",
        "automatically ",
        "changes ",
        "thank you",
        "thanks ",
        "please ",
        "if you ",
        "by subscribing",
    ];
    if PROSE_STARTS.iter().any(|&p| low.starts_with(p)) {
        return false;
    }
    const ZH_PROSE_STARTS: &[&str] = &[
        "感谢您",
        "非常感谢",
        "除非您",
        "您可以随时",
        "如需",
        "如果",
        "请注意",
    ];
    if ZH_PROSE_STARTS.iter().any(|&p| trimmed.starts_with(p)) {
        return false;
    }
    !matches!(
        low.as_str(),
        "n/a"
            | "none"
            | "unknown"
            | "renewed"
            | "active"
            | "paid"
            | "completed"
            | "receipt"
            | "invoice"
            | "order receipt"
    ) && !matches!(
        trimmed,
        "无" | "收据"
            | "发票"
            | "电子发票"
            | "订单收据"
            | "已续订"
            | "已付款"
            | "已完成"
            | "信息"
    )
}

fn extract_plan_from_item_table(
    lines: &[RealLine],
    yen_currency: &'static str,
) -> Option<(String, Option<String>)> {
    let mut i = 0usize;
    while i < lines.len() {
        let t = lines[i].text.trim();

        // Case 1: Pipe-separated multi-column table header (`Description | Qty | Unit price | Amount`,
        // `项目名称 | 数量 | 单价 | 金额`) or merged 2-col header (`Item: Price`, `项: 价格`)
        let header_end = if t.contains('|') {
            let cols: Vec<&str> = t
                .split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            if cols.len() >= 2
                && cols.iter().any(|c| is_item_column_header(c))
                && cols.iter().any(|c| is_price_or_qty_column_header(c))
            {
                Some(i)
            } else {
                None
            }
        } else if let Some((left, right)) = t.split_once(": ").or_else(|| t.split_once('：')) {
            if is_item_column_header(left) && is_price_or_qty_column_header(right) {
                Some(i)
            } else {
                None
            }
        } else if is_space_separated_table_header(t) || is_summary_section_header(t) {
            // Case 2: Space-separated multi-col PDF header (`Description Qty Unit price Amount`)
            // or section heading (`Summary` / `购买明细`)
            Some(i)
        } else if is_item_column_header(t) {
            // Case 3: Multi-line split header (`项` / `价格` or `Description` / `Qty` / `Unit price` / `Amount`)
            let mut end = i;
            let mut saw_price_col = false;
            while end + 1 < lines.len() && end - i < 5 {
                let next = lines[end + 1].text.trim();
                if is_price_or_qty_column_header(next) {
                    saw_price_col = true;
                    end += 1;
                } else {
                    break;
                }
            }
            if saw_price_col {
                Some(end)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(h_end) = header_end {
            let mut j = h_end + 1;
            let scan_limit = (h_end + 8).min(lines.len());
            while j < scan_limit {
                let row = lines[j].text.trim();
                if row.is_empty() {
                    j += 1;
                    continue;
                }
                if is_non_item_row_label(row) {
                    break;
                }
                // Subcase A1: Pipe-joined multi-column PDF row (`Compute Pro Plan | 1 | $20.00 | $20.00`
                // or `*信息技术服务*星澜云年卡 | 1 | 92.45 | 92.45`)
                if row.contains('|') {
                    let cols: Vec<&str> = row
                        .split('|')
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .collect();
                    if cols.len() >= 2 {
                        let has_value_col = cols.iter().skip(1).any(|c| {
                            find_money_in_str_with_options(c, None, yen_currency).is_some()
                                || normalize_amount_text(c).is_some()
                        });
                        if has_value_col {
                            if let Some(&desc_col) = cols.iter().find(|&&c| {
                                !is_pure_money_or_qty(c, yen_currency) && !is_non_item_row_label(c)
                            }) {
                                let plan = clean_hint_value(desc_col);
                                if is_plausible_plan_name(&plan) {
                                    return Some((plan, Some(row.to_string())));
                                }
                            }
                        }
                    }
                }
                // Subcase A2: Merged 2-col row `<item>: <price>`
                if let Some((left, right)) = row.split_once(": ").or_else(|| row.split_once('：'))
                {
                    if find_money_in_str_with_options(right, None, yen_currency).is_some()
                        && !is_non_item_row_label(left)
                    {
                        let plan = clean_hint_value(left);
                        if is_plausible_plan_name(&plan) {
                            return Some((plan, Some(row.to_string())));
                        }
                    }
                }
                // Subcase B: Single line `<item> [qty] <price>` (e.g. `2 TB (Google One) $9.99/月` or `Pro Plan 1 $20.00 $20.00`)
                if find_money_in_str_with_options(row, None, yen_currency).is_some() {
                    if let Some(prefix) = split_prefix_before_money(row, yen_currency) {
                        // Trim trailing standalone quantity token like ` 1` from `Pro Plan 1`
                        let trimmed_qty = strip_trailing_qty_token(prefix);
                        let plan = clean_hint_value(trimmed_qty);
                        if is_plausible_plan_name(&plan) {
                            return Some((plan, Some(row.to_string())));
                        }
                    }
                    j += 1;
                    continue;
                }
                // Subcase C: Split across consecutive lines (`<item>` followed within 1..=3 lines by `<price>`)
                // Also strip trailing tabular numeric/percent columns (e.g. e-fapiao `1 92.45 92.45 6% 5.55`).
                let row_stripped = strip_trailing_tabular_numeric_cols(row);
                let plan = clean_hint_value(row_stripped);
                if is_plausible_plan_name(&plan) {
                    let look_end = (j + 4).min(lines.len());
                    for next_line in lines.iter().take(look_end).skip(j + 1) {
                        let cand = next_line.text.trim();
                        if is_non_item_row_label(cand) {
                            break;
                        }
                        if find_money_in_str_with_options(cand, None, yen_currency).is_some() {
                            return Some((plan, Some(cand.to_string())));
                        }
                    }
                    // If the row itself had >= 2 tabular numeric columns stripped (like an e-fapiao
                    // item row `item 1 92.45 92.45 6% 5.55`), return it directly!
                    if row_stripped.len() < row.trim().len() {
                        return Some((plan, Some(row.to_string())));
                    }
                }
                j += 1;
            }
            i = h_end + 1;
            continue;
        }
        i += 1;
    }
    None
}

fn strip_trailing_tabular_numeric_cols(s: &str) -> &str {
    let trimmed = s.trim();
    let tokens: Vec<(usize, &str)> = {
        let mut out = Vec::new();
        let mut in_tok = false;
        let mut start = 0usize;
        for (idx, ch) in trimmed.char_indices() {
            if ch.is_whitespace() {
                if in_tok {
                    out.push((start, &trimmed[start..idx]));
                    in_tok = false;
                }
            } else if !in_tok {
                start = idx;
                in_tok = true;
            }
        }
        if in_tok {
            out.push((start, &trimmed[start..]));
        }
        out
    };
    if tokens.len() < 3 {
        return trimmed;
    }
    let mut cut = tokens.len();
    let mut numeric_count = 0usize;
    while cut > 1 {
        let tok = tokens[cut - 1].1;
        let is_num = normalize_amount_text(tok).is_some()
            || tok
                .strip_suffix('%')
                .is_some_and(|n| !n.is_empty() && normalize_amount_text(n).is_some())
            || find_money_in_str(tok).is_some();
        let is_unit = matches!(
            tok,
            "项" | "个" | "次" | "年" | "月" | "套" | "份" | "张" | "台" | "件"
        );
        if is_num {
            numeric_count += 1;
            cut -= 1;
        } else if is_unit && numeric_count >= 2 {
            cut -= 1;
        } else {
            break;
        }
    }
    if numeric_count >= 2 && cut > 0 {
        let end = tokens[cut - 1].0 + tokens[cut - 1].1.len();
        let candidate = trimmed[..end].trim();
        if candidate.chars().count() >= 2 {
            return candidate;
        }
    }
    trimmed
}

fn strip_trailing_qty_token(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some((before, last)) = trimmed.rsplit_once(' ') {
        if !last.is_empty()
            && last.len() <= 3
            && last.bytes().all(|b| b.is_ascii_digit())
            && before.trim().chars().count() >= 2
        {
            return before.trim();
        }
    }
    trimmed
}

fn extract_plan_from_amount_row(
    lines: &[RealLine],
    adopted_amount: Option<&(String, String, String)>,
    yen_currency: &'static str,
    line_sections: &[crate::html_dom::LineSection],
) -> Option<(String, Option<String>)> {
    let mut fallback: Option<(String, Option<String>)> = None;
    for (idx, line) in lines.iter().enumerate() {
        if line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
        {
            continue;
        }
        let t = line.text.trim();
        let Some((left, right)) = t.split_once(": ").or_else(|| t.split_once('：')) else {
            continue;
        };
        if is_non_item_row_label(left) {
            continue;
        }
        if let Some((cur, amt)) = find_money_in_str_with_options(right, None, yen_currency) {
            let plan = clean_hint_value(left);
            if !is_plausible_plan_name(&plan) {
                continue;
            }
            if let Some((adopted_cur, adopted_amt, _)) = adopted_amount {
                if cur == adopted_cur && amt == *adopted_amt {
                    return Some((plan, Some(t.to_string())));
                }
            }
            if fallback.is_none() {
                fallback = Some((plan, Some(t.to_string())));
            }
        }
    }
    fallback
}

fn extract_vendor_before_bill_to(
    lines: &[RealLine],
    line_sections: &[crate::html_dom::LineSection],
) -> Option<String> {
    let scan_end = lines.len().min(24);
    let bill_to_idx = (1..scan_end).find(|&idx| {
        if line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
        {
            return false;
        }
        let t = lines[idx].text.trim();
        let low = t.to_ascii_lowercase();
        let trimmed_lbl = low.trim_end_matches([':', '：']).trim();
        matches!(
            trimmed_lbl,
            "bill to" | "billed to" | "invoice to" | "sold to" | "customer"
        ) || low.starts_with("bill to:")
            || low.starts_with("billed to:")
            || low.starts_with("invoice to:")
            || low.starts_with("sold to:")
    })?;

    for (idx, line) in lines.iter().take(bill_to_idx).enumerate() {
        if line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
        {
            continue;
        }
        let t = line.text.trim();
        if t.is_empty()
            || t.contains(':')
            || t.contains('：')
            || t.contains("http://")
            || t.contains("https://")
            || t.contains("www.")
            || t.contains('@')
            || looks_like_order_id(t)
            || looks_like_table_header_row_text(t)
            || looks_like_postal_address_line(t)
        {
            continue;
        }
        let low = t.to_ascii_lowercase();
        const META_PREFIXES: &[&str] = &[
            "invoice number",
            "invoice no",
            "invoice #",
            "receipt number",
            "receipt no",
            "receipt #",
            "order number",
            "order id",
            "document no",
            "date paid",
            "date of issue",
            "date issued",
            "issue date",
            "invoice date",
            "order date",
            "paid on",
            "payment method",
            "payment status",
            "status ",
            "currency ",
            "amount paid",
            "amount due",
            "total ",
            "page ",
        ];
        if META_PREFIXES.iter().any(|&p| low.starts_with(p)) {
            continue;
        }
        let v = clean_hint_value(t);
        if is_plausible_vendor(&v) && !is_payment_processor_name(&v) {
            return Some(v);
        }
    }
    None
}

fn looks_like_postal_address_line(line: &str) -> bool {
    let trimmed = line.trim();
    let low = trimmed.to_ascii_lowercase();
    // Bare country line
    if matches!(
        low.as_str(),
        "united states"
            | "united states of america"
            | "usa"
            | "u.s.a."
            | "united kingdom"
            | "uk"
            | "canada"
            | "germany"
            | "france"
            | "netherlands"
            | "ireland"
            | "japan"
            | "china"
            | "singapore"
            | "australia"
            | "hong kong"
            | "taiwan"
    ) {
        return true;
    }
    // Street number prefix like `548 Market St` or `123 Main Street`
    let first_tok = trimmed.split_whitespace().next().unwrap_or("");
    if !first_tok.is_empty()
        && first_tok.len() <= 6
        && first_tok.bytes().all(|b| b.is_ascii_digit())
        && trimmed.contains(' ')
    {
        return true;
    }
    // City, State ZIP like `Portland, OR 97205` or `San Francisco, CA 94104`
    if let Some((_, after_comma)) = trimmed.split_once(',') {
        let digit_count = after_comma.bytes().filter(u8::is_ascii_digit).count();
        if digit_count >= 4 {
            return true;
        }
    }
    // Phone number or PO Box / Suite
    low.starts_with("p.o. box")
        || low.starts_with("po box")
        || low.starts_with("suite ")
        || low.starts_with("ste ")
        || low.starts_with("floor ")
        || low.starts_with("+1 ")
        || low.starts_with("+44 ")
        || low.starts_with("+86 ")
}

fn is_plausible_vendor(v: &str) -> bool {
    let trimmed = v.trim();
    let char_len = trimmed.chars().count();
    if !(2..=80).contains(&char_len) || trimmed.contains('@') {
        return false;
    }
    if match_period_line(trimmed).is_some() || parse_date_token(trimmed).is_some() {
        return false;
    }
    // Reject truncated or partial date ranges like `2026-10-01 to ...`
    for sep in [" to ", " through ", " - ", " – ", " — ", " 至 ", "至", "~"] {
        if let Some((left, _)) = trimmed.split_once(sep) {
            if parse_date_token(left.trim()).is_some() {
                return false;
            }
        }
    }
    if find_money_in_str(trimmed).is_some() || normalize_amount_text(trimmed).is_some() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("powered by ")
        || low.starts_with("your card")
        || low.starts_with("your bank")
        || low.starts_with("your balance")
        || low.starts_with("your account")
        || low.starts_with("your payment")
        || low.starts_with("your subscription")
        || low.starts_with("invoice #")
        || low.starts_with("receipt #")
        || low.starts_with("saved by ")
    {
        return false;
    }
    const BOILERPLATE_LOWER: &[&str] = &[
        "invoice",
        "invoice paid",
        "receipt",
        "order",
        "order receipt",
        "tax invoice",
        "payment",
        "payment receipt",
        "payment confirmation",
        "billing statement",
        "order confirmation",
        "credit note",
        "official receipt",
        "sales receipt",
        "billing receipt",
        "tax receipt",
        "statement",
        "summary",
        "billing",
        "customer",
        "subscriber",
        "your",
        "n/a",
        "none",
        "unknown",
        "-",
    ];
    if BOILERPLATE_LOWER.contains(&low.as_str()) {
        return false;
    }
    const BOILERPLATE_ZH: &[&str] = &[
        "电子",
        "电子收据",
        "电子账单",
        "电子凭证",
        "电子发票",
        "增值税电子普通发票",
        "增值税普通发票",
        "增值税专用发票",
        "发票详情",
        "订单",
        "订单收据",
        "订单详情",
        "账单",
        "账单详情",
        "付款",
        "付款收据",
        "付款回执",
        "支付",
        "支付收据",
        "支付凭证",
        "交易",
        "交易凭证",
        "消费",
        "消费收据",
        "消费账单",
        "收款",
        "收据",
        "发票",
        "正式",
        "在线",
        "个人",
        "通用",
        "明细",
        "清单",
        "信息",
        "销售方信息",
        "购买方信息",
        "无",
    ];
    !BOILERPLATE_ZH.contains(&trimmed)
}

fn is_payment_processor_name(v: &str) -> bool {
    let low = v.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "stripe"
            | "stripe, inc."
            | "stripe, inc"
            | "stripe inc."
            | "stripe inc"
            | "stripe payments"
            | "paddle"
            | "paddle.com"
            | "paypal"
            | "google play"
            | "google payments"
            | "google commerce"
            | "google commerce limited"
            | "google ireland"
            | "google ireland limited"
            | "google llc"
    )
}

fn match_account_label_at(
    lines: &[RealLine],
    idx: usize,
    sender_domain: Option<&str>,
) -> Option<String> {
    const EN: &[&str] = &[
        "account id",
        "account name",
        "account label",
        "your account",
        "google account",
        "apple account",
        "apple id",
        "billing account",
        "username",
        "account",
        "workspace",
        "organization",
        "team",
    ];
    const ZH: &[&str] = &[
        "账号名称",
        "账户名称",
        "您的账号",
        "你的账号",
        "您的账户",
        "你的账户",
        "google 账号",
        "google账号",
        "apple 账户",
        "apple账户",
        "apple 账号",
        "apple账号",
        "腾讯云账号",
        "阿里云账号",
        "华为云账号",
        "购买账号",
        "登录账号",
        "订阅账号",
        "会员名",
        "用户名",
        "登录名",
        "uin",
        "uid",
        "账号",
        "账户",
    ];
    let text = lines[idx].text.trim();
    let next_line = lines.get(idx + 1).map(|l| l.text.trim());
    for &lbl in EN {
        if let Some(rest) = strip_label_ascii(text, lbl) {
            let low = rest.to_ascii_lowercase();
            if low.starts_with("email")
                || low.starts_with("balance")
                || low.starts_with("summary")
                || low.starts_with("status")
                || low.starts_with("information")
                || low.starts_with("info")
            {
                continue;
            }
            let candidate = if rest.is_empty() {
                next_line.unwrap_or("")
            } else {
                rest
            };
            let v = clean_hint_value(candidate);
            if is_valid_account_label(&v, sender_domain) {
                return Some(v);
            }
        }
    }
    for &lbl in ZH {
        let stripped = if lbl.is_ascii() {
            strip_label_ascii_kv(text, lbl)
        } else {
            strip_label_zh_delimited(text, lbl)
        };
        if let Some(rest) = stripped {
            if rest.starts_with("邮箱")
                || rest.starts_with("余额")
                || rest.starts_with("状态")
                || rest.starts_with("信息")
            {
                continue;
            }
            let candidate = if rest.is_empty() {
                next_line.unwrap_or("")
            } else {
                rest
            };
            let v = clean_hint_value(candidate);
            if is_valid_account_label(&v, sender_domain) {
                return Some(v);
            }
        }
    }
    None
}

fn is_valid_account_label(v: &str, sender_domain: Option<&str>) -> bool {
    !v.is_empty()
        && !v.contains('*')
        && !is_non_customer_email(v, sender_domain)
        && find_money_in_str(v).is_none()
        && parse_date_token(v).is_none()
        && !is_non_item_row_label(v)
}

fn clean_hint_value(s: &str) -> String {
    let trimmed = s.trim();
    let max_chars = 80;
    let out: String = trimmed.chars().take(max_chars).collect();
    out.trim().to_string()
}

fn contains_slash_cycle_token(lower: &str, token: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = lower[start..].find(token) {
        let abs = start + pos;
        let end = abs + token.len();
        let next_ok = end == lower.len()
            || lower[end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphabetic());
        if next_ok {
            return true;
        }
        start = abs + token.len();
    }
    false
}

fn detect_cycles_in_text(lower: &str, raw: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    let is_yearly = contains_slash_cycle_token(lower, "/year")
        || contains_slash_cycle_token(lower, "/yr")
        || contains_slash_cycle_token(lower, "/annum")
        || lower.contains("per year")
        || lower.contains("every year")
        || lower.contains("each year")
        || lower.contains("12 months")
        || lower.contains("1 year")
        || contains_ascii_word(lower, "annual")
        || contains_ascii_word(lower, "annually")
        || contains_ascii_word(lower, "yearly")
        || raw.contains("/年")
        || raw.contains("/每年")
        || raw.contains("每年")
        || raw.contains("每年度")
        || raw.contains("按年")
        || raw.contains("年付")
        || raw.contains("包年")
        || raw.contains("连续包年")
        || raw.contains("年卡")
        || raw.contains("年度会员")
        || raw.contains("12个月")
        || raw.contains("1年");
    if is_yearly {
        found.push("yearly");
    }

    let norm_lower = lower.replace('\u{00a0}', " ");
    let norm_raw = raw.replace('\u{00a0}', " ");
    let is_monthly = contains_slash_cycle_token(&norm_lower, "/month")
        || contains_slash_cycle_token(&norm_lower, "/mth")
        || contains_slash_cycle_token(&norm_lower, "/mo")
        || norm_lower.contains("/seat/month")
        || norm_lower.contains("/user/month")
        || norm_lower.contains("/seat/mo")
        || norm_lower.contains("/user/mo")
        || norm_lower.contains("per month")
        || norm_lower.contains("every month")
        || norm_lower.contains("each month")
        || norm_lower.contains("1 month")
        || contains_ascii_word(&norm_lower, "monthly")
        || norm_raw.contains("/月")
        || norm_raw.contains("/每月")
        || norm_raw.contains("每月")
        || norm_raw.contains("每个月")
        || norm_raw.contains("按月")
        || norm_raw.contains("月付")
        || norm_raw.contains("包月")
        || norm_raw.contains("连续包月")
        || norm_raw.contains("月卡")
        || norm_raw.contains("月度会员")
        || norm_raw.contains("1个月")
        || norm_raw.contains("一个月");

    let is_promo_3m_duration = is_monthly
        || norm_lower.contains("for 3 months")
        || norm_raw.contains("收取 3 个月")
        || norm_raw.contains("收取3个月");
    let is_quarterly = contains_slash_cycle_token(&norm_lower, "/quarter")
        || contains_slash_cycle_token(&norm_lower, "/qtr")
        || norm_lower.contains("per quarter")
        || (!is_promo_3m_duration && norm_lower.contains("3 months"))
        || contains_ascii_word(&norm_lower, "quarterly")
        || norm_raw.contains("/季")
        || norm_raw.contains("/每季")
        || norm_raw.contains("每季")
        || norm_raw.contains("按季")
        || norm_raw.contains("季付")
        || norm_raw.contains("连续包季")
        || norm_raw.contains("季卡")
        || norm_raw.contains("一季度")
        || norm_raw.contains("季度")
        || (!is_promo_3m_duration
            && (norm_raw.contains("3个月") || norm_raw.contains("3 个月")));
    if is_quarterly {
        found.push("quarterly");
    }

    if is_monthly {
        found.push("monthly");
    }

    let is_weekly = contains_slash_cycle_token(lower, "/week")
        || contains_slash_cycle_token(lower, "/wk")
        || lower.contains("per week")
        || lower.contains("every week")
        || contains_ascii_word(lower, "weekly")
        || raw.contains("/周")
        || raw.contains("/每周")
        || raw.contains("每周")
        || raw.contains("按周")
        || raw.contains("周付")
        || raw.contains("周卡");
    if is_weekly {
        found.push("weekly");
    }

    let is_one_time = lower.contains("one-time")
        || lower.contains("one time")
        || contains_ascii_word(lower, "perpetual")
        || raw.contains("一次性")
        || raw.contains("买断");
    if is_one_time {
        found.push("one_time");
    }

    found
}

fn is_promo_or_non_billing_cycle_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    low.contains("switch to ")
        || low.contains("upgrade to ")
        || low.contains("save ")
        || low.contains("warranty")
        || low.contains("newsletter")
        || low.contains("unsubscribe")
        || low.contains("privacy")
        || low.contains("report")
        || line.contains("切换为")
        || line.contains("升级为")
        || line.contains("保修")
        || line.contains("质保")
        || line.contains("立省")
        || line.contains("年报")
}

fn infer_billing_cycle(
    lines: &[RealLine],
    line_sections: &[crate::html_dom::LineSection],
    period: Option<&(String, String)>,
    priority_snippets: &[&str],
) -> Option<String> {
    if let Some((start, end)) = period {
        if let Some(days) = approx_days_between(start, end) {
            if (26..=35).contains(&days) {
                return Some("monthly".into());
            }
            if (84..=96).contains(&days) {
                return Some("quarterly".into());
            }
            if (350..=380).contains(&days) {
                return Some("yearly".into());
            }
            if (6..=8).contains(&days) {
                return Some("weekly".into());
            }
        }
    }
    for &snippet in priority_snippets {
        let snip_low = snippet.to_ascii_lowercase();
        let cycles = detect_cycles_in_text(&snip_low, snippet);
        if cycles.len() == 1 {
            return Some(cycles[0].into());
        }
    }
    let mut body_cycles: BTreeSet<&'static str> = BTreeSet::new();
    let mut in_implicit_footer = false;
    for (idx, line) in lines.iter().enumerate() {
        let t = line.text.trim();
        if is_implicit_footer_marker(t) {
            in_implicit_footer = true;
        }
        let is_footer = line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if is_footer || is_promo_or_non_billing_cycle_line(t) {
            continue;
        }
        let low = t.to_ascii_lowercase();
        for c in detect_cycles_in_text(&low, t) {
            body_cycles.insert(c);
        }
    }
    if body_cycles.len() == 1 {
        body_cycles.into_iter().next().map(str::to_string)
    } else {
        None
    }
}

fn approx_days_between(start: &str, end: &str) -> Option<i64> {
    let s = ymd_to_days(start)?;
    let e = ymd_to_days(end)?;
    if e >= s {
        Some(e - s)
    } else {
        None
    }
}

fn ymd_to_days(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    // Howard Hinnant civil-from-days formula
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

// --- Real-World CSV Statement Parser (Alipay / WeChat / Bank / Generic) ---

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct CsvTransaction {
    pub row_number: usize,
    pub date: String,
    pub merchant: String,
    pub description: String,
    pub currency: String,
    pub amount_text: String,
    pub direction: String, // "expense" | "income" | "refund" | "neutral" | "unknown"
    pub account_hint: Option<String>,
    pub payment_method: Option<String>,
    pub status: Option<String>,
    pub raw_line: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct CsvExtraction {
    pub status: &'static str, // "matched" | "statement" | "no_match"
    pub reason: Option<&'static str>,
    pub encoding: &'static str,
    pub provider: String, // "alipay" | "wechat" | "generic"
    pub total_rows: usize,
    pub truncated: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub transactions: Vec<CsvTransaction>,
    pub candidates: Vec<RealCandidate>,
    pub adopt_amount_idx: Option<usize>,
    pub hints: ExtractedHints,
}

#[allow(dead_code)]
const MAX_CSV_RECORDS: usize = 50_000;
#[allow(dead_code)]
const MAX_CSV_FIELDS_PER_ROW: usize = 128;
#[allow(dead_code)]
const MAX_CSV_FIELD_BYTES: usize = 65_536;

pub fn decode_csv_bytes(raw: &[u8]) -> (String, &'static str) {
    // 1. UTF-8 BOM
    if let Some(stripped) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(stripped) {
            return (s.to_string(), "utf-8-bom");
        }
    }
    // 2. UTF-16LE BOM
    if raw.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(raw);
        return (
            decoded.trim_start_matches('\u{feff}').to_string(),
            "utf-16le",
        );
    }
    // 3. UTF-16BE BOM
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(raw);
        return (
            decoded.trim_start_matches('\u{feff}').to_string(),
            "utf-16be",
        );
    }
    // 4. Clean UTF-8
    if let Ok(s) = std::str::from_utf8(raw) {
        return (s.to_string(), "utf-8");
    }
    // 5. GB18030 / GBK (Alipay & Chinese bank CSV exports on Windows)
    let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
    (decoded.into_owned(), "gb18030")
}

#[allow(dead_code)]
struct CsvRecord {
    start_line: usize,
    fields: Vec<String>,
    raw_line: String,
}

#[allow(dead_code)]
fn parse_csv_records(text: &str) -> (Vec<CsvRecord>, bool) {
    let mut records = Vec::new();
    let mut hit_limit = false;
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut raw_line = String::new();
    let mut in_quotes = false;
    let mut field_quoted = false;
    let mut cur_line: usize = 1;
    let mut record_start_line: usize = 1;
    let mut has_data = false;

    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if !has_data {
            record_start_line = cur_line;
        }
        if in_quotes {
            has_data = true;
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    if field.len() < MAX_CSV_FIELD_BYTES {
                        field.push('"');
                    }
                    if raw_line.len() < MAX_CSV_FIELD_BYTES {
                        raw_line.push_str("\"\"");
                    }
                } else {
                    in_quotes = false;
                    if raw_line.len() < MAX_CSV_FIELD_BYTES {
                        raw_line.push('"');
                    }
                }
            } else if ch == '\r' || ch == '\n' {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                cur_line += 1;
                if field.len() < MAX_CSV_FIELD_BYTES {
                    field.push('\n');
                }
                if raw_line.len() < MAX_CSV_FIELD_BYTES {
                    raw_line.push(' ');
                }
            } else {
                if field.len() < MAX_CSV_FIELD_BYTES {
                    field.push(ch);
                }
                if raw_line.len() < MAX_CSV_FIELD_BYTES {
                    raw_line.push(ch);
                }
            }
        } else if ch == '"' && !field_quoted && field.trim().is_empty() {
            has_data = true;
            field.clear();
            in_quotes = true;
            field_quoted = true;
            if raw_line.len() < MAX_CSV_FIELD_BYTES {
                raw_line.push('"');
            }
        } else if ch == ',' {
            has_data = true;
            if fields.len() < MAX_CSV_FIELDS_PER_ROW {
                fields.push(field.trim().to_string());
            }
            field.clear();
            field_quoted = false;
            if raw_line.len() < MAX_CSV_FIELD_BYTES {
                raw_line.push(',');
            }
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            cur_line += 1;
            if has_data {
                if fields.len() < MAX_CSV_FIELDS_PER_ROW {
                    fields.push(field.trim().to_string());
                }
                if records.len() < MAX_CSV_RECORDS {
                    records.push(CsvRecord {
                        start_line: record_start_line,
                        fields: std::mem::take(&mut fields),
                        raw_line: std::mem::take(&mut raw_line),
                    });
                } else {
                    hit_limit = true;
                    break;
                }
                field.clear();
                field_quoted = false;
                has_data = false;
            }
        } else {
            has_data = true;
            if field.len() < MAX_CSV_FIELD_BYTES {
                field.push(ch);
            }
            if raw_line.len() < MAX_CSV_FIELD_BYTES {
                raw_line.push(ch);
            }
        }
    }

    if has_data && !hit_limit {
        if fields.len() < MAX_CSV_FIELDS_PER_ROW {
            fields.push(field.trim().to_string());
        }
        if records.len() < MAX_CSV_RECORDS {
            records.push(CsvRecord {
                start_line: record_start_line,
                fields,
                raw_line,
            });
        } else {
            hit_limit = true;
        }
    }

    (records, hit_limit)
}

#[allow(dead_code)]
fn extract_preamble_account(rec: &CsvRecord) -> Option<String> {
    let first = rec.fields.first().map_or("", String::as_str).trim();
    const PREFIXES: &[&str] = &[
        "账号:[",
        "支付宝账户：",
        "支付宝账户:",
        "支付宝账号：",
        "支付宝账号:",
        "微信昵称：[",
        "微信昵称:[",
        "微信昵称：",
        "微信昵称:",
        "微信号：",
        "微信号:",
        "昵称：",
        "昵称:",
        "账户名：",
        "账户名:",
        "导出账户：",
        "导出账号：",
    ];
    for &prefix in PREFIXES {
        if let Some(rest) = first.strip_prefix(prefix) {
            let cleaned = rest
                .trim()
                .trim_matches(['[', ']', '【', '】', ' ', ','])
                .trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
            // Handle split-column preamble like `支付宝账户：,alice@example.com`
            if let Some(second) = rec.fields.get(1) {
                let val = second
                    .trim()
                    .trim_matches(['[', ']', '【', '】', ' ', ','])
                    .trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn parse_csv_statement(raw: &[u8]) -> CsvExtraction {
    let (text, encoding) = decode_csv_bytes(raw);
    let (records, hit_record_limit) = parse_csv_records(&text);

    let mut provider = "generic".to_string();
    let mut saw_export_info = false;
    let mut preamble_account: Option<String> = None;
    for rec in records.iter().take(30) {
        let t = rec.raw_line.trim();
        if t.contains("支付宝") || t.contains("支付宝账户") || t.contains("支付宝账号")
        {
            provider = "alipay".into();
        } else if t.contains("微信支付")
            || t.contains("微信号：")
            || t.contains("微信号:")
            || t.contains("微信昵称")
        {
            provider = "wechat".into();
        }
        if t.contains("导出信息") {
            saw_export_info = true;
        }
        if preamble_account.is_none() {
            preamble_account = extract_preamble_account(rec);
        }
    }

    // Find the real CSV header record (skipping Alipay/WeChat preamble headers)
    let mut header_idx: Option<usize> = None;
    let mut headers: Vec<String> = Vec::new();
    for (idx, rec) in records.iter().enumerate().take(50) {
        if rec.fields.len() >= 3 && looks_like_csv_header(&rec.fields) {
            header_idx = Some(idx);
            headers = rec.fields.clone();
            break;
        }
    }

    let Some(h_idx) = header_idx else {
        return CsvExtraction {
            status: "no_match",
            reason: Some("csv_header_not_found"),
            encoding,
            provider,
            total_rows: 0,
            truncated: hit_record_limit,
            transactions: Vec::new(),
            candidates: Vec::new(),
            adopt_amount_idx: None,
            hints: ExtractedHints::default(),
        };
    };

    if provider == "generic" {
        if saw_export_info
            && headers.iter().any(|h| {
                h.contains("交易分类") || h.contains("收/付款方式") || h.contains("商家订单号")
            })
        {
            provider = "alipay".into();
        } else if headers.iter().any(|h| h.contains("当前状态"))
            && headers
                .iter()
                .any(|h| h.contains("金额(元)") || h.contains("金额（元）"))
        {
            provider = "wechat".into();
        }
    }

    let col_map = map_csv_columns(&headers);
    if col_map.amount.is_none() {
        return CsvExtraction {
            status: "no_match",
            reason: Some("csv_amount_column_missing"),
            encoding,
            provider,
            total_rows: 0,
            truncated: hit_record_limit,
            transactions: Vec::new(),
            candidates: Vec::new(),
            adopt_amount_idx: None,
            hints: ExtractedHints::default(),
        };
    }

    let provider_default_cur = if provider == "alipay" || provider == "wechat" {
        Some("CNY")
    } else {
        None
    };

    let mut transactions = Vec::new();
    let mut explicit_currencies: Vec<bool> = Vec::new();
    let mut total_rows = 0usize;
    let mut truncated = hit_record_limit;

    for rec in records.iter().skip(h_idx + 1) {
        let trimmed = rec.raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("---")
            || trimmed.starts_with("共")
            || trimmed.starts_with("导出时间")
            || trimmed.starts_with("特别提示")
        {
            continue;
        }
        let cols = &rec.fields;
        if cols.len() < 2 {
            continue;
        }
        let Some(amt_idx) = col_map.amount else {
            continue;
        };
        let Some(raw_amt) = cols.get(amt_idx) else {
            continue;
        };
        let explicit_currency = col_map
            .currency
            .and_then(|i| cols.get(i))
            .and_then(|c| normalize_currency(c));

        let Some(parsed_amt) = parse_csv_amount(
            raw_amt,
            explicit_currency,
            col_map.amount_currency,
            provider_default_cur,
        ) else {
            continue;
        };

        let date_raw = col_map
            .date
            .and_then(|i| cols.get(i))
            .map(|s| s.trim())
            .unwrap_or("");
        let date = parse_date_token(date_raw).unwrap_or_else(|| date_raw.to_string());

        let merchant = col_map
            .merchant
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let description = col_map
            .description
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let status = col_map
            .status
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let payment_method = col_map
            .payment_method
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let account_hint = col_map
            .account
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| preamble_account.clone());

        let dir_raw = col_map
            .direction
            .and_then(|i| cols.get(i))
            .map(|s| s.trim())
            .unwrap_or("");
        let direction = classify_csv_direction(
            dir_raw,
            status.as_deref(),
            parsed_amt.is_negative,
            col_map.amount_implies_expense,
        );

        total_rows += 1;
        if transactions.len() >= MAX_CSV_CANDIDATES {
            truncated = true;
            continue;
        }
        explicit_currencies.push(parsed_amt.has_explicit_currency);
        transactions.push(CsvTransaction {
            row_number: rec.start_line,
            date,
            merchant,
            description,
            currency: parsed_amt.currency,
            amount_text: parsed_amt.amount_text,
            direction,
            account_hint,
            payment_method,
            status,
            raw_line: rec.raw_line.clone(),
        });
    }

    let mut candidates = Vec::new();
    let mut adopt_amount_idx = None;

    // Only auto-adopt a 1-row CSV when it has BOTH an explicit expense/paid signal
    // AND an explicit (or provider-defined) currency.
    let can_adopt_single = transactions.len() == 1
        && transactions[0].direction == "expense"
        && explicit_currencies.first().copied().unwrap_or(false)
        && !transactions[0].currency.is_empty();
    if can_adopt_single {
        let tx = &transactions[0];
        let mut value = Map::new();
        value.insert("kind".into(), json!("stated_amount_paid"));
        value.insert("currency".into(), json!(tx.currency));
        value.insert("amount_text".into(), json!(tx.amount_text));
        value.insert("payment_verified".into(), json!(false));
        value.insert("merchant".into(), json!(tx.merchant));
        value.insert("description".into(), json!(tx.description));
        value.insert("date".into(), json!(tx.date));
        value.insert("row_number".into(), json!(tx.row_number));
        value.insert("provider".into(), json!(provider));
        candidates.push(RealCandidate {
            kind: "stated_amount_paid".into(),
            usable: true,
            excerpt: tx.raw_line.clone(),
            value,
            locator: json!({
                "kind": "csv_row",
                "rules_version": REAL_CSV_RULES_VERSION,
                "row_number": tx.row_number,
                "provider": provider,
            }),
        });
        adopt_amount_idx = Some(0);
    } else {
        for tx in &transactions {
            let mut value = Map::new();
            value.insert("kind".into(), json!("csv_transaction"));
            value.insert("row_number".into(), json!(tx.row_number));
            value.insert("date".into(), json!(tx.date));
            value.insert("merchant".into(), json!(tx.merchant));
            value.insert("description".into(), json!(tx.description));
            value.insert("currency".into(), json!(tx.currency));
            value.insert("amount_text".into(), json!(tx.amount_text));
            value.insert("direction".into(), json!(tx.direction));
            value.insert("account_hint".into(), json!(tx.account_hint));
            value.insert("payment_method".into(), json!(tx.payment_method));
            value.insert("status".into(), json!(tx.status));
            value.insert("provider".into(), json!(provider));
            candidates.push(RealCandidate {
                kind: "csv_transaction".into(),
                usable: false,
                excerpt: tx.raw_line.clone(),
                value,
                locator: json!({
                    "kind": "csv_row",
                    "rules_version": REAL_CSV_RULES_VERSION,
                    "row_number": tx.row_number,
                    "provider": provider,
                }),
            });
        }
    }

    let mut hints = ExtractedHints::default();
    if transactions.len() == 1 {
        let tx = &transactions[0];
        if !tx.merchant.is_empty() {
            hints.vendor = Some(tx.merchant.clone());
        }
        if !tx.description.is_empty() {
            hints.plan_name = Some(tx.description.clone());
        }
        if let Some(iso_date) = parse_date_token(&tx.date) {
            hints.bill_date = Some(iso_date);
        }
        hints.account_label = tx.account_hint.clone();
    } else {
        hints.vendor = Some(match provider.as_str() {
            "alipay" => "支付宝账单明细".into(),
            "wechat" => "微信支付账单明细".into(),
            _ => "CSV 账单流水".into(),
        });
        hints.category = Some("流水明细".into());
        hints.account_label = preamble_account;
    }

    let (status, reason) = if adopt_amount_idx.is_some() {
        ("matched", None)
    } else if !transactions.is_empty() {
        ("statement", None)
    } else {
        ("no_match", Some("csv_no_transactions"))
    };

    CsvExtraction {
        status,
        reason,
        encoding,
        provider,
        total_rows,
        truncated,
        transactions,
        candidates,
        adopt_amount_idx,
        hints,
    }
}

#[allow(dead_code)]
struct ParsedCsvAmount {
    currency: String,
    amount_text: String,
    is_negative: bool,
    has_explicit_currency: bool,
}

#[allow(dead_code)]
fn parse_csv_amount(
    raw: &str,
    explicit_currency: Option<&'static str>,
    header_currency: Option<&'static str>,
    provider_default: Option<&'static str>,
) -> Option<ParsedCsvAmount> {
    let mut s = raw.trim().trim_matches('\u{00a0}').trim();
    if s.is_empty() {
        return None;
    }
    let mut is_negative = false;

    // Accounting parentheses: `(20.00)`, `($20.00)`, `（¥15.00）`
    if let Some(inner) = s
        .strip_prefix('(')
        .and_then(|v| v.strip_suffix(')'))
        .or_else(|| s.strip_prefix('（').and_then(|v| v.strip_suffix('）')))
    {
        is_negative = true;
        s = inner.trim();
    }

    // Leading sign before currency or number: `-¥15.00`, `-$20.00`, `-20.00`
    if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('\u{2212}')) {
        is_negative = true;
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix('+') {
        s = rest.trim_start();
    }

    // Trailing minus: `20.00-`
    if !is_negative {
        if let Some(rest) = s.strip_suffix('-').or_else(|| s.strip_suffix('\u{2212}')) {
            let trimmed = rest.trim_end();
            if !trimmed.is_empty() {
                is_negative = true;
                s = trimmed;
            }
        }
    }

    // Sign AFTER prefix currency symbol: `¥-15.00`, `￥-15.00`, `$-20.00`, `US$-20.00`
    for &(sym, code) in CURRENCY_SYMBOLS {
        if let Some(after) = s.strip_prefix(sym) {
            let after_ws = after.trim_start();
            if let Some(rest) = after_ws
                .strip_prefix('-')
                .or_else(|| after_ws.strip_prefix('\u{2212}'))
            {
                is_negative = true;
                let unsigned = rest.trim_start();
                if let Some((num_raw, trailing)) = take_number_prefix(unsigned) {
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        let base = explicit_currency
                            .or_else(|| leading_iso_currency(trailing.trim_start()))
                            .unwrap_or(code);
                        return Some(ParsedCsvAmount {
                            currency: base.to_string(),
                            amount_text: amt,
                            is_negative,
                            has_explicit_currency: true,
                        });
                    }
                }
            } else if let Some(rest) = after_ws.strip_prefix('+') {
                let unsigned = rest.trim_start();
                if let Some((num_raw, trailing)) = take_number_prefix(unsigned) {
                    if let Some(amt) = normalize_amount_text(num_raw) {
                        let base = explicit_currency
                            .or_else(|| leading_iso_currency(trailing.trim_start()))
                            .unwrap_or(code);
                        return Some(ParsedCsvAmount {
                            currency: base.to_string(),
                            amount_text: amt,
                            is_negative,
                            has_explicit_currency: true,
                        });
                    }
                }
            }
            break;
        }
    }

    // Sign AFTER prefix ISO code: `USD -20.00`, `CNY -15.00`
    if let Some((code, after_code)) = strip_leading_iso_currency(s) {
        let after_ws =
            after_code.trim_start_matches([' ', ':', '：', '$', '¥', '￥', '€', '£', '₺']);
        if let Some(rest) = after_ws
            .strip_prefix('-')
            .or_else(|| after_ws.strip_prefix('\u{2212}'))
        {
            is_negative = true;
            let unsigned = rest.trim_start();
            if let Some((num_raw, _)) = take_number_prefix(unsigned) {
                if let Some(amt) = normalize_amount_text(num_raw) {
                    let base = explicit_currency.unwrap_or(code);
                    return Some(ParsedCsvAmount {
                        currency: base.to_string(),
                        amount_text: amt,
                        is_negative,
                        has_explicit_currency: true,
                    });
                }
            }
        }
    }

    // Standard unsigned money token with symbol or ISO code
    if let Some((c, a)) = find_money_in_str(s) {
        let final_cur = explicit_currency.unwrap_or(c);
        return Some(ParsedCsvAmount {
            currency: final_cur.to_string(),
            amount_text: a,
            is_negative,
            has_explicit_currency: true,
        });
    }

    // Bare numeric amount
    if let Some(a) = normalize_amount_text(s) {
        let explicit = explicit_currency.or(header_currency);
        let has_explicit_currency = explicit.is_some() || provider_default.is_some();
        let final_cur = explicit.or(provider_default).unwrap_or("");
        return Some(ParsedCsvAmount {
            currency: final_cur.to_string(),
            amount_text: a,
            is_negative,
            has_explicit_currency,
        });
    }

    None
}

#[allow(dead_code)]
#[derive(Default)]
struct CsvColumnMap {
    date: Option<usize>,
    merchant: Option<usize>,
    description: Option<usize>,
    amount: Option<usize>,
    amount_currency: Option<&'static str>,
    amount_implies_expense: bool,
    currency: Option<usize>,
    direction: Option<usize>,
    status: Option<usize>,
    payment_method: Option<usize>,
    account: Option<usize>,
}

#[allow(dead_code)]
fn looks_like_csv_header(cols: &[String]) -> bool {
    let m = map_csv_columns(cols);
    let score = usize::from(m.amount.is_some())
        + usize::from(m.date.is_some())
        + usize::from(m.merchant.is_some() || m.description.is_some())
        + usize::from(m.direction.is_some() || m.status.is_some());
    m.amount.is_some() && score >= 2
}

#[allow(dead_code)]
fn extract_header_currency(raw: &str) -> Option<&'static str> {
    for (open, close) in [('(', ')'), ('（', '）'), ('[', ']')] {
        if let Some(start) = raw.find(open) {
            let tail = &raw[start + open.len_utf8()..];
            if let Some(end) = tail.find(close) {
                let inner = tail[..end].trim();
                if let Some(code) = normalize_currency(inner) {
                    return Some(code);
                }
                match inner {
                    "元" | "人民币" | "¥" | "￥" => return Some("CNY"),
                    "$" => return Some("USD"),
                    "€" => return Some("EUR"),
                    "£" => return Some("GBP"),
                    "円" => return Some("JPY"),
                    "₺" | "里拉" | "土耳其里拉" => return Some("TRY"),
                    _ => {}
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
fn score_csv_amount_column(raw: &str, low: &str) -> (u8, bool) {
    // Strictly reject discount, original price, fee, tax, refund, and running-balance columns
    const EXCLUDED_ZH: &[&str] = &[
        "优惠金额",
        "折扣金额",
        "立减金额",
        "红包金额",
        "抵扣金额",
        "原订单金额",
        "商品原价",
        "原价",
        "退款金额",
        "手续费",
        "税额",
        "余额",
    ];
    const EXCLUDED_EN: &[&str] = &[
        "discount",
        "original price",
        "original amount",
        "subtotal",
        "tax",
        "fee",
        "refunded",
        "balance",
    ];
    if EXCLUDED_ZH.iter().any(|k| raw.contains(k)) || EXCLUDED_EN.iter().any(|k| low.contains(k)) {
        return (0, false);
    }

    let base_low = low.split(['(', '[']).next().unwrap_or(low).trim();

    if raw.contains("实付金额") || raw == "实付" || raw == "实付款" {
        return (100, true);
    }
    if raw.contains("支付金额")
        || raw.contains("付款金额")
        || raw.contains("扣款金额")
        || raw.contains("已付金额")
        || matches!(
            base_low,
            "amount paid" | "amount_paid" | "paid amount" | "charge amount"
        )
    {
        return (95, true);
    }
    if matches!(base_low, "debit" | "withdrawal" | "outflow") || raw.contains("支出金额") {
        return (90, true);
    }
    if raw == "金额(元)"
        || raw == "金额（元）"
        || raw == "金额"
        || raw.contains("交易金额")
        || raw == "订单金额"
    {
        return (85, false);
    }
    if matches!(
        base_low,
        "total amount" | "total_amount" | "amount" | "total"
    ) {
        return (80, false);
    }
    if matches!(base_low, "gross" | "gross amount") {
        return (72, false);
    }
    if matches!(base_low, "net" | "net amount") {
        return (70, false);
    }
    if base_low == "charge" {
        return (68, true);
    }
    if base_low == "price" {
        return (65, false);
    }
    if raw.contains("金额") {
        return (50, false);
    }
    (0, false)
}

#[allow(dead_code)]
fn map_csv_columns(headers: &[String]) -> CsvColumnMap {
    let mut map = CsvColumnMap::default();
    let mut best_amount_score = 0u8;
    let mut normalized: BTreeMap<usize, String> = BTreeMap::new();
    for (idx, h) in headers.iter().enumerate() {
        normalized.insert(idx, h.trim().trim_matches('\u{feff}').to_ascii_lowercase());
    }
    for (idx, h) in &normalized {
        let raw = headers[*idx].trim().trim_matches('\u{feff}');
        if map.date.is_none()
            && (raw.contains("交易时间")
                || raw.contains("付款时间")
                || raw.contains("支付时间")
                || raw.contains("创建时间")
                || raw.contains("记账日期")
                || raw.contains("入账日期")
                || raw.contains("日期")
                || h == "date"
                || h == "timestamp"
                || h.contains("transaction date")
                || h.contains("billing date")
                || h.contains("payment date")
                || h.contains("posting date")
                || h.contains("created"))
        {
            map.date = Some(*idx);
        }
        if map.merchant.is_none()
            && (raw.contains("交易对方")
                || raw.contains("商户名称")
                || raw.contains("交易商户")
                || raw.contains("商家")
                || raw.contains("收款方")
                || h == "merchant"
                || h == "vendor"
                || h == "payee"
                || h == "seller"
                || h == "service"
                || h == "counterparty"
                || h == "store"
                || h == "company")
        {
            map.merchant = Some(*idx);
        }
        if map.description.is_none()
            && (raw.contains("商品说明")
                || raw.contains("商品名称")
                || raw == "商品"
                || raw.contains("交易类型")
                || raw.contains("摘要")
                || h == "description"
                || h == "item"
                || h == "plan"
                || h == "memo"
                || h == "product")
        {
            map.description = Some(*idx);
        }
        let (amt_score, implies_expense) = score_csv_amount_column(raw, h);
        if amt_score > best_amount_score {
            best_amount_score = amt_score;
            map.amount = Some(*idx);
            map.amount_currency = extract_header_currency(raw);
            map.amount_implies_expense = implies_expense;
        }
        if map.currency.is_none() && (raw.contains("币种") || h == "currency") {
            map.currency = Some(*idx);
        }
        if map.direction.is_none()
            && (raw == "收/支"
                || raw.contains("收支")
                || raw.contains("借贷")
                || h == "direction"
                || h == "type"
                || h == "flow"
                || h == "dr/cr")
        {
            map.direction = Some(*idx);
        }
        if map.status.is_none()
            && (raw.contains("交易状态")
                || raw.contains("当前状态")
                || raw == "状态"
                || h == "status"
                || h == "state")
        {
            map.status = Some(*idx);
        }
        if map.payment_method.is_none()
            && (raw.contains("支付方式")
                || raw.contains("收/付款方式")
                || h.contains("payment")
                || h == "card")
        {
            map.payment_method = Some(*idx);
        }
        if map.account.is_none()
            && (raw.contains("账号")
                || raw.contains("账户")
                || raw.contains("邮箱")
                || h == "account"
                || h == "account_id"
                || h == "email"
                || h == "account_email"
                || h.contains("customer email"))
        {
            map.account = Some(*idx);
        }
    }
    map
}

#[allow(dead_code)]
fn classify_csv_direction(
    dir_raw: &str,
    status: Option<&str>,
    is_negative: bool,
    amount_implies_expense: bool,
) -> String {
    let dir_low = dir_raw.to_ascii_lowercase();
    let status_raw = status.unwrap_or("");
    let status_low = status_raw.to_ascii_lowercase();

    if status_raw.contains("退款")
        || status_low.contains("refund")
        || status_raw.contains("交易关闭")
        || status_low.contains("closed")
        || status_low.contains("failed")
        || status_low.contains("void")
        || status_low.contains("canceled")
        || status_low.contains("cancelled")
        || dir_raw.contains("退款")
        || dir_low.contains("refund")
    {
        return "refund".into();
    }
    if dir_raw.contains("中性交易")
        || dir_raw.contains("不计收支")
        || dir_raw.contains("其他")
        || dir_raw == "/"
        || dir_low == "neutral"
        || dir_low == "transfer"
    {
        return "neutral".into();
    }
    if dir_raw.contains("支出")
        || dir_low == "expense"
        || dir_low == "debit"
        || dir_low == "out"
        || dir_low == "charge"
        || dir_low == "payment"
        || dir_low == "purchase"
    {
        return "expense".into();
    }
    if dir_raw.contains("收入") || dir_low == "income" || dir_low == "credit" || dir_low == "in" {
        return "income".into();
    }
    if is_negative {
        return "refund".into();
    }
    if amount_implies_expense
        || status_low == "paid"
        || status_low == "succeeded"
        || status_low == "charged"
        || status_raw.contains("支付成功")
        || status_raw.contains("付款成功")
    {
        return "expense".into();
    }
    "unknown".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_international_and_chinese_money_tokens() {
        assert_eq!(find_money_in_str("$19.99"), Some(("USD", "19.99".into())));
        assert_eq!(
            find_money_in_str("US$ 1,299.50"),
            Some(("USD", "1299.50".into()))
        );
        assert_eq!(find_money_in_str("¥98.00"), Some(("CNY", "98.00".into())));
        assert_eq!(find_money_in_str("￥128"), Some(("CNY", "128.00".into())));
        assert_eq!(find_money_in_str("68.50元"), Some(("CNY", "68.50".into())));
        assert_eq!(find_money_in_str("98.00 元"), Some(("CNY", "98.00".into())));
        assert_eq!(find_money_in_str("€12,99"), Some(("EUR", "12.99".into())));
        assert_eq!(find_money_in_str("19,99 €"), Some(("EUR", "19.99".into())));
        assert_eq!(
            find_money_in_str("1.299,50 €"),
            Some(("EUR", "1299.50".into()))
        );
        assert_eq!(find_money_in_str("20.00 $"), Some(("USD", "20.00".into())));
        assert_eq!(find_money_in_str("15.00 £"), Some(("GBP", "15.00".into())));
        assert_eq!(
            find_money_in_str("$20.00/mo"),
            Some(("USD", "20.00".into()))
        );
        assert_eq!(find_money_in_str("¥98/年"), Some(("CNY", "98.00".into())));
        assert_eq!(
            find_money_in_str("(USD 19.99)"),
            Some(("USD", "19.99".into()))
        );
        assert_eq!(find_money_in_str("A$29.00"), Some(("AUD", "29.00".into())));
        assert_eq!(find_money_in_str("C$35.00"), Some(("CAD", "35.00".into())));
        assert_eq!(find_money_in_str("S$12.50"), Some(("SGD", "12.50".into())));
        assert_eq!(
            find_money_in_str("VISA$20.00"),
            Some(("USD", "20.00".into()))
        );
        assert_eq!(
            find_money_in_str("Qty 1 $20.00"),
            Some(("USD", "20.00".into()))
        );
        assert_eq!(find_money_in_str("GBP 9.99"), Some(("GBP", "9.99".into())));
        assert_eq!(
            find_money_in_str("JPY 1,200"),
            Some(("JPY", "1200.00".into()))
        );
        assert_eq!(
            find_money_in_str("$25.00 CAD"),
            Some(("CAD", "25.00".into()))
        );
        // Turkish Lira (`TRY` / `₺` / `TL` / `里拉`) without colliding with English "Try ..."
        assert_eq!(normalize_currency("try"), Some("TRY"));
        assert_eq!(normalize_currency("TL"), Some("TRY"));
        assert_eq!(find_money_in_str("₺199.99"), Some(("TRY", "199.99".into())));
        assert_eq!(
            find_money_in_str("₺ 1.299,50"),
            Some(("TRY", "1299.50".into()))
        );
        assert_eq!(
            find_money_in_str("199,99 ₺"),
            Some(("TRY", "199.99".into()))
        );
        assert_eq!(
            find_money_in_str("TRY 249.99"),
            Some(("TRY", "249.99".into()))
        );
        assert_eq!(
            find_money_in_str("TRY ₺149,99"),
            Some(("TRY", "149.99".into()))
        );
        assert_eq!(
            find_money_in_str("249.99 TRY"),
            Some(("TRY", "249.99".into()))
        );
        assert_eq!(
            find_money_in_str("149,99 TL"),
            Some(("TRY", "149.99".into()))
        );
        assert_eq!(
            find_money_in_str("TL 149,99"),
            Some(("TRY", "149.99".into()))
        );
        assert_eq!(
            find_money_in_str("299.00里拉"),
            Some(("TRY", "299.00".into()))
        );
        assert_eq!(
            find_money_in_str("299.00 土耳其里拉"),
            Some(("TRY", "299.00".into()))
        );
        assert_eq!(find_money_in_str("Try 7 days free"), None);
        assert_eq!(find_money_in_str("try 30 days for free"), None);
        assert_eq!(find_money_in_str("TRY 7 DAYS FREE"), None);
        assert_eq!(find_money_in_str("1 try remaining"), None);
        // Reject malformed European grouping and date-like commas
        assert_eq!(normalize_amount_text("1.299,50"), Some("1299.50".into()));
        assert_eq!(normalize_amount_text("1.2.3,45"), None);
        assert_eq!(normalize_amount_text("2026.01,00"), None);
        assert_eq!(find_money_in_str("1.2.3,45 EUR"), None);
    }

    #[test]
    fn parses_bilingual_service_periods_and_dot_dates() {
        assert_eq!(
            match_period_line("Billing period: Oct 1, 2026 - Nov 1, 2026"),
            Some(("2026-10-01".into(), "2026-11-01".into()))
        );
        assert_eq!(
            match_period_line("服务周期：2026年1月1日 至 2026年12月31日"),
            Some(("2026-01-01".into(), "2026-12-31".into()))
        );
        assert_eq!(
            match_period_line("Jan 15 - Feb 15, 2026"),
            Some(("2026-01-15".into(), "2026-02-15".into()))
        );
        assert_eq!(
            parse_date_token("2026.05.01"),
            Some("2026-05-01".to_string())
        );
        assert_eq!(
            parse_date_token("2024.02.29"),
            Some("2024-02-29".to_string())
        );
        assert_eq!(parse_date_token("2026.02.29"), None);
        assert_eq!(parse_date_token("2026-04-31"), None);
        assert_eq!(parse_date_token("2026-13-01"), None);
    }

    #[test]
    fn extracts_styled_html_email_safely_ignoring_hidden_and_scripts() {
        let html = r#"<!doctype html>
<html>
<head><style>.price { color: green; }</style><script>alert("Amount paid $999.00");</script></head>
<body>
  <div style="display: none">Amount paid $888.00</div>
  <h1>OpenAI Receipt</h1>
  <p>From: OpenAI, LLC</p>
  <p>Account email: alice@example.com</p>
  <p>Date paid: October 5, 2026</p>
  <table style="border:1px solid #ccc">
    <tr><th>Plan</th><td>ChatGPT Plus (Monthly)</td></tr>
    <tr><th>Billing period</th><td>Oct 5, 2026 - Nov 5, 2026</td></tr>
    <tr><th>Amount paid</th><td class="price">$20.00</td></tr>
  </table>
</body>
</html>"#;
        let res = extract_real_html(html);
        assert_eq!(res.status, "matched");
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "20.00");
        let per = &res.candidates[res.adopt_period_idx.unwrap()];
        assert_eq!(per.value["period_start"], "2026-10-05");
        assert_eq!(per.value["period_end"], "2026-11-05");
        assert_eq!(res.hints.vendor.as_deref(), Some("OpenAI, LLC"));
        assert_eq!(
            res.hints.account_label.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(res.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(res.hints.bill_date.as_deref(), Some("2026-10-05"));
    }

    #[test]
    fn handles_nested_html_tables_br_splitting_preheaders_del_and_zwsp() {
        let html = concat!(
            "<html><body>",
            "<div style=\"opacity:0; max-height:0px; font-size:0; mso-hide:all\">Amount paid: $777.00</div>",
            "<div style=\"opacity: 0.5\">From: Cursor</div>",
            "<table><tr><td>",
            "<table>",
            "<tr><th>Plan</th><td>Cursor Pro<br>2026.05.01 - 2026.06.01</td></tr>",
            "<tr><th>A\u{200B}mount p\u{200C}aid</th><td><del>$40.00</del> <s>$35.00</s> ",
            "<span style=\"text-decoration: line-through\">$30.00</span> $\u{FEFF}20.00\u{00AD}/mo</td></tr>",
            "</table>",
            "</td></tr></table>",
            "</body></html>",
        );
        let res = extract_real_html(html);
        assert_eq!(res.status, "matched");
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "20.00");
        let per = &res.candidates[res.adopt_period_idx.unwrap()];
        assert_eq!(per.value["period_start"], "2026-05-01");
        assert_eq!(per.value["period_end"], "2026-06-01");
        assert_eq!(res.hints.vendor.as_deref(), Some("Cursor"));
    }

    #[test]
    fn infers_jpy_vs_cny_for_yen_symbol_from_document_context() {
        let jpy_html = r#"<html><body>
            <h2>Tokyo Cloud Receipt</h2>
            <p>消費税 10% included (日本)</p>
            <p>Amount paid: ¥1,500</p>
        </body></html>"#;
        let res_jpy = extract_real_html(jpy_html);
        assert_eq!(res_jpy.status, "matched");
        let amt = &res_jpy.candidates[res_jpy.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "JPY");
        assert_eq!(amt.value["amount_text"], "1500.00");

        let cny_html = r#"<html><body>
            <h2>人民币收据 (日本旅游纪念品)</h2>
            <p>实付金额：¥98.00</p>
        </body></html>"#;
        let res_cny = extract_real_html(cny_html);
        assert_eq!(res_cny.status, "matched");
        let amt_cny = &res_cny.candidates[res_cny.adopt_amount_idx.unwrap()];
        assert_eq!(amt_cny.value["currency"], "CNY");
        assert_eq!(amt_cny.value["amount_text"], "98.00");
    }

    #[test]
    fn extracts_chinese_shudianpiao_preferring_jiasuiheji_and_metadata() {
        let fapiao_html = r#"<html><body>
            <h2>电子发票（普通发票）数电票</h2>
            <p>销方名称：腾讯云计算（北京）有限责任公司</p>
            <p>项目名称：*信息技术服务*云服务器包年</p>
            <p>开票日期：2026.05.01</p>
            <p>账号：个人</p>
            <table>
              <tr><th>合计</th><td>¥92.45</td></tr>
              <tr><th>税额</th><td>¥5.55</td></tr>
              <tr><th>价税合计（大写）玖拾捌元整</th><td>（小写）98.00</td></tr>
            </table>
        </body></html>"#;
        let res = extract_real_html(fapiao_html);
        assert_eq!(res.status, "matched");
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "CNY");
        assert_eq!(amt.value["amount_text"], "98.00");
        assert_eq!(
            res.hints.vendor.as_deref(),
            Some("腾讯云计算（北京）有限责任公司")
        );
        assert_eq!(
            res.hints.plan_name.as_deref(),
            Some("*信息技术服务*云服务器包年")
        );
        assert_eq!(res.hints.account_label.as_deref(), Some("个人"));
        assert_eq!(res.hints.bill_date.as_deref(), Some("2026-05-01"));
    }

    #[test]
    fn avoids_false_vendor_and_zero_due_conflicts() {
        let html = r#"<html><body>
            <h2>Receipt</h2>
            <p>Powered by Stripe</p>
            <p>From: Stripe, Inc.</p>
            <p>From 2026-10-01 to 2026-11-01</p>
            <p>Merchant: Notion Labs</p>
            <p>Subtotal: $18.00</p>
            <p>Total excluding tax: $18.00</p>
            <p>Total tax: $2.00</p>
            <p>Total: $20.00</p>
            <p>Amount paid: $20.00</p>
            <p>Total due: $0.00</p>
            <p>Balance due: $0.00</p>
        </body></html>"#;
        let res = extract_real_html(html);
        assert_eq!(res.status, "matched");
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "20.00");
        let per = &res.candidates[res.adopt_period_idx.unwrap()];
        assert_eq!(per.value["period_start"], "2026-10-01");
        assert_eq!(per.value["period_end"], "2026-11-01");
        assert_eq!(res.hints.vendor.as_deref(), Some("Notion Labs"));

        // Paid receipt with Total + Total due $0.00 (no explicit Amount paid) must not conflict
        let total_only = r#"<html><body>
            <h2>Invoice Paid</h2>
            <p>From 2026-10-01 to 2026-11-01</p>
            <p>Total: $20.00</p>
            <p>Total due: $0.00</p>
        </body></html>"#;
        let res2 = extract_real_html(total_only);
        assert_eq!(res2.status, "matched");
        let amt2 = &res2.candidates[res2.adopt_amount_idx.unwrap()];
        assert_eq!(amt2.value["amount_text"], "20.00");
        assert!(res2.hints.vendor.is_none());
    }

    #[test]
    fn parses_alipay_gbk_and_wechat_utf8_csv_statements() {
        let alipay_utf8 = "支付宝交易记录明细查询\n账号:[alice@example.com]\n------------------------------------\n交易时间,交易分类,交易对方,商品说明,收/支,金额,收/付款方式,交易状态\n2026-10-01 09:00:00,数字娱乐,Apple,iCloud+ 2TB包月,支出,68.00,招商银行,交易成功\n2026-10-03 12:30:00,办公效率,金山办公,WPS超级会员年卡,支出,148.00,余额宝,交易成功\n2026-10-05 18:00:00,退款,某商家,退款测试,收入,15.00,余额,退款成功\n";
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode(alipay_utf8);
        let res = parse_csv_statement(&gbk_bytes);
        assert_eq!(res.encoding, "gb18030");
        assert_eq!(res.provider, "alipay");
        assert_eq!(res.status, "statement");
        assert_eq!(res.transactions.len(), 3);
        assert_eq!(res.transactions[0].merchant, "Apple");
        assert_eq!(res.transactions[0].currency, "CNY");
        assert_eq!(res.transactions[0].amount_text, "68.00");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[2].direction, "refund");
    }

    #[test]
    fn parses_rfc4180_multiline_utf16_negatives_neutral_and_honest_unknown_csv() {
        // 1. Multiline RFC 4180 CSV with embedded newline, escaped quotes, and negative formats
        let multiline = "Date,Merchant,Description,Amount\r\n\
2026-10-01,OpenAI,\"ChatGPT Plus\r\n\"\"Team\"\" renewal\",$-20.00\r\n\
2026-10-02,WeChat,\"Note\nline 2\",¥-15.00\r\n\
2026-10-03,Bank,Credit adjustment,(20.00)\r\n\
2026-10-04,Stripe,Refund,($35.50)\r\n";
        let res = parse_csv_statement(multiline.as_bytes());
        assert_eq!(res.status, "statement");
        assert_eq!(res.transactions.len(), 4);
        assert_eq!(
            res.transactions[0].description,
            "ChatGPT Plus\n\"Team\" renewal"
        );
        assert_eq!(res.transactions[0].currency, "USD");
        assert_eq!(res.transactions[0].amount_text, "20.00");
        assert_eq!(res.transactions[0].direction, "refund");
        assert_eq!(res.transactions[1].currency, "CNY");
        assert_eq!(res.transactions[1].amount_text, "15.00");
        assert_eq!(res.transactions[1].direction, "refund");
        assert_eq!(res.transactions[2].amount_text, "20.00");
        assert_eq!(res.transactions[2].direction, "refund");
        assert_eq!(res.transactions[3].currency, "USD");
        assert_eq!(res.transactions[3].amount_text, "35.50");
        assert_eq!(res.transactions[3].direction, "refund");

        // 2. UTF-16LE BOM CSV
        let utf16_text =
            "Date,Merchant,Amount (USD),Direction\r\n2026-10-01,Cursor,20.00,expense\r\n";
        let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
        for unit in utf16_text.encode_utf16() {
            utf16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let res16 = parse_csv_statement(&utf16_bytes);
        assert_eq!(res16.encoding, "utf-16le");
        assert_eq!(res16.status, "matched");
        assert_eq!(res16.adopt_amount_idx, Some(0));
        assert_eq!(res16.transactions[0].currency, "USD");
        assert_eq!(res16.transactions[0].amount_text, "20.00");

        // 3. 2024-2026 Alipay preamble, neutral transaction, and paid-amount column priority
        let alipay_new = "导出信息：\n支付宝账户：alice@example.com\n交易时间,交易分类,交易对方,商品说明,收/支,优惠金额,实付金额,交易状态\n2026-10-01 09:00:00,转账,余额宝,转入余额宝,中性交易,0.00,500.00,交易成功\n2026-10-02 10:00:00,软件,金山办公,WPS会员,支出,10.00,88.00,交易成功\n";
        let res_ali = parse_csv_statement(alipay_new.as_bytes());
        assert_eq!(res_ali.provider, "alipay");
        assert_eq!(
            res_ali.hints.account_label.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(res_ali.transactions.len(), 2);
        assert_eq!(res_ali.transactions[0].direction, "neutral");
        assert_eq!(res_ali.transactions[1].direction, "expense");
        assert_eq!(res_ali.transactions[1].amount_text, "88.00");

        // 4. Generic 1-row CSV without explicit direction/currency MUST NOT auto-adopt blindly
        let generic_one = "Date,Merchant,Amount\n2026-10-01,Acme,20.00\n";
        let res_gen = parse_csv_statement(generic_one.as_bytes());
        assert_eq!(res_gen.status, "statement");
        assert!(res_gen.adopt_amount_idx.is_none());
        assert_eq!(res_gen.transactions[0].direction, "unknown");
    }

    #[test]
    fn refuses_credit_note_and_conflicting_amounts() {
        let credit = r#"<html><body><p>Document: Credit Note</p><p>Total $20.00</p></body></html>"#;
        let res = extract_real_html(credit);
        assert!(res.adopt_amount_idx.is_none());

        let refund_zh =
            r#"<html><body><p>负数发票（红字发票）</p><p>价税合计（小写）¥98.00</p></body></html>"#;
        let res_zh = extract_real_html(refund_zh);
        assert!(res_zh.adopt_amount_idx.is_none());

        let refund_en = r#"<html><body><p>Refund Confirmation</p><p>Amount refunded: $20.00</p><p>Amount paid: $20.00</p></body></html>"#;
        let res_en = extract_real_html(refund_en);
        assert!(res_en.adopt_amount_idx.is_none());

        let conflict =
            r#"<html><body><p>Amount paid: $20.00</p><p>Amount paid: $35.00</p></body></html>"#;
        let res2 = extract_real_html(conflict);
        assert_eq!(res2.status, "conflict");
        assert!(res2.adopt_amount_idx.is_none());
    }

    #[test]
    fn extracts_google_one_play_receipts_chinese_and_english_with_nested_tables() {
        // 1. Realistic Chinese Google Play / Google One receipt with nested <div> inside <td>
        let zh_html = r#"<!doctype html>
<html>
<body>
  <table>
    <tr><td><div>Google Play</div></td></tr>
    <tr><td><div>感谢您。您已续订来自 Google LLC 的 Google One 订阅。</div></td></tr>
    <tr><td><div>订单号：GPA.3318-1234-5678-90123</div></td></tr>
    <tr><td><div>订购日期：2026年10月15日 上午10:23:14 GMT+8</div></td></tr>
    <tr><td><div>您的账号：alice.cloud@gmail.com</div></td></tr>
    <tr><td>
      <table>
        <tr>
          <th><div>项</div></th>
          <th><div>价格</div></th>
        </tr>
        <tr>
          <td><div>2 TB（Google One）(Google One)</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
        <tr>
          <td><div>自动续订价格</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
        <tr>
          <td><div>税费</div></td>
          <td><div>US$0.00</div></td>
        </tr>
        <tr>
          <td><div>总计</div></td>
          <td><div>US$9.99/月</div></td>
        </tr>
      </table>
    </td></tr>
    <tr><td><div>付款方式：Visa-1234</div></td></tr>
  </table>
</body>
</html>"#;
        let res_zh = extract_real_html(zh_html);
        assert_eq!(res_zh.status, "matched");
        let amt = &res_zh.candidates[res_zh.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "9.99");
        assert_eq!(res_zh.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_zh.hints.plan_name.as_deref(),
            Some("2 TB（Google One）(Google One)")
        );
        assert_eq!(res_zh.hints.bill_date.as_deref(), Some("2026-10-15"));
        assert_eq!(
            res_zh.hints.account_label.as_deref(),
            Some("alice.cloud@gmail.com")
        );
        assert_eq!(res_zh.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(res_zh.hints.category.as_deref(), Some("云存储"));

        // 2. Realistic English Google Play / Google One receipt with multi-line item cell,
        //    cross-line labels, noreply sender trap, and annual promo footer
        let en_html = r#"<!doctype html>
<html>
<body>
  <p>From: Google Play</p>
  <p>Email: googleplay-noreply@google.com</p>
  <p>Thank you. Your subscription to Google One on Google Play has been renewed.</p>
  <p>Subscription will automatically renew unless canceled.</p>
  <div>Order number:</div>
  <div>GPA.3318-9999-8888-77777</div>
  <div>Order date:</div>
  <div>Oct 15, 2026 10:23:14 AM GMT+8</div>
  <div>Your account:</div>
  <div>bob.dev@gmail.com</div>
  <table>
    <tr><td><div>Item</div></td><td><div>Price</div></td></tr>
    <tr>
      <td><div>Google AI Pro (2 TB) (Google One)</div><div>Google LLC</div></td>
      <td><div>$19.99/month</div></td>
    </tr>
    <tr><td><div>Tax</div></td><td><div>$0.00</div></td></tr>
    <tr><td><div>Total</div></td><td><div>$19.99/month</div></td></tr>
  </table>
  <p>Switch to an annual plan anytime to save 16%.</p>
</body>
</html>"#;
        let res_en = extract_real_html(en_html);
        assert_eq!(res_en.status, "matched");
        let amt_en = &res_en.candidates[res_en.adopt_amount_idx.unwrap()];
        assert_eq!(amt_en.value["currency"], "USD");
        assert_eq!(amt_en.value["amount_text"], "19.99");
        assert_eq!(res_en.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_en.hints.plan_name.as_deref(),
            Some("Google AI Pro (2 TB) (Google One)")
        );
        assert_eq!(res_en.hints.bill_date.as_deref(), Some("2026-10-15"));
        assert_eq!(
            res_en.hints.account_label.as_deref(),
            Some("bob.dev@gmail.com")
        );
        assert_eq!(res_en.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(res_en.hints.category.as_deref(), Some("云存储"));

        // 3. Multi-column Stripe/SaaS table + headerless yearly Google One receipt
        let stripe_3col = r#"<html><body>
            <h2>Receipt</h2>
            <table><tr><td>From: Notion Labs</td><td>Order date: 2026-11-01</td></tr></table>
            <table>
              <tr><th>Description</th><th>Qty</th><th>Amount</th></tr>
              <tr><td>Plus Plan (Annual)</td><td>1</td><td>$120.00/year</td></tr>
            </table>
            <p>Total: $120.00</p>
        </body></html>"#;
        let res_3col = extract_real_html(stripe_3col);
        assert_eq!(res_3col.status, "matched");
        assert_eq!(res_3col.hints.vendor.as_deref(), Some("Notion Labs"));
        assert_eq!(res_3col.hints.bill_date.as_deref(), Some("2026-11-01"));
        assert_eq!(
            res_3col.hints.plan_name.as_deref(),
            Some("Plus Plan (Annual)")
        );
        assert_eq!(res_3col.hints.billing_cycle.as_deref(), Some("yearly"));

        let headerless_zh = r#"<html><body>
            <h2>您的 Google One 收据</h2>
            <p>购买日期：2026年11月02日</p>
            <table>
              <tr><td>Google One (100 GB)</td><td>HK$150.00/年</td></tr>
              <tr><td>总计（含税）</td><td>HK$150.00/年</td></tr>
            </table>
        </body></html>"#;
        let res_hl = extract_real_html(headerless_zh);
        assert_eq!(res_hl.status, "matched");
        let amt_hl = &res_hl.candidates[res_hl.adopt_amount_idx.unwrap()];
        assert_eq!(amt_hl.value["currency"], "HKD");
        assert_eq!(amt_hl.value["amount_text"], "150.00");
        assert_eq!(res_hl.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_hl.hints.plan_name.as_deref(),
            Some("Google One (100 GB)")
        );
        assert_eq!(res_hl.hints.bill_date.as_deref(), Some("2026-11-02"));
        assert_eq!(res_hl.hints.billing_cycle.as_deref(), Some("yearly"));
    }

    #[test]
    fn extracts_google_one_tax_included_and_free_trial_zero_without_future_price() {
        // 1. Tax-included Chinese total must NOT be dropped by tax-line filter
        let tax_incl_zh = r#"<html><body>
            <h2>您的 Google Play 订单收据</h2>
            <p>订购日期：2026年10月15日 上午10:23:14 GMT+8</p>
            <p>您的账号：user.one@gmail.com</p>
            <table>
              <tr><th>项</th><th>价格</th></tr>
              <tr><td>2 TB（Google One）</td><td>US$9.99/月</td></tr>
              <tr><td>自动续订价格</td><td>US$9.99/月</td></tr>
              <tr><td>总计（内含相关税费）</td><td>US$9.99/月</td></tr>
            </table>
        </body></html>"#;
        let res_zh = extract_real_html(tax_incl_zh);
        assert_eq!(res_zh.status, "matched");
        let amt = &res_zh.candidates[res_zh.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "9.99");
        assert_eq!(res_zh.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_zh.hints.plan_name.as_deref(),
            Some("2 TB（Google One）")
        );
        assert_eq!(res_zh.hints.bill_date.as_deref(), Some("2026-10-15"));
        assert_eq!(res_zh.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(
            res_zh.hints.account_label.as_deref(),
            Some("user.one@gmail.com")
        );

        // 2. Free-trial $0.00 receipt with future Auto-renewing price $9.99 & "will renew on" clause
        let trial_en = r#"<html><body>
            <h2>Your Google Play Order Receipt</h2>
            <p>Order date: Oct 15, 2026 10:23:14 AM GMT+8</p>
            <p>Your account: trial.user@gmail.com</p>
            <table>
              <tr><th>Item</th><th>Price</th></tr>
              <tr><td>Google One (2 TB) - 1 month free trial</td><td>$0.00</td></tr>
              <tr><td>Auto-renewing price</td><td>$9.99/month</td></tr>
              <tr><td>Tax</td><td>$0.00</td></tr>
              <tr><td>Total</td><td>$0.00</td></tr>
            </table>
            <p>Your subscription will renew on Nov 15, 2026 unless canceled.</p>
        </body></html>"#;
        let res_trial = extract_real_html(trial_en);
        assert_eq!(res_trial.status, "matched");
        let amt_trial = &res_trial.candidates[res_trial.adopt_amount_idx.unwrap()];
        assert_eq!(amt_trial.value["currency"], "USD");
        assert_eq!(amt_trial.value["amount_text"], "0.00");
        assert_eq!(res_trial.hints.bill_date.as_deref(), Some("2026-10-15"));
    }

    #[test]
    fn extracts_stripe_mjml_display_block_and_unseen_merchant_kestrel_metrics() {
        let html = r#"<!doctype html>
<html>
<head><title>Your receipt from Kestrel Metrics #1042-8891</title></head>
<body>
  <table>
    <tr>
      <td style="font-size:0px; padding:0">
        <div style="font-size:14px">
          <img src="https://cdn.example/logo.png" alt="Kestrel Metrics">
          <p><span style="display:block">Amount paid</span><span style="display:block">$32.48</span></p>
          <table>
            <tr><th>AMOUNT PAID</th><th>DATE PAID</th><th>PAYMENT METHOD</th></tr>
            <tr><td>$32.48</td><td>Oct 5, 2026</td><td>Visa - 4242</td></tr>
          </table>
          <h3>Summary</h3>
          <table>
            <tr>
              <td><div>Pro Team Plan</div><div>Oct 5 – Nov 5, 2026</div></td>
              <td>$30.00</td>
            </tr>
            <tr><td>Tax</td><td>$2.48</td></tr>
            <tr><td>Amount paid</td><td>$32.48</td></tr>
            <tr><td>Amount due</td><td>$0.00</td></tr>
          </table>
          <div>Bill to</div>
          <div>Alice Chen</div>
          <div>123 Market St, San Francisco</div>
          <div>alice@kestrel-user.dev</div>
        </div>
      </td>
    </tr>
  </table>
  <footer>Powered by Stripe · Download on the Apple App Store</footer>
</body>
</html>"#;
        let res = extract_real_html(html);
        assert_eq!(res.status, "matched");
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "32.48");
        let per = &res.candidates[res.adopt_period_idx.unwrap()];
        assert_eq!(per.value["period_start"], "2026-10-05");
        assert_eq!(per.value["period_end"], "2026-11-05");
        assert_eq!(res.hints.vendor.as_deref(), Some("Kestrel Metrics"));
        assert_eq!(res.hints.plan_name.as_deref(), Some("Pro Team Plan"));
        assert_eq!(res.hints.bill_date.as_deref(), Some("2026-10-05"));
        assert_eq!(res.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(
            res.hints.account_label.as_deref(),
            Some("alice@kestrel-user.dev")
        );
    }

    #[test]
    fn extracts_apple_receipt_uppercase_xhtml_and_unseen_kumodesk_vat_table() {
        let apple_html = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN"
  "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<HTML>
<HEAD><META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=utf-8"><TITLE>Your receipt from Apple.</TITLE></HEAD>
<BODY>
  <IMG SRC="cid:logo" ALT="Apple"><BR>
  <P>From: no_reply@email.apple.com</P>
  <P>Apple Account: me.cloud@icloud.com</P>
  <TABLE>
    <TR><TH>DATE</TH><TH>ORDER ID</TH><TH>DOCUMENT NO.</TH></TR>
    <TR><TD>Oct 24, 2026</TD><TD>MQT123456</TD><TD>198273645</TD></TR>
  </TABLE>
  <TABLE>
    <TR><TD>iCloud+ with 2TB of Storage (Monthly)<BR>Renews Nov 24, 2026</TD><TD>$9.99</TD></TR>
    <TR><TD>TOTAL</TD><TD>$9.99</TD></TR>
  </TABLE>
</BODY>
</HTML>"#;
        let res_apple = extract_real_html(apple_html);
        assert_eq!(res_apple.status, "matched");
        let amt = &res_apple.candidates[res_apple.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "USD");
        assert_eq!(amt.value["amount_text"], "9.99");
        assert_eq!(res_apple.hints.vendor.as_deref(), Some("Apple"));
        assert_eq!(
            res_apple.hints.account_label.as_deref(),
            Some("me.cloud@icloud.com")
        );
        assert_eq!(res_apple.hints.bill_date.as_deref(), Some("2026-10-24"));
        assert_eq!(res_apple.hints.billing_cycle.as_deref(), Some("monthly"));
        assert!(res_apple
            .hints
            .plan_name
            .as_deref()
            .unwrap_or("")
            .contains("iCloud+ with 2TB"));

        let kumodesk_html = r#"<html><body>
            <h2>Receipt #KD-99</h2>
            <p>From: KumoDesk B.V.</p>
            <p>Support: billing@kumodesk.io</p>
            <p>Customer email: ops@acme.dev</p>
            <table>
              <tr><th>Item</th><th>Period</th><th>Tax</th><th>Total</th></tr>
              <tr>
                <td>Team Workspace ($19.00/seat/month)</td>
                <td>2026-10-01 - 2026-11-01</td>
                <td>€3.80</td>
                <td>€23.80</td>
              </tr>
            </table>
            <p>Total VAT: €3.80</p>
            <p>Total: €23.80</p>
        </body></html>"#;
        let res_kd = extract_real_html(kumodesk_html);
        assert_eq!(res_kd.status, "matched");
        let amt_kd = &res_kd.candidates[res_kd.adopt_amount_idx.unwrap()];
        assert_eq!(amt_kd.value["currency"], "EUR");
        assert_eq!(amt_kd.value["amount_text"], "23.80");
        assert_eq!(res_kd.hints.vendor.as_deref(), Some("KumoDesk B.V."));
        assert_eq!(res_kd.hints.account_label.as_deref(), Some("ops@acme.dev"));
        assert_eq!(res_kd.hints.billing_cycle.as_deref(), Some("monthly"));
        assert!(res_kd
            .hints
            .plan_name
            .as_deref()
            .unwrap_or("")
            .contains("Team Workspace"));
    }

    #[test]
    fn extracts_steam_spaced_hkd_and_paypal_unseen_studio() {
        let steam_html = r#"<html><body>
            <h2>Thank you for your Steam purchase!</h2>
            <p>Receipt</p>
            <p>Date issued: 15 Oct, 2026</p>
            <p>Account name: steam_player_01</p>
            <table>
              <tr><th>Item</th><th>Price</th></tr>
              <tr><td>Hollow Expedition Deluxe</td><td>HK $150.00</td></tr>
              <tr><td>Subtotal</td><td>HK $150.00</td></tr>
              <tr><td>Total</td><td>HK $150.00</td></tr>
            </table>
        </body></html>"#;
        let res_steam = extract_real_html(steam_html);
        assert_eq!(res_steam.status, "matched");
        let amt_s = &res_steam.candidates[res_steam.adopt_amount_idx.unwrap()];
        assert_eq!(amt_s.value["currency"], "HKD");
        assert_eq!(amt_s.value["amount_text"], "150.00");
        assert_eq!(res_steam.hints.bill_date.as_deref(), Some("2026-10-15"));
        assert_eq!(
            res_steam.hints.account_label.as_deref(),
            Some("steam_player_01")
        );

        let paypal_html = r#"<html><body>
            <p>From: service@paypal.com</p>
            <h2>You sent a payment of $25.00 USD to Unseen Studio</h2>
            <p>Transaction date: Oct 18, 2026</p>
            <p>Account email: buyer@example.com</p>
        </body></html>"#;
        let res_pp = extract_real_html(paypal_html);
        assert_eq!(res_pp.status, "matched");
        let amt_pp = &res_pp.candidates[res_pp.adopt_amount_idx.unwrap()];
        assert_eq!(amt_pp.value["currency"], "USD");
        assert_eq!(amt_pp.value["amount_text"], "25.00");
        assert_eq!(res_pp.hints.bill_date.as_deref(), Some("2026-10-18"));
        assert_eq!(
            res_pp.hints.account_label.as_deref(),
            Some("buyer@example.com")
        );
    }

    #[test]
    fn extracts_pdf_semantic_edge_cases_and_unseen_chinese_efapiao() {
        // 1. Spaced CJK e-fapiao for unseen merchant 星澜算力科技有限公司
        let fapiao_pages = vec![(
            1usize,
            vec![
                "电 子 发 票 （ 普 通 发 票 ）".to_string(),
                "开 票 日 期 ： 2026年10月20日".to_string(),
                "购 买 方 信 息".to_string(),
                "名 称 ： 张三个人工作室".to_string(),
                "销 售 方 信 息".to_string(),
                "名 称 ： 星澜算力科技有限公司".to_string(),
                "项目名称 规格型号 单位 数量 单价 金额 税率 税额".to_string(),
                "*信息技术服务*GPU算力会员年卡 1 92.45 92.45 6% 5.55".to_string(),
                "合 计 ¥92.45 ¥5.55".to_string(),
                "价 税 合 计 （ 大 写 ） 玖拾捌元整 （ 小 写 ） ¥98.00".to_string(),
                "活动说明：实付满¥200.00赠券".to_string(),
                "腾讯云账号：dev_star_01".to_string(),
            ],
        )];
        let res_fp = extract_real_pdf_from_pages(fapiao_pages);
        assert_eq!(res_fp.status, "matched");
        let amt_fp = &res_fp.candidates[res_fp.adopt_amount_idx.unwrap()];
        assert_eq!(amt_fp.value["currency"], "CNY");
        assert_eq!(amt_fp.value["amount_text"], "98.00");
        assert_eq!(res_fp.hints.vendor.as_deref(), Some("星澜算力科技有限公司"));
        assert_eq!(
            res_fp.hints.plan_name.as_deref(),
            Some("*信息技术服务*GPU算力会员年卡")
        );
        assert_eq!(res_fp.hints.bill_date.as_deref(), Some("2026-10-20"));
        assert_eq!(res_fp.hints.billing_cycle.as_deref(), Some("yearly"));
        assert_eq!(res_fp.hints.account_label.as_deref(), Some("dev_star_01"));

        // 2. Stripe/OpenAI-style PDF with inline `$20.00 paid on October 5, 2026`
        let stripe_pdf_pages = vec![(
            1usize,
            vec![
                "Receipt".to_string(),
                "From: Kestrel Cloud Inc.".to_string(),
                "$20.00 paid on October 5, 2026".to_string(),
                "Description Qty Unit price Amount".to_string(),
                "Pro Compute Plan 1 $20.00 $20.00".to_string(),
                "Oct 5, 2026 - Nov 5, 2026".to_string(),
                "Amount due $0.00".to_string(),
            ],
        )];
        let res_sp = extract_real_pdf_from_pages(stripe_pdf_pages);
        assert_eq!(res_sp.status, "matched");
        let amt_sp = &res_sp.candidates[res_sp.adopt_amount_idx.unwrap()];
        assert_eq!(amt_sp.value["currency"], "USD");
        assert_eq!(amt_sp.value["amount_text"], "20.00");
        assert_eq!(res_sp.hints.bill_date.as_deref(), Some("2026-10-05"));
        assert_eq!(res_sp.hints.vendor.as_deref(), Some("Kestrel Cloud Inc."));
        assert_eq!(res_sp.hints.billing_cycle.as_deref(), Some("monthly"));

        // 3. Multi-service AWS invoice with `Total for ...` subtotals must NOT conflict
        let aws_pages = vec![(
            1usize,
            vec![
                "Payment Confirmation".to_string(),
                "Total for Amazon EC2: $12.00".to_string(),
                "Total for Amazon S3: $3.00".to_string(),
                "Invoice Total: $15.00".to_string(),
            ],
        )];
        let res_aws = extract_real_pdf_from_pages(aws_pages);
        assert_eq!(res_aws.status, "matched");
        let amt_aws = &res_aws.candidates[res_aws.adopt_amount_idx.unwrap()];
        assert_eq!(amt_aws.value["amount_text"], "15.00");

        // 4. Pipe-joined multi-column tables emitted by `pdf_parse.rs` (e-fapiao + SaaS)
        let pipe_fapiao = vec![(
            1usize,
            vec![
                "电子发票（普通发票）".to_string(),
                "销售方名称：星澜算力科技有限公司".to_string(),
                "项目名称 | 数量 | 单价 | 金额".to_string(),
                "*信息技术服务*星澜云年卡 | 1 | 92.45 | 92.45".to_string(),
                "价税合计（小写）¥98.00".to_string(),
            ],
        )];
        let res_pf = extract_real_pdf_from_pages(pipe_fapiao);
        assert_eq!(res_pf.status, "matched");
        assert_eq!(
            res_pf.hints.plan_name.as_deref(),
            Some("*信息技术服务*星澜云年卡")
        );

        let pipe_saas = vec![(
            1usize,
            vec![
                "Receipt".to_string(),
                "From: Kestrel Cloud".to_string(),
                "Description | Qty | Unit price | Amount".to_string(),
                "Compute Pro Plan | 1 | $20.00 | $20.00".to_string(),
                "Amount paid: $20.00".to_string(),
            ],
        )];
        let res_ps = extract_real_pdf_from_pages(pipe_saas);
        assert_eq!(res_ps.status, "matched");
        assert_eq!(res_ps.hints.plan_name.as_deref(), Some("Compute Pro Plan"));

        // 5. Unlabeled top-left sender block before `Bill to` on unseen Stripe-style PDF (#33)
        let unlabeled_sender = vec![(
            1usize,
            vec![
                "Payment Receipt".to_string(),
                "Receipt number: 2841-9912".to_string(),
                "Date paid: October 5, 2026".to_string(),
                "Driftwood Audio Labs".to_string(),
                "Portland, OR 97205".to_string(),
                "United States".to_string(),
                "Bill to".to_string(),
                "producer@driftwood-user.example".to_string(),
                "$24.00 paid on October 5, 2026".to_string(),
            ],
        )];
        let res_us = extract_real_pdf_from_pages(unlabeled_sender);
        assert_eq!(res_us.status, "matched");
        assert_eq!(res_us.hints.vendor.as_deref(), Some("Driftwood Audio Labs"));
        assert_eq!(
            res_us.hints.account_label.as_deref(),
            Some("producer@driftwood-user.example")
        );

        // 6. Chinese `<title>` receipt signal + mixed-case `Apple 账户` account label (#33)
        let apple_zh_title = r#"<html>
<head><title>来自 Apple 的收据</title></head>
<body>
  <p>Apple 账户：lin.studio@icloud.com</p>
  <p>日期：2026年10月24日</p>
  <table>
    <tr><td>iCloud+ 2TB 存储空间（每月）</td><td>¥68.00</td></tr>
    <tr><td>合计</td><td>¥68.00</td></tr>
  </table>
</body>
</html>"#;
        let res_az = extract_real_html(apple_zh_title);
        assert_eq!(res_az.status, "matched");
        let amt_az = &res_az.candidates[res_az.adopt_amount_idx.unwrap()];
        assert_eq!(amt_az.value["currency"], "CNY");
        assert_eq!(amt_az.value["amount_text"], "68.00");
        assert_eq!(
            res_az.hints.account_label.as_deref(),
            Some("lin.studio@icloud.com")
        );
    }

    #[test]
    fn extracts_eml_mhtml_gmail_ctrls_qq_iframe_shell_and_plain_text() {
        // 1. RFC 5322 .eml with RFC 2047 headers & quoted-printable soft break inside price
        let eml = concat!(
            "From: =?UTF-8?B?S2VzdHJlbCBDbG91ZA==?= <billing@kestrelcloud.dev>\r\n",
            "To: Alice <alice@example.com>\r\n",
            "Subject: =?UTF-8?B?WW91ciByZWNlaXB0IGZyb20gS2VzdHJlbCBDbG91ZA==?=\r\n",
            "Date: Mon, 05 Oct 2026 10:00:00 +0800\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"b1\"\r\n",
            "\r\n",
            "--b1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "<html><body><table><tr><th>Plan</th><td>Starter Monthly</td></tr>",
            "<tr><th>Amount paid</th><td>$19.=\r\n99/mo</td></tr></table></body></html>\r\n",
            "--b1--\r\n"
        );
        let res_eml = extract_real_email_bytes(eml.as_bytes());
        assert_eq!(res_eml.status, "matched");
        let amt_eml = &res_eml.candidates[res_eml.adopt_amount_idx.unwrap()];
        assert_eq!(amt_eml.value["currency"], "USD");
        assert_eq!(amt_eml.value["amount_text"], "19.99");
        assert_eq!(res_eml.hints.vendor.as_deref(), Some("Kestrel Cloud"));
        assert_eq!(
            res_eml.hints.account_label.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(res_eml.hints.bill_date.as_deref(), Some("2026-10-05"));
        assert_eq!(res_eml.hints.billing_cycle.as_deref(), Some("monthly"));

        // 2. .eml whose body only announces a PDF attachment sets `email_has_pdf_attachment`
        let eml_pdf_only = concat!(
            "From: Billing <billing@example.com>\r\n",
            "Subject: Your monthly invoice is attached\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"m1\"\r\n",
            "\r\n",
            "--m1\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n\r\n",
            "Please find your PDF invoice attached.\r\n",
            "--m1\r\n",
            "Content-Type: application/pdf; name=\"inv.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "JVBERi0xLjQ=\r\n",
            "--m1--\r\n"
        );
        let res_pdf_only = extract_real_email_bytes(eml_pdf_only.as_bytes());
        assert_eq!(res_pdf_only.status, "no_match");
        assert_eq!(res_pdf_only.reason, Some("email_has_pdf_attachment"));

        // 3. .eml image-only HTML part falls back cleanly to text/plain alternative
        let eml_plain_fallback = concat!(
            "From: Horizon Labs <receipts@horizonlabs.dev>\r\n",
            "Subject: Receipt from Horizon Labs\r\n",
            "Date: Tue, 06 Oct 2026 08:00:00 +0000\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"alt1\"\r\n",
            "\r\n",
            "--alt1\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n\r\n",
            "Horizon Labs Receipt\r\nAmount paid: $14.00\r\n",
            "--alt1\r\n",
            "Content-Type: text/html; charset=utf-8\r\n\r\n",
            "<html><body><img src=\"cid:receipt_img\"><p>View in browser</p></body></html>\r\n",
            "--alt1--\r\n"
        );
        let res_fb = extract_real_email_bytes(eml_plain_fallback.as_bytes());
        assert_eq!(res_fb.status, "matched");
        let amt_fb = &res_fb.candidates[res_fb.adopt_amount_idx.unwrap()];
        assert_eq!(amt_fb.value["amount_text"], "14.00");

        // 4. .mhtml QQ Mail shell + embedded iframe receipt part
        let mhtml = concat!(
            "From: <Saved by Blink>\r\n",
            "Subject: QQ Mail Receipt\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/related; type=\"text/html\"; boundary=\"mht-b\"\r\n",
            "\r\n",
            "--mht-b\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Location: https://mail.qq.com/cgi-bin/frame_html\r\n\r\n",
            "<html><body><nav>收件箱 群邮件</nav><iframe src=\"cid:mailbody\"></iframe></body></html>\r\n",
            "--mht-b\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "Content-Location: cid:mailbody\r\n\r\n",
            "<html><body><h2>收据</h2><p>收款方：星海云服务</p><p>付款日期：2026-10-12</p><p>实付金额：¥49.00/月</p></body></html>\r\n",
            "--mht-b--\r\n"
        );
        let res_mht = extract_real_email_bytes(mhtml.as_bytes());
        assert_eq!(res_mht.status, "matched");
        let amt_mht = &res_mht.candidates[res_mht.adopt_amount_idx.unwrap()];
        assert_eq!(amt_mht.value["currency"], "CNY");
        assert_eq!(amt_mht.value["amount_text"], "49.00");
        assert_eq!(res_mht.hints.vendor.as_deref(), Some("星海云服务"));
        assert_eq!(res_mht.hints.bill_date.as_deref(), Some("2026-10-12"));

        // 5. Gmail Ctrl+S with `<script>` containing `<`, `<nav>` sidebar chrome, and `.a3s` body
        let gmail_html = r#"<!doctype html>
<html>
<head>
  <title>Receipt from Aurora Note - alice@gmail.com - Gmail</title>
  <script>for (var i = 0; i < 10; i++) { if (i < 5) console.log("$999.00"); }</script>
</head>
<body>
  <nav>Inbox (24) · Starred · Sent · Amount paid: $888.00</nav>
  <div class="a3s">
    <h2>Receipt from Aurora Note</h2>
    <p>Date paid: Oct 12, 2026</p>
    <p>Plan: Aurora Pro (Monthly)</p>
    <p>Amount paid: $12.00</p>
  </div>
</body>
</html>"#;
        let res_gm = extract_real_html(gmail_html);
        assert_eq!(res_gm.status, "matched");
        let amt_gm = &res_gm.candidates[res_gm.adopt_amount_idx.unwrap()];
        assert_eq!(amt_gm.value["amount_text"], "12.00");
        assert_eq!(res_gm.hints.vendor.as_deref(), Some("Aurora Note"));
        assert_eq!(res_gm.hints.bill_date.as_deref(), Some("2026-10-12"));

        // 6. QQ Mail Ctrl+S iframe-only shell reports `webmail_shell_iframe_only`
        let qq_shell = r#"<html><body><nav>QQ邮箱 收件箱</nav><iframe id="mainFrame" src="https://mail.qq.com/cgi-bin/readmail?mailid=ZL123"></iframe></body></html>"#;
        let res_qq = extract_real_html(qq_shell);
        assert_eq!(res_qq.status, "no_match");
        assert_eq!(res_qq.reason, Some("webmail_shell_iframe_only"));
        assert!(res_qq.adopt_amount_idx.is_none());

        // 7. Plain-text `.txt` receipt (UTF-8 and GB18030)
        let txt_zh = "电子收据\n商家名称：极光文档\n付款日期：2026-10-21\n实付金额：¥36.00/月\n";
        let (gbk_txt, _, _) = encoding_rs::GB18030.encode(txt_zh);
        let res_txt = extract_real_text_bytes(&gbk_txt);
        assert_eq!(res_txt.status, "matched");
        let amt_txt = &res_txt.candidates[res_txt.adopt_amount_idx.unwrap()];
        assert_eq!(amt_txt.value["currency"], "CNY");
        assert_eq!(amt_txt.value["amount_text"], "36.00");
        assert_eq!(res_txt.hints.vendor.as_deref(), Some("极光文档"));
        assert_eq!(res_txt.hints.bill_date.as_deref(), Some("2026-10-21"));
    }

    #[test]
    fn enforces_epistemic_honesty_on_unpaid_upcoming_failed_refund_masked_and_promo() {
        // 1. Unpaid invoice with `Amount paid: $0.00` + non-zero `Amount due: $20.00`
        let unpaid = r#"<html><body>
            <h2>Invoice #INV-99</h2>
            <p>Amount due: $20.00</p>
            <p>Amount paid: $0.00</p>
        </body></html>"#;
        assert!(extract_real_html(unpaid).adopt_amount_idx.is_none());

        // 2. Upcoming renewal reminder with future-tense receipt note
        let upcoming = r#"<html><body>
            <p>Your Kestrel Cloud subscription will renew on Nov 15, 2026 for $19.99.</p>
            <p>Total: $19.99</p>
            <p>You will receive a receipt after payment.</p>
        </body></html>"#;
        assert!(extract_real_html(upcoming).adopt_amount_idx.is_none());

        // 3. Failed payment (EN & ZH)
        let failed_en = r#"<html><body>
            <h2>Receipt notice</h2>
            <p>Your subscription could not be renewed because your card was declined.</p>
            <p>Amount due: $19.99</p>
            <p>Total: $19.99</p>
        </body></html>"#;
        assert!(extract_real_html(failed_en).adopt_amount_idx.is_none());
        let failed_zh = r#"<html><body>
            <p>扣款失败，您的会员续费未成功。</p>
            <p>总计：¥68.00</p>
        </body></html>"#;
        assert!(extract_real_html(failed_zh).adopt_amount_idx.is_none());

        // 4. Refund (EN & ZH)
        let refund_en = r#"<html><body>
            <p>Your order has been refunded to your Visa card.</p>
            <p>Total: $20.00</p>
        </body></html>"#;
        assert!(extract_real_html(refund_en).adopt_amount_idx.is_none());
        let refund_zh = r#"<html><body>
            <p>您的订单已原路退回。</p>
            <p>实付金额：¥98.00</p>
        </body></html>"#;
        assert!(extract_real_html(refund_zh).adopt_amount_idx.is_none());

        // 5. Masked email must NOT be adopted as account_label
        let masked = r#"<html><body>
            <h2>收据</h2>
            <p>您的账号：a***@gmail.com</p>
            <p>实付金额：¥28.00</p>
        </body></html>"#;
        let res_masked = extract_real_html(masked);
        assert_eq!(res_masked.status, "matched");
        assert!(res_masked.hints.account_label.is_none());

        // 6. Promo & warranty traps must NOT override monthly cycle
        let promo_cycle = r#"<html><body>
            <h2>Receipt from PulseBox</h2>
            <p>Plan: PulseBox Basic ($9.00/mo)</p>
            <p>Amount paid: $9.00</p>
            <p>Switch to annual billing and save 20%.</p>
            <p>Includes a one-year warranty on hardware adapters.</p>
        </body></html>"#;
        let res_pc = extract_real_html(promo_cycle);
        assert_eq!(res_pc.status, "matched");
        assert_eq!(res_pc.hints.billing_cycle.as_deref(), Some("monthly"));

        // 7. Ambiguous slash dates remain None; unambiguous DD/MM/YYYY and MM/DD/YYYY parse cleanly
        assert_eq!(parse_date_token("10/01/2026"), None);
        assert_eq!(parse_date_token("25/10/2026"), Some("2026-10-25".into()));
        assert_eq!(parse_date_token("10/25/2026"), Some("2026-10-25".into()));
        assert_eq!(
            parse_date_token("Thu, 15 Oct 2026 10:23:14 GMT"),
            Some("2026-10-15".into())
        );
    }

    #[test]
    fn extracts_apple_subscription_confirmed_try_promo_and_google_play_zh_jpy_promo() {
        // 1. Apple "Your Subscription is Confirmed" (Thunderbird HTML export, Turkish Lira, 3-month promo)
        let apple_confirmed_html = r#"<!DOCTYPE html>
<html>
<head><title>Your Subscription is Confirmed</title></head>
<body>
<table class="moz-header-part1 moz-main-header"><tr><td><b>Subject: </b>Your Subscription is Confirmed</td></tr><tr><td><b>From: </b>Apple &lt;no_reply@email.apple.com&gt;</td></tr><tr><td><b>Date: </b>11/25/2026, 2:38 PM</td></tr></table>
<table class="moz-header-part2 moz-main-header"><tr><td><b>To: </b>user@example.com</td></tr></table><br>
<div class="aapl-desktop-div">
<table class="aapl-desktop-tbl">
  <tr>
    <td><img alt="Apple" src="cid:logo"></td>
    <td>Subscription Confirmed</td>
  </tr>
  <tr>
    <td colspan="2">
      <table id="content-tbl">
        <tr><td>
          <table class="content-lockup"><tr>
            <td><img alt="Google AI Pro (5 TB)" src="cid:art"></td>
            <td><table>
              <tr><td><span>Google One</span></td></tr>
              <tr><td><span>Google AI Pro (5 TB) (1&nbsp;month)</span></td></tr>
              <tr><td><span>₺2,049.99/month</span></td></tr>
            </table></td>
          </tr></table>
        </td></tr>
        <tr><td>Dear Alex,</td></tr>
        <tr><td>This email confirms your subscription purchase:</td></tr>
        <tr><td>
          <table>
            <tr><td><b>App</b></td><td width="10"></td><td>Google One</td></tr>
            <tr><td><b>Subscription</b></td><td width="10"></td><td>Google AI Pro (5 TB)</td></tr>
            <tr><td><b>Content Provider</b></td><td width="10"></td><td>Google LLC</td></tr>
            <tr><td><b>Date of Purchase
</b></td><td width="10"></td><td>25 November 2026</td></tr>
            <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺2,049.99/month</td></tr>
            <tr><td><b>Details</b></td><td width="10"></td><td>
              <table>
                <tr><td>Google AI Pro (5 TB)</td></tr>
                <tr><td>₺2,049.99/month</td></tr>
                <tr><td>You will be charged ₺699.99/month for 3&nbsp;months, then ₺2,049.99/month.</td></tr>
              </table>
            </td></tr>
          </table>
        </td></tr>
        <tr><td>Your subscription continues for ₺2,049.99/month starting 25 February 2027 until cancelled. You can cancel at any time.</td></tr>
        <tr><td>Sincerely,<br>Apple</td></tr>
      </table>
    </td>
  </tr>
  <tr><td colspan="2">Copyright © 2026 Apple Distribution International Ltd.</td></tr>
</table>
</div>
</body></html>"#;
        let res_apple = extract_real_html(apple_confirmed_html);

        // 2. Chinese Google Play order receipt billed in JPY (`￥` + `GMT+9` + 3-month promo)
        let gplay_zh_jpy_html = r#"<!DOCTYPE html>
<html>
<head><title>您的Google Play订单收据(2026年10月1日)</title></head>
<body>
<table class="moz-header-part1 moz-main-header"><tr><td><b>Subject: </b>您的Google Play订单收据(2026年10月1日)</td></tr><tr><td><b>From: </b>Google Play &lt;googleplay-noreply@google.com&gt;</td></tr><tr><td><b>Date: </b>10/1/2026, 5:26 PM</td></tr></table>
<table class="moz-header-part2 moz-main-header"><tr><td><b>To: </b>buyer@example.com</td></tr></table><br>
<div style="color: #333333;">
<div>非常感谢！</div>
<div>
您在 Google Play 上向Google Digital Inc.购买了订阅。如果您未取消订阅，我们会<b>自动向您收取 3 个月的费用，价格为 ￥18,200/月，之后自 2027年1月1日起，价格为 ￥36,400/月</b>。您可以随时取消订阅。
</div>
<div>
<b>
订单号： </b> SOP.3312-4456-7789-12345<br>
<b>
订购时间： </b> 2026年10月1日 GMT+9 18:26:30
<br><b>
您的账号：</b> buyer@example.com
</div>
<table role="presentation"><tbody><tr><td>商品 </td><td>价格 </td></tr></tbody></table>
<table role="presentation">
<tr>
<tr>
<td><span><span dir="ltr">Google AI Ultra (30 TB) (Google One)</span>（开发者：Google LLC）</span></td>
<td><span itemprop="price"><span>￥18,200/月</span></span></td>
</tr>
<tr><td>自动续订的订阅 </td><td></td></tr>
</tr>
</table>
<table role="presentation">
<tr><td colspan="2"><span dir="left">总计</span>: <span>
￥18,200/月 </span></td></tr>
<tr><td colspan="2">（内含 ￥1,655 的增值税）</td></tr>
</table>
<table role="presentation">
<tr><td>付款方式： </td><td><table role="presentation"><tbody><tr><td>Mastercard-4321</td></tr></tbody></table></td></tr>
</table>
<div>© 2026 Google | 保留所有权利。</div>
</div>
</body></html>"#;
        let res_gplay = extract_real_html(gplay_zh_jpy_html);

        assert_eq!(res_apple.status, "matched", "apple failed: {res_apple:?}");
        let a_amt = &res_apple.candidates[res_apple.adopt_amount_idx.unwrap()];
        assert_eq!(a_amt.value["currency"], "TRY");
        assert_eq!(a_amt.value["amount_text"], "699.99");
        assert_eq!(res_apple.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_apple.hints.plan_name.as_deref(),
            Some("Google AI Pro (5 TB)")
        );
        assert_eq!(res_apple.hints.bill_date.as_deref(), Some("2026-11-25"));
        assert_eq!(res_apple.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(
            res_apple.hints.account_label.as_deref(),
            Some("user@example.com")
        );
        assert_eq!(
            res_apple.hints.promo_schedule,
            Some(ExtractedPromoSchedule {
                intro_kind: "promo".into(),
                intro_currency: "TRY".into(),
                intro_amount_text: "699.99".into(),
                intro_cycles: Some(3),
                regular_currency: "TRY".into(),
                regular_amount_text: "2049.99".into(),
                step_up_date: Some("2027-02-25".into()),
            })
        );

        assert_eq!(res_gplay.status, "matched", "gplay failed: {res_gplay:?}");
        let g_amt = &res_gplay.candidates[res_gplay.adopt_amount_idx.unwrap()];
        assert_eq!(g_amt.value["currency"], "JPY");
        assert_eq!(g_amt.value["amount_text"], "18200.00");
        assert_eq!(res_gplay.hints.bill_date.as_deref(), Some("2026-10-01"));
        assert_eq!(res_gplay.hints.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(
            res_gplay.hints.account_label.as_deref(),
            Some("buyer@example.com")
        );
        assert!(
            res_gplay
                .hints
                .plan_name
                .as_deref()
                .unwrap_or("")
                .contains("Google AI Ultra (30 TB)"),
            "gplay plan_name={:?}",
            res_gplay.hints.plan_name
        );
        assert_eq!(res_gplay.hints.vendor.as_deref(), Some("Google One"));
        assert_eq!(
            res_gplay.hints.promo_schedule,
            Some(ExtractedPromoSchedule {
                intro_kind: "promo".into(),
                intro_currency: "JPY".into(),
                intro_amount_text: "18200.00".into(),
                intro_cycles: Some(3),
                regular_currency: "JPY".into(),
                regular_amount_text: "36400.00".into(),
                step_up_date: Some("2027-01-01".into()),
            })
        );

        // 3. Apple "Subscription Confirmed" WITHOUT promo -> falls back cleanly to Renewal Price, NO promo schedule
        let apple_regular_html = r#"<html><head><title>Your Subscription is Confirmed</title></head><body>
            <p>This email confirms your subscription purchase:</p>
            <table>
              <tr><td><b>App</b></td><td width="10"></td><td>Notion</td></tr>
              <tr><td><b>Subscription</b></td><td width="10"></td><td>Plus Plan</td></tr>
              <tr><td><b>Date of Purchase</b></td><td width="10"></td><td>10 October 2026</td></tr>
              <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺349.99/month</td></tr>
            </table>
        </body></html>"#;
        let res_reg = extract_real_html(apple_regular_html);
        assert_eq!(res_reg.status, "matched");
        let reg_amt = &res_reg.candidates[res_reg.adopt_amount_idx.unwrap()];
        assert_eq!(reg_amt.value["currency"], "TRY");
        assert_eq!(reg_amt.value["amount_text"], "349.99");
        assert_eq!(res_reg.hints.vendor.as_deref(), Some("Notion"));
        assert_eq!(res_reg.hints.promo_schedule, None);

        // 4. Apple "Subscription Confirmed" with FREE TRIAL must NOT adopt future Renewal Price as paid
        let apple_trial_html = r#"<html><head><title>Your Subscription is Confirmed</title></head><body>
            <p>This email confirms your subscription purchase:</p>
            <p>Enjoy a 7-day free trial. You won't be charged until 17 October 2026.</p>
            <table>
              <tr><td><b>Renewal Price</b></td><td width="10"></td><td>₺349.99/month</td></tr>
            </table>
        </body></html>"#;
        let res_trial = extract_real_html(apple_trial_html);
        assert!(
            res_trial.adopt_amount_idx.is_none(),
            "free trial must not adopt future renewal price: {res_trial:?}"
        );
        assert_eq!(res_trial.hints.promo_schedule, None);

        // 5. General Chinese promo without explicit date (`前 3 个月 ¥15/月，之后 ¥45/月`)
        let zh_promo_html = r#"<html><body>
            <h2>扣款成功通知</h2>
            <p>商户名称：云盘会员</p>
            <p>套餐：超级会员连续包月</p>
            <p>支付时间：2026-08-10</p>
            <p>实付金额：¥15.00</p>
            <p>活动说明：前 3 个月 ¥15.00/月，之后恢复 ¥45.00/月 自动续费。</p>
        </body></html>"#;
        let res_zh_promo = extract_real_html(zh_promo_html);
        assert_eq!(res_zh_promo.status, "matched");
        assert_eq!(
            res_zh_promo.hints.promo_schedule,
            Some(ExtractedPromoSchedule {
                intro_kind: "promo".into(),
                intro_currency: "CNY".into(),
                intro_amount_text: "15.00".into(),
                intro_cycles: Some(3),
                regular_currency: "CNY".into(),
                regular_amount_text: "45.00".into(),
                step_up_date: None,
            })
        );
    }
}
