use std::collections::BTreeSet;

use super::text::contains_ascii_word;
use super::types::SUPPORTED_CURRENCIES;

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

pub(super) fn infer_yen_currency(joined_lower: &str, joined_raw: &str) -> &'static str {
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

pub(super) fn count_distinct_money_tokens(s: &str, yen_currency: &'static str) -> usize {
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

pub fn find_money_in_str(s: &str) -> Option<(&'static str, String)> {
    find_money_in_str_with_options(s, None, "CNY")
}

pub(super) fn find_money_in_str_with_options(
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

pub(super) const CURRENCY_SYMBOLS: &[(&str, &str)] = &[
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

pub(super) fn try_parse_money_at(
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

pub(super) fn leading_iso_currency(s: &str) -> Option<&'static str> {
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

pub(super) fn strip_leading_iso_currency(s: &str) -> Option<(&'static str, &str)> {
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

pub(super) fn take_number_prefix(s: &str) -> Option<(&str, &str)> {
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

pub(super) fn find_all_money_tokens_in_str(
    s: &str,
    yen_currency: &'static str,
) -> Vec<(usize, &'static str, String)> {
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

pub(super) fn is_pure_money_or_qty(v: &str, yen_currency: &'static str) -> bool {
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

pub(super) fn split_prefix_before_money<'a>(
    line: &'a str,
    yen_currency: &'static str,
) -> Option<&'a str> {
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
