use super::text::{strip_label_ascii, strip_label_zh};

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

pub(super) fn extract_date_from_title_or_subject(raw: &str) -> Option<String> {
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

pub(super) fn find_date_in_str(s: &str) -> Option<String> {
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

pub(super) fn is_future_or_renewal_date_line(line: &str) -> bool {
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

pub(super) fn approx_days_between(start: &str, end: &str) -> Option<i64> {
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
