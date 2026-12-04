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
pub(super) fn collapse_cjk_spaces(s: &str) -> String {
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

pub(super) fn contains_ascii_word(haystack_lower: &str, word_lower: &str) -> bool {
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

pub(super) fn strip_label_ascii<'a>(line: &'a str, label: &str) -> Option<&'a str> {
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
pub(super) fn strip_label_ascii_kv<'a>(line: &'a str, label: &str) -> Option<&'a str> {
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

pub(super) fn strip_prefix_ignore_ascii_case<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    if line.len() < label.len() || !line.is_char_boundary(label.len()) {
        return None;
    }
    if line[..label.len()].eq_ignore_ascii_case(label) {
        Some(&line[label.len()..])
    } else {
        None
    }
}

pub(super) fn strip_label_zh<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let rest = strip_prefix_ignore_ascii_case(line, label)?;
    Some(rest.trim_start_matches([':', '：', ' ', '\t', '（', '(', '）', ')']))
}

pub(super) fn strip_label_zh_delimited<'a>(line: &'a str, label: &str) -> Option<&'a str> {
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

pub(super) fn strip_label_zh_strict_colon<'a>(line: &'a str, label: &str) -> Option<&'a str> {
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

pub(super) fn is_implicit_footer_marker(line: &str) -> bool {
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

pub(super) fn clean_hint_value(s: &str) -> String {
    let trimmed = s.trim();
    let max_chars = 80;
    let out: String = trimmed.chars().take(max_chars).collect();
    out.trim().to_string()
}
