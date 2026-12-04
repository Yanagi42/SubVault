use super::account::{first_email_token, is_free_webmail_domain};
use super::dates::{match_period_line, parse_date_token};
use super::money::{find_money_in_str, normalize_amount_text};
use super::plan_table::{looks_like_order_id, looks_like_table_header_row_text};
use super::text::clean_hint_value;
use super::types::RealLine;

pub(super) fn extract_sender_display_name(raw: &str) -> Option<String> {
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

pub(super) fn extract_vendor_from_title_or_heading(raw: &str) -> Option<String> {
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

pub(super) fn extract_vendor_before_bill_to(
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

pub(super) fn is_plausible_vendor(v: &str) -> bool {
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

pub(super) fn is_payment_processor_name(v: &str) -> bool {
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
