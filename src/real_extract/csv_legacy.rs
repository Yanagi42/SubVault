use std::collections::BTreeMap;

use serde_json::{json, Map};

use super::dates::parse_date_token;
use super::money::{
    find_money_in_str, leading_iso_currency, normalize_amount_text, normalize_currency,
    strip_leading_iso_currency, take_number_prefix, CURRENCY_SYMBOLS,
};
use super::types::{ExtractedHints, RealCandidate, MAX_CSV_CANDIDATES, REAL_CSV_RULES_VERSION};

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

#[allow(dead_code)]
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
