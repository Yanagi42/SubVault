//! General, schema-driven statement parser shared by `.csv` and `.xlsx`
//! exports (Alipay, WeChat Pay, global bank/credit-card, PayPal, Stripe,
//! European `;`-delimited, and unseen/custom tabular statements).
//!
//! Design principles:
//! - Structural detection (delimiter scoring, scored column mapping, paired
//!   debit/credit columns, dataset-level sign convention inference, column-wide
//!   date disambiguation) instead of per-vendor hardcoding.
//! - Epistemic honesty: never guesses ambiguous `MM/DD` vs `DD/MM` dates,
//!   never fabricates a currency when absent, never adopts refunds/closed/neutral
//!   rows or unverified generic single-row CSVs.

use serde_json::{json, Map};

use crate::real_extract::{
    find_money_in_str, normalize_amount_text, normalize_currency, ExtractedHints, RealCandidate,
};

pub const REAL_CSV_RULES_VERSION: &str = "real-csv-bilingual-2";
pub const MAX_CSV_CANDIDATES: usize = 5_000;
const MAX_CSV_RECORDS: usize = 50_000;
const MAX_CSV_FIELDS_PER_ROW: usize = 128;
const MAX_CSV_FIELD_BYTES: usize = 65_536;

#[derive(Clone, Debug)]
pub struct StatementTransaction {
    pub row_number: usize,
    pub date: String,
    pub merchant: String,
    pub description: String,
    pub category: Option<String>,
    pub currency: String,
    pub amount_text: String,
    /// `"expense" | "income" | "refund" | "neutral" | "closed" | "unknown"`
    pub direction: String,
    pub account_hint: Option<String>,
    pub payment_method: Option<String>,
    pub status: Option<String>,
    pub raw_line: String,
}

#[derive(Clone, Debug)]
pub struct StatementExtraction {
    pub status: &'static str, // "matched" | "statement" | "no_match"
    pub reason: Option<&'static str>,
    pub encoding: &'static str,
    pub provider: String, // "alipay" | "wechat" | "generic"
    pub delimiter: char,
    pub sign_convention: &'static str,
    pub total_rows: usize,
    pub truncated: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub transactions: Vec<StatementTransaction>,
    pub candidates: Vec<RealCandidate>,
    pub adopt_amount_idx: Option<usize>,
    pub hints: ExtractedHints,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowHints {
    pub vendor: Option<String>,
    pub plan_name: Option<String>,
    pub billing_cycle: Option<String>,
    pub category: Option<String>,
}

pub fn decode_csv_bytes(raw: &[u8]) -> (String, &'static str) {
    if let Some(stripped) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(stripped) {
            return (s.to_string(), "utf-8-bom");
        }
    }
    if raw.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(raw);
        return (
            decoded.trim_start_matches('\u{feff}').to_string(),
            "utf-16le",
        );
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(raw);
        return (
            decoded.trim_start_matches('\u{feff}').to_string(),
            "utf-16be",
        );
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return (s.to_string(), "utf-8");
    }
    let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
    (decoded.into_owned(), "gb18030")
}

pub fn parse_csv_statement(raw: &[u8]) -> StatementExtraction {
    let (text, encoding) = decode_csv_bytes(raw);
    let (body, explicit_sep) = strip_excel_sep_directive(&text);
    let delimiter = explicit_sep.unwrap_or_else(|| detect_csv_delimiter(body));
    let (records, hit_limit) = parse_delimited_records(body, delimiter, MAX_CSV_RECORDS);
    parse_statement_records(records, hit_limit, encoding, delimiter)
}

pub fn parse_xlsx_statement(raw: &[u8]) -> StatementExtraction {
    match super::xlsx::parse_xlsx_rows(raw) {
        Ok(rows) => parse_statement_rows(rows, "xlsx"),
        Err(reason) => StatementExtraction {
            status: "no_match",
            reason: Some(reason),
            encoding: "xlsx",
            provider: "generic".into(),
            delimiter: ',',
            sign_convention: "unspecified",
            total_rows: 0,
            truncated: false,
            transactions: Vec::new(),
            candidates: Vec::new(),
            adopt_amount_idx: None,
            hints: ExtractedHints::default(),
        },
    }
}

pub fn parse_statement_rows(rows: Vec<Vec<String>>, encoding: &'static str) -> StatementExtraction {
    let hit_limit = rows.len() >= MAX_CSV_RECORDS;
    let records: Vec<TableRecord> = rows
        .into_iter()
        .take(MAX_CSV_RECORDS)
        .enumerate()
        .map(|(idx, raw_fields)| {
            let fields: Vec<String> = raw_fields
                .into_iter()
                .take(MAX_CSV_FIELDS_PER_ROW)
                .map(|c| clean_cell(&c))
                .collect();
            let raw_line = fields.join(",");
            TableRecord {
                start_line: idx + 1,
                fields,
                raw_line,
            }
        })
        .collect();
    parse_statement_records(records, hit_limit, encoding, ',')
}

/// General reusable hint inference for single-row CSVs and `api_csv_promote`.
pub fn infer_csv_row_hints(
    merchant: &str,
    description: &str,
    category_col: Option<&str>,
) -> RowHints {
    let vendor = clean_non_placeholder(merchant);
    let plan_name = clean_non_placeholder(description);
    let combined = format!("{} {}", description.trim(), merchant.trim());
    let combined_low = combined.to_ascii_lowercase();
    let billing_cycle = infer_cycle_from_text(&combined_low, &combined).map(str::to_string);

    let explicit_cat = category_col
        .and_then(clean_non_placeholder)
        .filter(|c| !is_generic_channel_label(c));
    let category = explicit_cat.or_else(|| infer_general_category(&combined_low, &combined));

    RowHints {
        vendor,
        plan_name,
        billing_cycle,
        category,
    }
}

fn clean_non_placeholder(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "/" | "-" | "--" | "—" | "n/a" | "none" | "null" | "无"
    ) {
        return None;
    }
    Some(trimmed.to_string())
}

fn is_generic_channel_label(cat: &str) -> bool {
    matches!(
        cat.trim(),
        "其他" | "其它" | "商户消费" | "扫二维码付款" | "转账" | "日用百货" | "未分类"
    )
}

fn infer_cycle_from_text(lower: &str, raw: &str) -> Option<&'static str> {
    if lower.contains("/year")
        || lower.contains("/yr")
        || lower.contains("per year")
        || lower.contains("annual")
        || lower.contains("yearly")
        || lower.contains("12 months")
        || lower.contains("1 year")
        || raw.contains("/年")
        || raw.contains("每年")
        || raw.contains("按年")
        || raw.contains("年付")
        || raw.contains("包年")
        || raw.contains("年卡")
        || raw.contains("年度会员")
        || raw.contains("连续包年")
    {
        return Some("yearly");
    }
    if lower.contains("/quarter")
        || lower.contains("quarterly")
        || lower.contains("3 months")
        || raw.contains("/季")
        || raw.contains("每季")
        || raw.contains("按季")
        || raw.contains("季付")
        || raw.contains("季卡")
        || raw.contains("季度")
        || raw.contains("连续包季")
    {
        return Some("quarterly");
    }
    if lower.contains("/month")
        || lower.contains("/mo")
        || lower.contains("per month")
        || lower.contains("monthly")
        || raw.contains("/月")
        || raw.contains("每月")
        || raw.contains("按月")
        || raw.contains("月付")
        || raw.contains("包月")
        || raw.contains("连续包月")
        || raw.contains("月卡")
        || raw.contains("月度会员")
    {
        return Some("monthly");
    }
    if lower.contains("/week")
        || lower.contains("/wk")
        || lower.contains("per week")
        || lower.contains("weekly")
        || raw.contains("/周")
        || raw.contains("每周")
        || raw.contains("按周")
        || raw.contains("周付")
        || raw.contains("周卡")
        || raw.contains("连续包周")
    {
        return Some("weekly");
    }
    if lower.contains("one-time")
        || lower.contains("perpetual")
        || lower.contains("lifetime")
        || raw.contains("一次性")
        || raw.contains("买断")
        || raw.contains("终身")
    {
        return Some("one_time");
    }
    None
}

