use std::collections::BTreeSet;

use super::dates::approx_days_between;
use super::text::{contains_ascii_word, is_implicit_footer_marker};
use super::types::RealLine;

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

pub(super) fn infer_billing_cycle(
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
