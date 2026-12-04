use super::dates::parse_date_token;
use super::money::{
    count_distinct_money_tokens, find_money_in_str_with_options, split_prefix_before_money,
    try_parse_money_at,
};
use super::text::{collapse_cjk_spaces, strip_label_ascii, strip_label_zh};
use super::types::RealLine;

pub(super) fn document_has_nonzero_amount_due(
    lines: &[RealLine],
    yen_currency: &'static str,
) -> bool {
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
pub(super) fn match_inline_money_paid_on(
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

pub(super) fn match_explicit_paid_amount(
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

pub(super) fn match_total_amount(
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