fn infer_general_category(lower: &str, raw: &str) -> Option<String> {
    if lower.contains("cloud storage")
        || lower.contains("icloud")
        || lower.contains("google one")
        || lower.contains("onedrive")
        || lower.contains("dropbox")
        || raw.contains("云存储")
        || raw.contains("网盘")
        || raw.contains("云盘")
        || (raw.contains("存储") && (lower.contains("gb") || lower.contains("tb")))
    {
        return Some("云存储".into());
    }
    if lower.contains("chatgpt")
        || lower.contains("openai")
        || lower.contains("claude")
        || lower.contains("anthropic")
        || lower.contains("copilot")
        || lower.contains("grok")
        || lower.contains("llm")
        || contains_ascii_word(lower, "ai")
        || raw.contains("人工智能")
        || raw.contains("大模型")
        || raw.contains("算力")
    {
        return Some("AI 工具".into());
    }
    if lower.contains("cloud")
        || lower.contains("server")
        || lower.contains("hosting")
        || lower.contains("domain")
        || lower.contains("vps")
        || lower.contains("cdn")
        || raw.contains("云服务器")
        || raw.contains("云服务")
        || raw.contains("域名")
    {
        return Some("云服务".into());
    }
    if lower.contains("ide")
        || lower.contains("github")
        || lower.contains("jetbrains")
        || lower.contains("cursor")
        || lower.contains("developer")
        || lower.contains("devtools")
        || raw.contains("开发工具")
        || raw.contains("代码")
    {
        return Some("开发工具".into());
    }
    if lower.contains("office")
        || lower.contains("wps")
        || lower.contains("notion")
        || lower.contains("workspace")
        || lower.contains("docs")
        || raw.contains("办公")
        || raw.contains("效率")
        || raw.contains("笔记")
    {
        return Some("办公效率".into());
    }
    if lower.contains("password")
        || lower.contains("vpn")
        || lower.contains("security")
        || lower.contains("antivirus")
        || raw.contains("安全工具")
        || raw.contains("密码管理")
    {
        return Some("安全工具".into());
    }
    if lower.contains("music")
        || lower.contains("video")
        || lower.contains("stream")
        || lower.contains("netflix")
        || lower.contains("spotify")
        || lower.contains("youtube")
        || raw.contains("大会员")
        || raw.contains("视频")
        || raw.contains("音乐")
        || raw.contains("影音")
    {
        return Some("影音娱乐".into());
    }
    if raw.contains("宽带")
        || raw.contains("话费")
        || raw.contains("流量")
        || raw.contains("电信")
        || raw.contains("联通")
        || raw.contains("移动")
        || lower.contains("broadband")
        || lower.contains("telecom")
    {
        return Some("通讯缴费".into());
    }
    None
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

// --- Delimiter Detection & RFC 4180 Parsing ---

#[derive(Clone, Debug)]
struct TableRecord {
    start_line: usize,
    fields: Vec<String>,
    raw_line: String,
}

fn strip_excel_sep_directive(text: &str) -> (&str, Option<char>) {
    let first_line_end = text.find('\n').unwrap_or(text.len());
    let first = text[..first_line_end].trim();
    if first.len() == 5 && first[..4].eq_ignore_ascii_case("sep=") {
        let sep = first.as_bytes()[4] as char;
        if matches!(sep, ',' | ';' | '\t') {
            let rest = if first_line_end < text.len() {
                &text[first_line_end + 1..]
            } else {
                ""
            };
            return (rest, Some(sep));
        }
    }
    (text, None)
}

fn detect_csv_delimiter(text: &str) -> char {
    let mut best_delim = ',';
    let mut best_score: i64 = -1;

    for delim in [',', ';', '\t'] {
        let (sample, _) = parse_delimited_records(text, delim, 60);
        let mut header_score: i64 = 0;
        let mut header_cols: usize = 0;
        let mut header_idx: Option<usize> = None;

        for (idx, rec) in sample.iter().enumerate().take(50) {
            if rec.fields.len() >= 3 {
                let s = header_match_score(&rec.fields);
                if s > 0 {
                    header_score = s;
                    header_cols = rec.fields.len();
                    header_idx = Some(idx);
                    break;
                }
            }
        }

        let mut consistent_rows: i64 = 0;
        if let Some(h_idx) = header_idx {
            for rec in sample.iter().skip(h_idx + 1).take(10) {
                if rec.fields.len() == header_cols
                    || (rec.fields.len() + 1 == header_cols && header_cols >= 4)
                    || (rec.fields.len() == header_cols + 1 && header_cols >= 4)
                {
                    consistent_rows += 1;
                }
            }
        }

        let total_score = if header_score > 0 {
            10_000 + header_score * 100 + consistent_rows * 20
        } else {
            // Fallback: widest multi-column consistency
            sample
                .iter()
                .filter(|r| r.fields.len() >= 3)
                .take(20)
                .count() as i64
        };
        if total_score > best_score {
            best_score = total_score;
            best_delim = delim;
        }
    }

    best_delim
}

fn clean_cell(raw: &str) -> String {
    let mut s = raw.trim().trim_matches(['\u{feff}', '\u{00a0}']).trim();
    // Excel text formula wrapper: `="68.00"` or `="20250101"`
    if let Some(inner) = s.strip_prefix("=\"").and_then(|v| v.strip_suffix('"')) {
        return inner.replace("\"\"", "\"").trim().to_string();
    }
    // WeChat / Alipay / bank anti-scientific-notation prefix: `` `2025-01-01 ``, `` `¥68.00 ``, `'20250101`
    if let Some(rest) = s.strip_prefix('`').or_else(|| s.strip_prefix('\'')) {
        let rest_trimmed = rest.trim();
        if !rest_trimmed.is_empty() {
            s = rest_trimmed;
        }
    }
    s.to_string()
}

fn parse_delimited_records(
    text: &str,
    delimiter: char,
    max_records: usize,
) -> (Vec<TableRecord>, bool) {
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
        } else if ch == '"' && !field_quoted && (field.trim().is_empty() || field.trim() == "=") {
            has_data = true;
            field.clear();
            in_quotes = true;
            field_quoted = true;
            if raw_line.len() < MAX_CSV_FIELD_BYTES {
                raw_line.push('"');
            }
        } else if ch == delimiter {
            has_data = true;
            if fields.len() < MAX_CSV_FIELDS_PER_ROW {
                fields.push(clean_cell(&field));
            }
            field.clear();
            field_quoted = false;
            if raw_line.len() < MAX_CSV_FIELD_BYTES {
                raw_line.push(delimiter);
            }
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            cur_line += 1;
            if has_data {
                if fields.len() < MAX_CSV_FIELDS_PER_ROW {
                    fields.push(clean_cell(&field));
                }
                if records.len() < max_records {
                    records.push(TableRecord {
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
            fields.push(clean_cell(&field));
        }
        if records.len() < max_records {
            records.push(TableRecord {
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

// --- Core Statement Parsing Pipeline ---

struct RawParsedRow {
    row_number: usize,
    date_raw: String,
    merchant: String,
    description: String,
    category: Option<String>,
    currency: String,
    amount_text: String,
    is_negative: bool,
    has_explicit_currency: bool,
    explicit_direction: Option<&'static str>,
    from_debit_credit_pair: Option<&'static str>, // Some("expense") or Some("income")
    dir_raw: String,
    account_hint: Option<String>,
    payment_method: Option<String>,
    status: Option<String>,
    raw_line: String,
}

fn parse_statement_records(
    records: Vec<TableRecord>,
    hit_record_limit: bool,
    encoding: &'static str,
    delimiter: char,
) -> StatementExtraction {
    let mut provider = "generic".to_string();
    let mut saw_export_info = false;
    let mut preamble_account: Option<String> = None;

    for rec in records.iter().take(50) {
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
        if t.contains("导出信息") || t.contains("电子客户回单") {
            saw_export_info = true;
        }
        if preamble_account.is_none() {
            preamble_account = extract_preamble_account(rec);
        }
    }

    // Locate header row in first 50 records
    let mut header_idx: Option<usize> = None;
    let mut headers: Vec<String> = Vec::new();
    for (idx, rec) in records.iter().enumerate().take(50) {
        if rec.fields.len() >= 3 && header_match_score(&rec.fields) > 0 {
            header_idx = Some(idx);
            headers = rec.fields.clone();
            break;
        }
    }

    let Some(h_idx) = header_idx else {
        return StatementExtraction {
            status: "no_match",
            reason: Some("csv_header_not_found"),
            encoding,
            provider,
            delimiter,
            sign_convention: "unspecified",
            total_rows: 0,
            truncated: hit_record_limit,
            transactions: Vec::new(),
            candidates: Vec::new(),
            adopt_amount_idx: None,
            hints: ExtractedHints::default(),
        };
    };

    if provider == "generic" {
        if (saw_export_info
            && headers.iter().any(|h| {
                h.contains("交易分类") || h.contains("收/付款方式") || h.contains("商家订单号")
            }))
            || (headers.iter().any(|h| h.contains("交易对方"))
                && headers.iter().any(|h| h.contains("商品说明"))
                && headers.iter().any(|h| h.contains("收/付款方式")))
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
    let has_debit_credit = col_map.debit.is_some() && col_map.credit.is_some();
    if col_map.amount.is_none() && !has_debit_credit {
        return StatementExtraction {
            status: "no_match",
            reason: Some("csv_amount_column_missing"),
            encoding,
            provider,
            delimiter,
            sign_convention: "unspecified",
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

    let mut raw_rows: Vec<RawParsedRow> = Vec::new();
    let mut total_rows = 0usize;
    let mut truncated = hit_record_limit;

    for rec in records.iter().skip(h_idx + 1) {
        let trimmed = rec.raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("---")
            || trimmed.starts_with("共")
            || trimmed.starts_with("导出时间")
            || trimmed.starts_with("特别提示")
            || trimmed.starts_with("注：")
            || trimmed.starts_with("注:")
        {
            continue;
        }
        let cols = &rec.fields;
        if cols.len() < 2 {
            continue;
        }

        let date_raw = col_map
            .date
            .and_then(|i| cols.get(i))
            .map(|s| s.trim())
            .unwrap_or("");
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

        if is_trailing_summary_row(date_raw, &merchant, &description, cols) {
            continue;
        }

        let explicit_currency = col_map
            .currency
            .and_then(|i| cols.get(i))
            .and_then(|c| normalize_currency(c));

        let (parsed_amt, pair_dir) = if has_debit_credit {
            let d_idx = col_map.debit.unwrap();
            let c_idx = col_map.credit.unwrap();
            let d_parsed = cols.get(d_idx).and_then(|raw| {
                parse_csv_amount(
                    raw,
                    explicit_currency,
                    col_map.debit_currency,
                    provider_default_cur,
                )
            });
            let c_parsed = cols.get(c_idx).and_then(|raw| {
                parse_csv_amount(
                    raw,
                    explicit_currency,
                    col_map.credit_currency,
                    provider_default_cur,
                )
            });
            match (d_parsed, c_parsed) {
                (Some(d), _) if d.amount_text != "0.00" => (d, Some("expense")),
                (_, Some(c)) if c.amount_text != "0.00" => (c, Some("income")),
                (Some(d), None) => (d, Some("expense")),
                (None, Some(c)) => (c, Some("income")),
                _ => continue,
            }
        } else {
            let Some(amt_idx) = col_map.amount else {
                continue;
            };
            let Some(raw_amt) = cols.get(amt_idx) else {
                continue;
            };
            let Some(p) = parse_csv_amount(
                raw_amt,
                explicit_currency,
                col_map.amount_currency,
                provider_default_cur,
            ) else {
                continue;
            };
            (p, None)
        };

        let status = col_map
            .status
            .and_then(|i| cols.get(i))
            .and_then(|s| clean_non_placeholder(s));
        let payment_method = col_map
            .payment_method
            .and_then(|i| cols.get(i))
            .and_then(|s| clean_non_placeholder(s));
        let category = col_map
            .category
            .and_then(|i| cols.get(i))
            .and_then(|s| clean_non_placeholder(s));
        let account_hint = col_map
            .account
            .and_then(|i| cols.get(i))
            .and_then(|s| clean_non_placeholder(s))
            .or_else(|| preamble_account.clone());

        let dir_raw = col_map
            .direction
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let explicit_direction = classify_explicit_direction(
            &dir_raw,
            status.as_deref(),
            col_map.amount_implies_expense && pair_dir.is_none(),
        );

        total_rows += 1;
        if raw_rows.len() >= MAX_CSV_CANDIDATES {
            truncated = true;
            continue;
        }
        raw_rows.push(RawParsedRow {
            row_number: rec.start_line,
            date_raw: date_raw.to_string(),
            merchant,
            description,
            category,
            currency: parsed_amt.currency,
            amount_text: parsed_amt.amount_text,
            is_negative: parsed_amt.is_negative,
            has_explicit_currency: parsed_amt.has_explicit_currency,
            explicit_direction,
            from_debit_credit_pair: pair_dir,
            dir_raw,
            account_hint,
            payment_method,
            status,
            raw_line: rec.raw_line.clone(),
        });
    }

    // Column-wide date disambiguation (MM/DD/YYYY vs DD/MM/YYYY)
    let slash_order = infer_slash_date_order(raw_rows.iter().map(|r| r.date_raw.as_str()));

    // Dataset-level sign convention inference for rows without explicit direction
    let sign_convention = infer_sign_convention(&raw_rows, col_map.has_balance_col);

    let mut transactions = Vec::with_capacity(raw_rows.len());
    let mut explicit_currencies: Vec<bool> = Vec::with_capacity(raw_rows.len());
    let mut explicit_expenses: Vec<bool> = Vec::with_capacity(raw_rows.len());

    for r in raw_rows {
        let (direction, was_explicit_expense) = resolve_row_direction(&r, sign_convention);
        let date = parse_statement_date(&r.date_raw, slash_order).unwrap_or(r.date_raw);
        explicit_currencies.push(r.has_explicit_currency);
        explicit_expenses.push(was_explicit_expense);
        transactions.push(StatementTransaction {
            row_number: r.row_number,
            date,
            merchant: r.merchant,
            description: r.description,
            category: r.category,
            currency: r.currency,
            amount_text: r.amount_text,
            direction: direction.to_string(),
            account_hint: r.account_hint,
            payment_method: r.payment_method,
            status: r.status,
            raw_line: r.raw_line,
        });
    }

    let mut candidates = Vec::new();
    let mut adopt_amount_idx = None;

    // Only auto-adopt a 1-row statement when it has BOTH an explicit expense signal
    // AND an explicit (or provider-defined) currency.
    let can_adopt_single = transactions.len() == 1
        && transactions[0].direction == "expense"
        && explicit_expenses.first().copied().unwrap_or(false)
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
        value.insert("category".into(), json!(tx.category));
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
            value.insert("category".into(), json!(tx.category));
            value.insert("currency".into(), json!(tx.currency));
            value.insert("amount_text".into(), json!(tx.amount_text));
            value.insert("direction".into(), json!(tx.direction));
            value.insert("account_hint".into(), json!(tx.account_hint));
            value.insert("payment_method".into(), json!(tx.payment_method));
            value.insert("status".into(), json!(tx.status));
            value.insert("provider".into(), json!(provider));
            value.insert("sign_convention".into(), json!(sign_convention));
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
        let row_hints = infer_csv_row_hints(&tx.merchant, &tx.description, tx.category.as_deref());
        hints.vendor = row_hints.vendor;
        hints.plan_name = row_hints.plan_name;
        hints.billing_cycle = row_hints.billing_cycle;
        hints.category = row_hints.category;
        if is_iso_ymd(&tx.date) {
            hints.bill_date = Some(tx.date.clone());
        }
        hints.account_label = tx.account_hint.clone();
    } else if !transactions.is_empty() {
        hints.vendor = Some(match provider.as_str() {
            "alipay" => "支付宝账单明细".into(),
            "wechat" => "微信支付账单明细".into(),
            _ => "账单流水明细".into(),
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

    StatementExtraction {
        status,
        reason,
        encoding,
        provider,
        delimiter,
        sign_convention,
        total_rows,
        truncated,
        transactions,
        candidates,
        adopt_amount_idx,
        hints,
    }
}

fn is_trailing_summary_row(
    date_raw: &str,
    merchant: &str,
    description: &str,
    cols: &[String],
) -> bool {
    if parse_statement_date(date_raw, SlashDateOrder::Ambiguous).is_some() {
        return false;
    }
    let first_text = cols
        .iter()
        .map(|c| c.trim())
        .find(|c| !c.is_empty())
        .unwrap_or("");
    for probe in [
        first_text,
        date_raw.trim(),
        merchant.trim(),
        description.trim(),
    ] {
        if probe.is_empty() {
            continue;
        }
        let low = probe.to_ascii_lowercase();
        let trimmed_zh = probe.trim_end_matches([':', '：']);
        if matches!(
            trimmed_zh,
            "合计" | "总计" | "小计" | "汇总" | "合计金额" | "总计金额"
        ) || matches!(
            low.trim_end_matches(':'),
            "total" | "grand total" | "subtotal" | "summary" | "sum" | "gesamt" | "summe"
        ) {
            return true;
        }
    }
    false
}

fn extract_preamble_account(rec: &TableRecord) -> Option<String> {
    let first = rec.fields.first().map_or("", String::as_str).trim();
    const PREFIXES: &[&str] = &[
        "账号:[",
        "账号：[",
        "账号：",
        "账号:",
        "账户：",
        "账户:",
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

// --- Scored Column Mapping ---

#[derive(Default)]
struct StatementColumnMap {
    date: Option<usize>,
    merchant: Option<usize>,
    description: Option<usize>,
    category: Option<usize>,
    amount: Option<usize>,
    amount_currency: Option<&'static str>,
    amount_implies_expense: bool,
    debit: Option<usize>,
    debit_currency: Option<&'static str>,
    credit: Option<usize>,
    credit_currency: Option<&'static str>,
    currency: Option<usize>,
    direction: Option<usize>,
    status: Option<usize>,
    payment_method: Option<usize>,
    account: Option<usize>,
    has_balance_col: bool,
}

fn header_match_score(cols: &[String]) -> i64 {
    let m = map_csv_columns(cols);
    let has_money = m.amount.is_some() || (m.debit.is_some() && m.credit.is_some());
    if !has_money {
        return 0;
    }
    let slots = i64::from(has_money)
        + i64::from(m.date.is_some())
        + i64::from(m.merchant.is_some() || m.description.is_some())
        + i64::from(m.direction.is_some() || m.status.is_some())
        + i64::from(m.debit.is_some() && m.credit.is_some());
    if slots >= 2 {
        slots
    } else {
        0
    }
}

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
    // Trailing bare ISO currency code in header, e.g. `Amount USD`
    if let Some(last_tok) = raw.split_whitespace().last() {
        if let Some(code) = normalize_currency(last_tok) {
            return Some(code);
        }
    }
    None
}

fn strip_header_parens(low: &str) -> &str {
    low.split(['(', '（', '[']).next().unwrap_or(low).trim()
}

fn score_date_col(raw: &str, low: &str) -> u8 {
    if raw.contains("修改时间")
        || raw.contains("导出时间")
        || raw.contains("到期")
        || low.contains("due date")
        || low.contains("time zone")
        || low.contains("timezone")
        || low.contains("updated")
        || low.contains("modified")
    {
        return 0;
    }
    let base = strip_header_parens(low);
    if raw.contains("交易时间")
        || raw.contains("付款时间")
        || raw.contains("支付时间")
        || matches!(
            base,
            "transaction date"
                | "payment date"
                | "date paid"
                | "billing date"
                | "booking date"
                | "value date"
                | "buchungsdatum"
                | "buchungstag"
                | "wertstellung"
                | "valutadatum"
        )
    {
        return 100;
    }
    if raw.contains("记账日期")
        || raw.contains("入账日期")
        || raw.contains("交易日期")
        || matches!(
            base,
            "posting date" | "post date" | "date" | "datum" | "fecha" | "created" | "timestamp"
        )
        || low.starts_with("created")
    {
        return 90;
    }
    if raw.contains("创建时间") || raw.contains("账单日期") || raw.contains("日期") {
        return 75;
    }
    0
}

fn score_merchant_col(raw: &str, low: &str) -> u8 {
    const EXCLUDE_ZH: &[&str] = &[
        "订单号",
        "单号",
        "编号",
        "交易号",
        "账号",
        "账户",
        "卡号",
        "分类",
        "类别",
        "状态",
        "方式",
        "渠道",
        "地址",
        "时间",
        "日期",
        "金额",
    ];
    const EXCLUDE_EN: &[&str] = &[
        "order id",
        "order no",
        "order number",
        "transaction id",
        "account",
        "email",
        "address",
        "country",
        "city",
        "postcode",
        "category",
        "status",
        "type",
        "reference",
        "ref",
        "date",
        "time",
        "amount",
        "currency",
    ];
    if EXCLUDE_ZH.iter().any(|k| raw.contains(k)) || EXCLUDE_EN.iter().any(|k| low.contains(k)) {
        return 0;
    }
    let base = strip_header_parens(low);
    if raw.contains("交易对方")
        || raw.contains("商户名称")
        || raw.contains("交易商户")
        || raw.contains("收款方")
        || matches!(
            base,
            "merchant"
                | "merchant name"
                | "vendor"
                | "payee"
                | "counterparty"
                | "empfänger"
                | "empfaenger"
                | "auftraggeber"
                | "begünstigter"
        )
    {
        return 100;
    }
    if raw == "商家"
        || raw == "商户"
        || raw.contains("商家名称")
        || matches!(
            base,
            "seller" | "store" | "company" | "service" | "beneficiary" | "recipient"
        )
    {
        return 85;
    }
    if base == "name" {
        return 60;
    }
    0
}

fn score_description_col(raw: &str, low: &str) -> u8 {
    if raw.contains("订单号")
        || raw.contains("单号")
        || raw.contains("编号")
        || raw.contains("金额")
        || raw.contains("状态")
        || raw.contains("分类")
        || low.contains("transaction id")
        || low.contains("order id")
    {
        return 0;
    }
    let base = strip_header_parens(low);
    if raw.contains("商品说明")
        || raw.contains("商品名称")
        || raw == "商品"
        || matches!(
            base,
            "description"
                | "item"
                | "item title"
                | "product"
                | "plan"
                | "memo"
                | "narrative"
                | "verwendungszweck"
                | "buchungstext"
                | "extended details"
        )
    {
        return 100;
    }
    if raw.contains("摘要")
        || raw.contains("附言")
        || raw.contains("用途")
        || matches!(base, "subject" | "note" | "notes" | "remark" | "remarks")
        || raw == "备注"
    {
        return 70;
    }
    if raw.contains("交易类型") || matches!(base, "transaction type" | "details") {
        return 30;
    }
    0
}

fn score_category_col(raw: &str, low: &str) -> u8 {
    let base = strip_header_parens(low);
    if raw == "交易分类"
        || raw == "消费类别"
        || raw == "分类"
        || raw == "类别"
        || matches!(base, "category" | "kategorie" | "catégorie")
    {
        return 100;
    }
    0
}

fn is_excluded_money_header(raw: &str, low: &str) -> bool {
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
        "成功退款",
        "手续费",
        "服务费",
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
        "saldo",
    ];
    EXCLUDED_ZH.iter().any(|k| raw.contains(k)) || EXCLUDED_EN.iter().any(|k| low.contains(k))
}

fn score_debit_col(raw: &str, low: &str) -> u8 {
    if is_excluded_money_header(raw, low) {
        return 0;
    }
    let base_zh = raw.split(['(', '（', '[']).next().unwrap_or(raw).trim();
    let base_en = strip_header_parens(low);
    if raw.contains("支出金额")
        || raw.contains("借方发生额")
        || raw.contains("借方金额")
        || raw.contains("出账金额")
        || matches!(
            base_en,
            "debit"
                | "debit amount"
                | "withdrawal"
                | "withdrawals"
                | "outflow"
                | "paid out"
                | "money out"
                | "spent"
                | "soll"
                | "ausgaben"
        )
    {
        return 100;
    }
    if matches!(base_zh, "支出" | "借方" | "出账" | "支取" | "取款") {
        return 85;
    }
    0
}

fn score_credit_col(raw: &str, low: &str) -> u8 {
    if is_excluded_money_header(raw, low) {
        return 0;
    }
    let base_zh = raw.split(['(', '（', '[']).next().unwrap_or(raw).trim();
    let base_en = strip_header_parens(low);
    if raw.contains("收入金额")
        || raw.contains("贷方发生额")
        || raw.contains("贷方金额")
        || raw.contains("存入金额")
        || raw.contains("入账金额")
        || matches!(
            base_en,
            "credit"
                | "credit amount"
                | "deposit"
                | "deposits"
                | "inflow"
                | "paid in"
                | "money in"
                | "received"
                | "haben"
                | "einnahmen"
        )
    {
        return 100;
    }
    if matches!(base_zh, "收入" | "贷方" | "入账" | "存入" | "存款") {
        return 85;
    }
    0
}

fn score_single_amount_col(raw: &str, low: &str) -> (u8, bool) {
    if is_excluded_money_header(raw, low) {
        return (0, false);
    }
    let base_zh = raw.split(['(', '（', '[']).next().unwrap_or(raw).trim();
    let base_en = strip_header_parens(low);

    if raw.contains("实付金额") || base_zh == "实付" || base_zh == "实付款" {
        return (100, true);
    }
    if raw.contains("支付金额")
        || raw.contains("付款金额")
        || raw.contains("扣款金额")
        || raw.contains("已付金额")
        || matches!(
            base_en,
            "amount paid" | "amount_paid" | "paid amount" | "charge amount"
        )
    {
        return (95, true);
    }
    if score_debit_col(raw, low) > 0 {
        return (90, true);
    }
    if matches!(
        base_zh,
        "金额" | "交易金额" | "发生额" | "账单金额" | "订单金额" | "记账金额"
    ) || raw.contains("交易金额")
    {
        return (85, false);
    }
    if matches!(
        base_en,
        "total amount"
            | "total_amount"
            | "amount"
            | "total"
            | "betrag"
            | "umsatz"
            | "montant"
            | "importe"
    ) || base_en.starts_with("amount ")
    {
        return (80, false);
    }
    if matches!(base_en, "gross" | "gross amount") {
        return (72, false);
    }
    if matches!(base_en, "net" | "net amount") {
        return (70, false);
    }
    if base_en == "charge" {
        return (68, true);
    }
    if base_en == "price" {
        return (65, false);
    }
    if raw.contains("金额") {
        return (50, false);
    }
    (0, false)
}

fn score_direction_col(raw: &str, low: &str) -> u8 {
    let base = strip_header_parens(low);
    if raw == "收/支"
        || raw == "借/贷"
        || raw.contains("收支")
        || raw.contains("借贷")
        || raw.contains("资金流向")
        || matches!(base, "direction" | "flow" | "dr/cr" | "cr/dr")
    {
        return 100;
    }
    if matches!(base, "type" | "transaction type") {
        return 60;
    }
    if base == "details" {
        return 40;
    }
    0
}

fn score_status_col(raw: &str, low: &str) -> u8 {
    let base = strip_header_parens(low);
    if raw.contains("交易状态")
        || raw.contains("当前状态")
        || raw.contains("订单状态")
        || matches!(base, "status" | "state")
    {
        return 100;
    }
    if raw == "状态" {
        return 70;
    }
    0
}

fn score_payment_method_col(raw: &str, low: &str) -> u8 {
    if raw.contains("时间")
        || raw.contains("日期")
        || raw.contains("金额")
        || raw.contains("状态")
        || raw.contains("单号")
        || low.contains("date")
        || low.contains("time")
        || low.contains("amount")
        || low.contains("status")
        || low.contains("id")
    {
        return 0;
    }
    let base = strip_header_parens(low);
    if raw.contains("收/付款方式")
        || raw.contains("支付方式")
        || raw.contains("付款方式")
        || raw.contains("交易渠道")
        || matches!(
            base,
            "payment method" | "payment_method" | "card" | "funding source" | "payment source"
        )
    {
        return 100;
    }
    if low.contains("payment") {
        return 60;
    }
    0
}

fn score_account_col(raw: &str, low: &str) -> u8 {
    // Strictly exclude counterparty / merchant / balance / type columns (fixes Alipay `对方账号`!)
    const EXCLUDE_ZH: &[&str] = &[
        "对方", "收款", "商户", "商家", "余额", "类型", "状态", "名称", "姓名",
    ];
    const EXCLUDE_EN: &[&str] = &[
        "counterparty",
        "to email",
        "recipient",
        "payee",
        "beneficiary",
        "merchant",
        "balance",
        "type",
        "status",
    ];
    if EXCLUDE_ZH.iter().any(|k| raw.contains(k)) || EXCLUDE_EN.iter().any(|k| low.contains(k)) {
        return 0;
    }
    let base = strip_header_parens(low);
    if raw.contains("支付宝账")
        || raw.contains("微信账")
        || raw.contains("导出账")
        || raw.contains("我的账")
        || matches!(
            base,
            "account"
                | "account_id"
                | "account_name"
                | "account_email"
                | "customer email"
                | "from email address"
                | "from email"
                | "email"
                | "iban"
        )
    {
        return 100;
    }
    if raw.contains("账号") || raw.contains("账户") || raw.contains("邮箱") || raw.contains("卡号")
    {
        return 70;
    }
    0
}

fn map_csv_columns(headers: &[String]) -> StatementColumnMap {
    let mut map = StatementColumnMap::default();
    let mut best_date = 0u8;
    let mut best_merchant = 0u8;
    let mut best_desc = 0u8;
    let mut best_cat = 0u8;
    let mut best_amount = 0u8;
    let mut best_debit = 0u8;
    let mut best_credit = 0u8;
    let mut best_dir = 0u8;
    let mut best_status = 0u8;
    let mut best_pm = 0u8;
    let mut best_acc = 0u8;

    for (idx, h_raw) in headers.iter().enumerate() {
        let raw = h_raw.trim().trim_matches('\u{feff}');
        let low = raw.to_ascii_lowercase();

        if raw.contains("余额") || low.contains("balance") || low.contains("saldo") {
            map.has_balance_col = true;
        }

        let sd = score_date_col(raw, &low);
        if sd > best_date {
            best_date = sd;
            map.date = Some(idx);
        }

        let sm = score_merchant_col(raw, &low);
        if sm > best_merchant {
            best_merchant = sm;
            map.merchant = Some(idx);
        }

        let sdesc = score_description_col(raw, &low);
        if sdesc > best_desc {
            best_desc = sdesc;
            map.description = Some(idx);
        }

        let scat = score_category_col(raw, &low);
        if scat > best_cat {
            best_cat = scat;
            map.category = Some(idx);
        }

        let sdeb = score_debit_col(raw, &low);
        if sdeb > best_debit {
            best_debit = sdeb;
            map.debit = Some(idx);
            map.debit_currency = extract_header_currency(raw);
        }

        let scred = score_credit_col(raw, &low);
        if scred > best_credit {
            best_credit = scred;
            map.credit = Some(idx);
            map.credit_currency = extract_header_currency(raw);
        }

        let (samt, implies_exp) = score_single_amount_col(raw, &low);
        if samt > best_amount {
            best_amount = samt;
            map.amount = Some(idx);
            map.amount_currency = extract_header_currency(raw);
            map.amount_implies_expense = implies_exp;
        }

        if map.currency.is_none()
            && !raw.contains("汇率")
            && !low.contains("rate")
            && !low.contains("conversion")
            && (raw.contains("币种")
                || raw == "货币"
                || matches!(
                    strip_header_parens(&low),
                    "currency" | "währung" | "waehrung" | "devise"
                ))
        {
            map.currency = Some(idx);
        }

        let sdir = score_direction_col(raw, &low);
        if sdir > best_dir {
            best_dir = sdir;
            map.direction = Some(idx);
        }

        let sst = score_status_col(raw, &low);
        if sst > best_status {
            best_status = sst;
            map.status = Some(idx);
        }

        let spm = score_payment_method_col(raw, &low);
        if spm > best_pm {
            best_pm = spm;
            map.payment_method = Some(idx);
        }

        let sacc = score_account_col(raw, &low);
        if sacc > best_acc {
            best_acc = sacc;
            map.account = Some(idx);
        }
    }

    // If debit & credit point to same column (impossible for valid pair), clear pair
    if map.debit.is_some() && map.debit == map.credit {
        map.debit = None;
        map.credit = None;
    }

    map
}

// --- Direction Classification & Sign Convention Inference ---

fn classify_explicit_direction(
    dir_raw: &str,
    status: Option<&str>,
    amount_implies_expense: bool,
) -> Option<&'static str> {
    let dir_low = dir_raw.trim().to_ascii_lowercase();
    let status_raw = status.unwrap_or("").trim();
    let status_low = status_raw.to_ascii_lowercase();

    // 1. Explicit closed/failed/cancelled status (separated from refund!)
    if status_raw.contains("交易关闭")
        || status_raw.contains("已关闭")
        || status_raw.contains("已撤销")
        || status_raw.contains("已取消")
        || status_raw.contains("支付失败")
        || status_raw.contains("扣款失败")
        || status_raw.contains("未支付")
        || status_low.contains("closed")
        || status_low.contains("failed")
        || status_low.contains("void")
        || status_low.contains("canceled")
        || status_low.contains("cancelled")
        || status_low.contains("declined")
        || status_low.contains("denied")
        || dir_raw.contains("交易关闭")
        || matches!(
            dir_low.as_str(),
            "closed" | "failed" | "void" | "canceled" | "cancelled"
        )
    {
        return Some("closed");
    }

    // 2. Explicit refund / reversal status or direction
    if status_raw.contains("退款")
        || status_raw.contains("已退还")
        || status_low.contains("refund")
        || status_low.contains("chargeback")
        || status_low.contains("reversal")
        || dir_raw.contains("退款")
        || dir_raw.contains("退还")
        || dir_low.contains("refund")
        || dir_low.contains("chargeback")
        || dir_low.contains("reversal")
        || dir_low.contains("credit note")
    {
        return Some("refund");
    }

    // 3. Explicit neutral / transfer
    if dir_raw.contains("中性交易")
        || dir_raw.contains("不计收支")
        || dir_raw.contains("其他")
        || dir_raw.contains("信用卡还款")
        || dir_raw == "/"
        || matches!(
            dir_low.as_str(),
            "neutral"
                | "transfer"
                | "internal transfer"
                | "general currency conversion"
                | "currency conversion"
                | "bank deposit to pp account"
                | "credit card payment"
                | "autopay"
        )
        || dir_low.contains("currency conversion")
        || dir_low.contains("credit card payment")
    {
        return Some("neutral");
    }

    // 4. Explicit expense / outflow tokens (Chinese banks, Alipay, WeChat, US/EU banks, PayPal)
    if dir_raw.contains("支出")
        || dir_raw.contains("消费")
        || dir_raw.contains("扣款")
        || dir_raw.contains("转出")
        || matches!(dir_raw.trim(), "借" | "借方" | "出" | "付款")
        || matches!(
            dir_low.as_str(),
            "expense"
                | "debit"
                | "dr"
                | "d"
                | "out"
                | "outflow"
                | "charge"
                | "payment"
                | "purchase"
                | "withdrawal"
                | "sale"
                | "pos"
                | "direct debit"
                | "debit card"
                | "subscription payment"
                | "express checkout payment"
                | "general payment"
                | "website payment"
                | "mobile payment"
                | "automatic payment"
                | "preapproved payment"
        )
        || dir_low.contains("subscription payment")
        || dir_low.contains("express checkout payment")
        || dir_low.contains("preapproved payment")
        || dir_low.contains("direct debit")
        || dir_low.contains("pos purchase")
    {
        return Some("expense");
    }

    // 5. Explicit income / inflow tokens
    if dir_raw.contains("收入")
        || dir_raw.contains("收款")
        || dir_raw.contains("存入")
        || dir_raw.contains("转入")
        || matches!(dir_raw.trim(), "贷" | "贷方" | "入")
        || matches!(
            dir_low.as_str(),
            "income"
                | "credit"
                | "cr"
                | "c"
                | "in"
                | "inflow"
                | "deposit"
                | "direct deposit"
                | "received"
                | "salary"
        )
        || dir_low.contains("direct deposit")
    {
        return Some("income");
    }

    // 6. Explicit paid-amount column or explicit paid status
    if amount_implies_expense
        || matches!(status_low.as_str(), "paid" | "succeeded" | "charged")
        || status_raw.contains("支付成功")
        || status_raw.contains("付款成功")
    {
        return Some("expense");
    }

    None
}

fn looks_like_refund_or_repayment_text(merchant: &str, desc: &str, dir_raw: &str) -> bool {
    let joined = format!("{merchant} {desc} {dir_raw}");
    let low = joined.to_ascii_lowercase();
    joined.contains("退款")
        || joined.contains("退还")
        || joined.contains("还款")
        || low.contains("refund")
        || low.contains("credit note")
        || low.contains("credit adjustment")
        || low.contains("payment thank you")
        || low.contains("payment - thank you")
        || low.contains("autopay")
        || low.contains("reversal")
        || low.contains("chargeback")
}

fn looks_like_income_or_transfer_text(merchant: &str, desc: &str, dir_raw: &str) -> bool {
    let joined = format!("{merchant} {desc} {dir_raw}");
    let low = joined.to_ascii_lowercase();
    joined.contains("工资")
        || joined.contains("薪资")
        || joined.contains("转账")
        || joined.contains("转入")
        || joined.contains("利息")
        || low.contains("payroll")
        || low.contains("salary")
        || low.contains("deposit")
        || low.contains("transfer")
        || low.contains("interest")
        || low.contains("dividend")
}

fn infer_sign_convention(rows: &[RawParsedRow], has_balance_col: bool) -> &'static str {
    let mut neg_non_refund = 0usize;
    let mut pos_non_income = 0usize;
    let mut neg_total = 0usize;

    for r in rows {
        if r.explicit_direction.is_some() || r.from_debit_credit_pair.is_some() {
            continue;
        }
        if r.is_negative {
            neg_total += 1;
            if !looks_like_refund_or_repayment_text(&r.merchant, &r.description, &r.dir_raw) {
                neg_non_refund += 1;
            }
        } else if !looks_like_income_or_transfer_text(&r.merchant, &r.description, &r.dir_raw)
            && !looks_like_refund_or_repayment_text(&r.merchant, &r.description, &r.dir_raw)
        {
            pos_non_income += 1;
        }
    }

    if neg_total == 0 {
        return "unspecified";
    }
    // Checking / PayPal / EU bank pattern: outflows are negative!
    if neg_non_refund > 0
        && (neg_non_refund > pos_non_income
            || (has_balance_col && neg_non_refund >= pos_non_income)
            || (pos_non_income == 0 && neg_non_refund >= 2))
    {
        return "negative_is_expense";
    }
    // Credit card pattern: purchases are positive, refunds/payments are negative
    if pos_non_income > 0 && pos_non_income >= neg_non_refund {
        return "positive_is_expense";
    }
    "unspecified"
}

fn resolve_row_direction(r: &RawParsedRow, sign_convention: &'static str) -> (&'static str, bool) {
    // 1. Explicit status/direction always wins (e.g. refund/closed/neutral/支出/收入)
    if let Some(dir) = r.explicit_direction {
        // Guard: if status was "Paid" or "Completed" on a negative checking/PayPal row,
        // `classify_explicit_direction` only returned `Some("expense")` for "paid"/"succeeded",
        // never for "completed". If a negative row is explicitly marked "expense" (e.g. `DEBIT`),
        // honor it.
        return (dir, dir == "expense");
    }
    // 2. Paired Debit / Credit columns
    if let Some(pair_dir) = r.from_debit_credit_pair {
        return (pair_dir, pair_dir == "expense");
    }
    // 3. Dataset-level sign convention
    match sign_convention {
        "negative_is_expense" => {
            if r.is_negative {
                if looks_like_refund_or_repayment_text(&r.merchant, &r.description, &r.dir_raw) {
                    ("neutral", false)
                } else {
                    ("expense", false)
                }
            } else if looks_like_refund_or_repayment_text(&r.merchant, &r.description, &r.dir_raw) {
                ("refund", false)
            } else {
                ("income", false)
            }
        }
        "positive_is_expense" => {
            if r.is_negative {
                if r.description.to_ascii_lowercase().contains("autopay")
                    || r.description.to_ascii_lowercase().contains("thank you")
                    || r.merchant.to_ascii_lowercase().contains("autopay")
                {
                    ("neutral", false)
                } else {
                    ("refund", false)
                }
            } else {
                ("expense", false)
            }
        }
        _ => {
            if r.is_negative {
                ("refund", false)
            } else {
                ("unknown", false)
            }
        }
    }
}

// --- Amount Parsing (Supports Symbols, ISO Codes, Accounting Parens, Trailing Minus, EU Commas) ---

const CURRENCY_SYMBOLS: &[(&str, &str)] = &[
    ("US$", "USD"),
    ("HK$", "HKD"),
    ("CA$", "CAD"),
    ("AU$", "AUD"),
    ("NT$", "TWD"),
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

struct ParsedCsvAmount {
    currency: String,
    amount_text: String,
    is_negative: bool,
    has_explicit_currency: bool,
}

fn parse_csv_amount(
    raw: &str,
    explicit_currency: Option<&'static str>,
    header_currency: Option<&'static str>,
    provider_default: Option<&'static str>,
) -> Option<ParsedCsvAmount> {
    let cleaned_cell = clean_cell(raw);
    let mut s = cleaned_cell.as_str();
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

    // Leading sign before currency or number: `-¥15.00`, `-$20.00`, `-20.00`, `-10,99 €`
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

    // Sign AFTER prefix currency symbol: `¥-15.00`, `$-20.00`, `€-10,99`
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
                            .or_else(|| strip_leading_iso(trailing.trim_start()).map(|(c, _)| c))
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
                            .or_else(|| strip_leading_iso(trailing.trim_start()).map(|(c, _)| c))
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

    // Sign AFTER prefix ISO code: `USD -20.00`, `EUR -10,99`, `TRY -199.99`
    if let Some((code, after_code)) = strip_leading_iso(s) {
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
    Some((&s[..end], &s[end..]))
}

fn strip_leading_iso(s: &str) -> Option<(&'static str, &str)> {
    if let Some(rest) = s.strip_prefix("TL") {
        if rest
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
        {
            return Some(("TRY", rest));
        }
    }
    if s.len() < 3 || !s.is_char_boundary(3) {
        return None;
    }
    let prefix = &s[..3];
    if prefix.eq_ignore_ascii_case("TRY") && prefix != "TRY" {
        return None;
    }
    let code = normalize_currency(prefix)?;
    let rest = &s[3..];
    if rest
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric())
    {
        Some((code, rest))
    } else {
        None
    }
}

// --- Column-Wide Date Disambiguation ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlashDateOrder {
    MonthFirst, // MM/DD/YYYY
    DayFirst,   // DD/MM/YYYY
    Ambiguous,
}

fn extract_slash_or_dash_dmy_candidate(raw: &str) -> Option<(u32, u32, u32)> {
    let cleaned = clean_cell(raw);
    let head = cleaned.split([' ', 'T']).next().unwrap_or(&cleaned).trim();
    for sep in ['/', '-'] {
        let parts: Vec<&str> = head.split(sep).collect();
        if parts.len() == 3
            && (1..=2).contains(&parts[0].len())
            && (1..=2).contains(&parts[1].len())
            && parts[2].len() == 4
            && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
        {
            if let (Ok(a), Ok(b), Ok(y)) = (
                parts[0].parse::<u32>(),
                parts[1].parse::<u32>(),
                parts[2].parse::<u32>(),
            ) {
                if (1990..=2100).contains(&y) && a >= 1 && b >= 1 && a <= 31 && b <= 31 {
                    return Some((a, b, y));
                }
            }
        }
    }
    None
}

fn infer_slash_date_order<'a>(dates: impl Iterator<Item = &'a str>) -> SlashDateOrder {
    let mut a_gt_12 = 0usize;
    let mut b_gt_12 = 0usize;
    for raw in dates {
        if let Some((a, b, _)) = extract_slash_or_dash_dmy_candidate(raw) {
            if a > 12 {
                a_gt_12 += 1;
            }
            if b > 12 {
                b_gt_12 += 1;
            }
        }
    }
    if a_gt_12 > 0 && b_gt_12 == 0 {
        SlashDateOrder::DayFirst
    } else if b_gt_12 > 0 && a_gt_12 == 0 {
        SlashDateOrder::MonthFirst
    } else {
        SlashDateOrder::Ambiguous
    }
}

fn parse_statement_date(raw: &str, slash_order: SlashDateOrder) -> Option<String> {
    let cleaned = clean_cell(raw);
    let s = cleaned.as_str();
    if s.is_empty() {
        return None;
    }

    // 1. Standard formats handled by `real_extract::parse_date_token` (YYYY-MM-DD, YYYY/M/D, YYYY年M月D日, Oct 1, 2026)
    let head_t = s.split([' ', 'T']).next().unwrap_or(s);
    if let Some(iso) = crate::real_extract::parse_date_token(head_t) {
        return Some(iso);
    }
    if let Some(iso) = crate::real_extract::parse_date_token(s) {
        return Some(iso);
    }

    // 2. Compact 8-digit Chinese bank date `YYYYMMDD` (e.g. `20261005`)
    if head_t.len() == 8 && head_t.bytes().all(|b| b.is_ascii_digit()) {
        let y: u32 = head_t[0..4].parse().ok()?;
        let m: u32 = head_t[4..6].parse().ok()?;
        let d: u32 = head_t[6..8].parse().ok()?;
        return format_ymd(y, m, d);
    }

    // 3. European dot date `DD.MM.YYYY` (4-digit year last — unambiguous European convention)
    let dot_parts: Vec<&str> = head_t.split('.').collect();
    if dot_parts.len() == 3
        && (1..=2).contains(&dot_parts[0].len())
        && (1..=2).contains(&dot_parts[1].len())
        && dot_parts[2].len() == 4
        && dot_parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        let d: u32 = dot_parts[0].parse().ok()?;
        let m: u32 = dot_parts[1].parse().ok()?;
        let y: u32 = dot_parts[2].parse().ok()?;
        return format_ymd(y, m, d);
    }

    // 4. Hyphenated English month `15-Oct-2026`
    let dash_parts: Vec<&str> = head_t.split('-').collect();
    if dash_parts.len() == 3 && dash_parts[2].len() == 4 {
        let space_joined = format!("{} {} {}", dash_parts[0], dash_parts[1], dash_parts[2]);
        if let Some(iso) = crate::real_extract::parse_date_token(&space_joined) {
            return Some(iso);
        }
    }

    // 5. Disambiguated `MM/DD/YYYY` or `DD/MM/YYYY`
    if let Some((a, b, y)) = extract_slash_or_dash_dmy_candidate(s) {
        match slash_order {
            SlashDateOrder::DayFirst => return format_ymd(y, b, a),
            SlashDateOrder::MonthFirst => return format_ymd(y, a, b),
            SlashDateOrder::Ambiguous => {
                if a == b {
                    return format_ymd(y, a, b);
                }
                return None;
            }
        }
    }

    None
}

fn is_iso_ymd(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_2024_2026_alipay_gbk_csv_without_counterparty_account_hijack() {
        let mut lines = vec![
            "------------------------------------------------------------------------------------"
                .to_string(),
            "支付宝（中国）网络技术有限公司  电子客户回单".to_string(),
            "导出信息：".to_string(),
            "姓名：林清".to_string(),
            "支付宝账户：linqing@example.com".to_string(),
            "起始时间：[2025-01-01 00:00:00]    终止时间：[2025-12-31 23:59:59]".to_string(),
        ];
        // Pad to 24 preamble lines like real 2024-2026 Alipay export
        while lines.len() < 24 {
            lines.push(format!("说明第 {} 行", lines.len()));
        }
        lines.push("交易时间 ,交易分类 ,交易对方 ,对方账号 ,商品说明 ,收/支 ,金额 ,收/付款方式 ,交易状态 ,交易订单号 ,商家订单号 ,备注 ,".into());
        lines.push("2025-10-01 09:00:00\t,云服务 ,Apple ,apple-merchant@alipay.com ,iCloud+ 2TB 连续包月 ,支出 ,68.00 ,招商银行 ,交易成功 ,202510010001\t,M001\t, ,".into());
        lines.push("2025-10-02 10:00:00\t,转账 ,余额宝 ,/ ,余额宝自动转入 ,不计收支 ,500.00 ,银行卡 ,交易成功 ,202510020002\t,M002\t, ,".into());
        lines.push("2025-10-03 11:00:00\t,办公效率 ,星澜软件 ,merchant@xinglan.cn ,团队版年付 ,支出 ,299.00 ,花呗 ,交易关闭 ,202510030003\t,M003\t, ,".into());
        lines.push("2025-10-04 12:00:00\t,购物 ,某电商 ,shop@alipay.com ,商品退款 ,收入 ,88.00 ,余额 ,退款成功 ,202510040004\t,M004\t, ,".into());
        lines.push("合计,,,,4笔,,955.00,,,,,,".into());
        let text = lines.join("\r\n");
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode(&text);

        let res = parse_csv_statement(&gbk_bytes);
        assert_eq!(res.encoding, "gb18030");
        assert_eq!(res.provider, "alipay");
        assert_eq!(res.status, "statement");
        assert_eq!(res.transactions.len(), 4); // Trailing 合计 row skipped!

        // Account must come from preamble (`linqing@example.com`), NOT counterparty `对方账号`!
        assert_eq!(
            res.transactions[0].account_hint.as_deref(),
            Some("linqing@example.com")
        );
        assert_eq!(res.transactions[0].merchant, "Apple");
        assert_eq!(res.transactions[0].description, "iCloud+ 2TB 连续包月");
        assert_eq!(res.transactions[0].category.as_deref(), Some("云服务"));
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[0].currency, "CNY");
        assert_eq!(res.transactions[0].amount_text, "68.00");

        assert_eq!(res.transactions[1].direction, "neutral");
        assert_eq!(res.transactions[2].direction, "closed"); // Separated from refund!
        assert_eq!(res.transactions[3].direction, "refund");
    }

    #[test]
    fn parses_real_alipay_web_export_without_order_id_merchant_hijack() {
        let csv = "交易号,商家订单号,交易创建时间,付款时间,最近修改时间,交易来源地,类型,交易对方,商品名称,金额（元）,收/支,交易状态,服务费（元）,成功退款（元）,备注,资金状态\n\
                   20250101001,ORD99887766,2025-05-01 08:00:00,2025-05-01 08:00:05,2025-05-01 08:00:10,淘宝,即时到账,金山办公,WPS超级会员年卡,148.00,支出,交易成功,0.00,0.00,,已支出\n";
        let res = parse_csv_statement(csv.as_bytes());
        assert_eq!(res.status, "matched");
        assert_eq!(res.transactions[0].merchant, "金山办公");
        assert_eq!(res.transactions[0].description, "WPS超级会员年卡");
        assert_eq!(res.transactions[0].amount_text, "148.00");
        assert_eq!(res.hints.vendor.as_deref(), Some("金山办公"));
        assert_eq!(res.hints.billing_cycle.as_deref(), Some("yearly"));
    }

    #[test]
    fn parses_real_wechat_utf8_bom_csv_keeping_product_not_tx_type() {
        let csv = "\u{FEFF}微信支付账单明细,,,,,,,,\r\n\
                   微信昵称：[林清],,,,,,,,\r\n\
                   ----------------------微信支付账单明细列表--------------------,,,,,,,,\r\n\
                   交易时间,交易类型,交易对方,商品,收/支,金额(元),支付方式,当前状态,交易单号,商户单号,备注\r\n\
                   `2025-08-15 10:20:30,商户消费,星澜算力,GPU 标准月卡,支出,`¥199.00,零钱,支付成功,`4200001,`M001,/\r\n\
                   `2025-08-16 11:00:00,零钱通转入,零钱通,/,/,¥1000.00,零钱,支付成功,`4200002,`M002,/\r\n\
                   `2025-08-17 12:00:00,商户消费,某云服务,云服务器,支出,¥99.00,招商银行,已全额退款,`4200003,`M003,/\r\n\
                   `2025-08-18 13:00:00,微信红包,朋友,红包,收入,¥50.00,零钱,对方已退还,`4200004,`M004,/\r\n";
        let res = parse_csv_statement(csv.as_bytes());
        assert_eq!(res.encoding, "utf-8-bom");
        assert_eq!(res.provider, "wechat");
        assert_eq!(res.transactions.len(), 4);
        assert_eq!(res.transactions[0].date, "2025-08-15");
        assert_eq!(res.transactions[0].merchant, "星澜算力");
        // Crucial: must be `商品` ("GPU 标准月卡"), NOT `交易类型` ("商户消费")!
        assert_eq!(res.transactions[0].description, "GPU 标准月卡");
        assert_eq!(res.transactions[0].amount_text, "199.00");
        assert_eq!(res.transactions[0].currency, "CNY");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[0].payment_method.as_deref(), Some("零钱"));
        assert_eq!(res.transactions[0].account_hint.as_deref(), Some("林清"));
        assert_eq!(res.transactions[1].direction, "neutral");
        assert_eq!(res.transactions[2].direction, "refund");
        assert_eq!(res.transactions[3].direction, "refund");
    }

    #[test]
    fn parses_real_wechat_xlsx_through_shared_statement_pipeline() {
        let content_types =
            br#"<Types><Override PartName="/xl/workbook.xml" ContentType="x"/></Types>"#;
        let workbook = br#"<workbook><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let rels = br#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;
        let styles = br#"<styleSheet><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#;
        let sheet1 = r#"<worksheet><sheetData>
          <row r="1"><c r="A1" t="inlineStr"><is><t>微信支付账单明细</t></is></c></row>
          <row r="2"><c r="A2" t="inlineStr"><is><t>微信昵称：[张三]</t></is></c></row>
          <row r="3">
            <c r="A3" t="inlineStr"><is><t>交易时间</t></is></c>
            <c r="B3" t="inlineStr"><is><t>交易类型</t></is></c>
            <c r="C3" t="inlineStr"><is><t>交易对方</t></is></c>
            <c r="D3" t="inlineStr"><is><t>商品</t></is></c>
            <c r="E3" t="inlineStr"><is><t>收/支</t></is></c>
            <c r="F3" t="inlineStr"><is><t>金额(元)</t></is></c>
            <c r="G3" t="inlineStr"><is><t>当前状态</t></is></c>
          </row>
          <row r="4">
            <c r="A4" s="1"><v>45945</v></c>
            <c r="B4" t="inlineStr"><is><t>商户消费</t></is></c>
            <c r="C4" t="inlineStr"><is><t>KumoDesk</t></is></c>
            <c r="D4" t="inlineStr"><is><t>Workspace 连续包月</t></is></c>
            <c r="E4" t="inlineStr"><is><t>支出</t></is></c>
            <c r="F4" t="inlineStr"><is><t>¥49.00</t></is></c>
            <c r="G4" t="inlineStr"><is><t>支付成功</t></is></c>
          </row>
          <row r="5">
            <c r="A5" s="1"><v>45946</v></c>
            <c r="B5" t="inlineStr"><is><t>商户消费</t></is></c>
            <c r="C5" t="inlineStr"><is><t>哔哩哔哩</t></is></c>
            <c r="D5" t="inlineStr"><is><t>大会员连续包月</t></is></c>
            <c r="E5" t="inlineStr"><is><t>支出</t></is></c>
            <c r="F5" t="inlineStr"><is><t>¥15.00</t></is></c>
            <c r="G5" t="inlineStr"><is><t>支付成功</t></is></c>
          </row>
        </sheetData></worksheet>"#
            .as_bytes();
        let xlsx = super::super::xlsx::build_test_zip(&[
            ("[Content_Types].xml", content_types, true, false),
            ("xl/workbook.xml", workbook, true, false),
            ("xl/_rels/workbook.xml.rels", rels, true, false),
            ("xl/styles.xml", styles, true, false),
            ("xl/worksheets/sheet1.xml", sheet1, true, false),
        ]);
        let res = parse_xlsx_statement(&xlsx);
        assert_eq!(res.encoding, "xlsx");
        assert_eq!(res.provider, "wechat");
        assert_eq!(res.status, "statement");
        assert_eq!(res.transactions.len(), 2);
        assert_eq!(res.transactions[0].date, "2025-10-15");
        assert_eq!(res.transactions[0].merchant, "KumoDesk");
        assert_eq!(res.transactions[0].description, "Workspace 连续包月");
        assert_eq!(res.transactions[0].amount_text, "49.00");
        assert_eq!(res.transactions[0].direction, "expense");
    }

    #[test]
    fn parses_european_semicolon_csv_with_decimal_comma_and_dd_mm_yyyy() {
        let eu_csv = "sep=;\n\
                      Buchungsdatum;Empfänger;Verwendungszweck;Betrag;Währung;Saldo\n\
                      15.10.2025;Kestrel Metrics;Pro Monthly;-29,00;EUR;2450,00\n\
                      22.10.2025;Spotify AB;Premium Family;-17,99;EUR;2432,01\n\
                      25.10.2025;ACME Payroll;Salary;3200,00;EUR;5632,01\n";
        let res = parse_csv_statement(eu_csv.as_bytes());
        assert_eq!(res.delimiter, ';');
        assert_eq!(res.sign_convention, "negative_is_expense");
        assert_eq!(res.transactions.len(), 3);
        assert_eq!(res.transactions[0].date, "2025-10-15");
        assert_eq!(res.transactions[0].merchant, "Kestrel Metrics");
        assert_eq!(res.transactions[0].currency, "EUR");
        assert_eq!(res.transactions[0].amount_text, "29.00");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[1].direction, "expense");
        assert_eq!(res.transactions[2].direction, "income");
    }

    #[test]
    fn parses_split_debit_credit_bank_csv_with_compact_yyyymmdd_dates() {
        let bank_csv = "交易日期,交易对方,摘要,借方发生额,贷方发生额,账户余额,币种\n\
                        =\"20260301\",=\"星澜算力, Inc.\",=\"GPU月卡扣款\",=\"1,199.00\",0.00,12000.00,CNY\n\
                        20260305,某公司,报销入账,0.00,420.00,12420.00,CNY\n\
                        20260310,KumoDesk,年付订阅,680.00,,11740.00,CNY\n";
        let res = parse_csv_statement(bank_csv.as_bytes());
        assert_eq!(res.transactions.len(), 3);
        assert_eq!(res.transactions[0].date, "2026-03-01");
        assert_eq!(res.transactions[0].merchant, "星澜算力, Inc.");
        assert_eq!(res.transactions[0].amount_text, "1199.00");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[1].amount_text, "420.00");
        assert_eq!(res.transactions[1].direction, "income");
        assert_eq!(res.transactions[2].amount_text, "680.00");
        assert_eq!(res.transactions[2].direction, "expense");
    }

    #[test]
    fn parses_chase_and_paypal_negative_expenses_and_disambiguates_slash_dates() {
        let paypal = "Date,Time,Time Zone,Name,Type,Status,Currency,Gross,Fee,Net,From Email Address,To Email Address\n\
                      10/05/2025,09:00:00,PST,OpenAI,Subscription Payment,Completed,USD,-20.00,0.00,-20.00,me@user.test,billing@openai.com\n\
                      10/18/2025,11:30:00,PST,Kestrel Metrics,Express Checkout Payment,Completed,USD,-15.00,0.00,-15.00,me@user.test,pay@kestrel.test\n\
                      10/20/2025,14:00:00,PST,Store X,Payment Refund,Completed,USD,15.00,0.00,15.00,pay@storex.test,me@user.test\n";
        let res = parse_csv_statement(paypal.as_bytes());
        assert_eq!(res.transactions.len(), 3);
        // `10/18/2025` proves MM/DD/YYYY across the whole column -> `10/05/2025` becomes `2025-10-05`!
        assert_eq!(res.transactions[0].date, "2025-10-05");
        assert_eq!(res.transactions[0].merchant, "OpenAI");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(
            res.transactions[0].account_hint.as_deref(),
            Some("me@user.test")
        );
        assert_eq!(res.transactions[1].date, "2025-10-18");
        assert_eq!(res.transactions[1].direction, "expense");
        assert_eq!(res.transactions[2].direction, "refund");

        // Chase checking (no direction column, Balance present, negative outflows)
        let chase = "Posting Date,Description,Amount,Balance\n\
                     10/03/2025,CHATGPT SUBSCRIPTION,-20.00,1500.00\n\
                     10/19/2025,NETFLIX.COM,-15.49,1484.51\n\
                     10/25/2025,DIRECT DEPOSIT PAYROLL,3500.00,4984.51\n";
        let c_res = parse_csv_statement(chase.as_bytes());
        assert_eq!(c_res.sign_convention, "negative_is_expense");
        assert_eq!(c_res.transactions[0].date, "2025-10-03");
        assert_eq!(c_res.transactions[0].direction, "expense");
        assert_eq!(c_res.transactions[1].direction, "expense");
        assert_eq!(c_res.transactions[2].direction, "income");
        // Generic Chase CSV has no currency symbol -> currency stays honestly empty!
        assert_eq!(c_res.transactions[0].currency, "");

        // Ambiguous slash dates (all <= 12): stay raw honestly rather than guessing!
        let ambig = "Date,Merchant,Amount (USD),Direction\n\
                     04/06/2025,Vendor A,10.00,expense\n\
                     05/08/2025,Vendor B,12.00,expense\n";
        let a_res = parse_csv_statement(ambig.as_bytes());
        assert_eq!(a_res.transactions[0].date, "04/06/2025");
        assert_eq!(a_res.transactions[1].date, "05/08/2025");
    }

    #[test]
    fn enforces_5000_candidate_cap_and_reports_exact_truncation_counts() {
        let mut csv = String::from("交易时间,交易对方,商品说明,收/支,金额(元)\n");
        for i in 0..5_120 {
            csv.push_str(&format!("2025-01-01 10:00:00,商户{i},商品{i},支出,10.00\n"));
        }
        let res = parse_csv_statement(csv.as_bytes());
        assert_eq!(res.status, "statement");
        assert_eq!(res.total_rows, 5_120);
        assert!(res.truncated);
        assert_eq!(res.transactions.len(), MAX_CSV_CANDIDATES);
        assert_eq!(res.candidates.len(), MAX_CSV_CANDIDATES);
    }

    #[test]
    fn infers_row_hints_for_promotion_using_general_patterns_and_category_col() {
        let h1 = infer_csv_row_hints("Apple", "iCloud+ 2TB 连续包月", Some("云服务"));
        assert_eq!(h1.billing_cycle.as_deref(), Some("monthly"));
        assert_eq!(h1.category.as_deref(), Some("云服务"));

        let h2 = infer_csv_row_hints("UnseenLab", "Enterprise Annual Plan", None);
        assert_eq!(h2.billing_cycle.as_deref(), Some("yearly"));
        assert_eq!(h2.vendor.as_deref(), Some("UnseenLab"));

        let h3 = infer_csv_row_hints("星澜算力", "GPU 算力月卡", Some("商户消费"));
        assert_eq!(h3.billing_cycle.as_deref(), Some("monthly"));
        // Generic channel label "商户消费" skipped -> general domain inference kicks in
        assert_eq!(h3.category.as_deref(), Some("AI 工具"));
    }

    #[test]
    fn parses_turkish_lira_statement_amounts_symbols_and_headers() {
        let tr_csv = "Date,Merchant,Description,Amount,Currency\n\
                      2026-10-05,Apple Turkey,iCloud+ 2TB,\"-199,99 TL\",TL\n\
                      2026-10-12,Spotify Turkey,Premium Individual,\"₺-59,99\",\n\
                      2026-10-18,YouTube Turkey,Premium Monthly,TRY -79.99,\n";
        let res = parse_csv_statement(tr_csv.as_bytes());
        assert_eq!(res.transactions.len(), 3);
        assert_eq!(res.transactions[0].currency, "TRY");
        assert_eq!(res.transactions[0].amount_text, "199.99");
        assert_eq!(res.transactions[0].direction, "expense");
        assert_eq!(res.transactions[1].currency, "TRY");
        assert_eq!(res.transactions[1].amount_text, "59.99");
        assert_eq!(res.transactions[1].direction, "expense");
        assert_eq!(res.transactions[2].currency, "TRY");
        assert_eq!(res.transactions[2].amount_text, "79.99");
        assert_eq!(res.transactions[2].direction, "expense");

        let hdr_csv = "sep=;\n\
                       Date;Merchant;Amount (₺);Direction\n\
                       2026-10-20;Netflix TR;229,99;expense\n";
        let h_res = parse_csv_statement(hdr_csv.as_bytes());
        assert_eq!(h_res.transactions.len(), 1);
        assert_eq!(h_res.transactions[0].currency, "TRY");
        assert_eq!(h_res.transactions[0].amount_text, "229.99");
    }
}
