use super::patterns::skip_inline_spaces;

pub(super) fn match_uuid(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 36 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 36];
    let valid = seg[0..8].iter().all(u8::is_ascii_hexdigit)
        && seg[8] == b'-'
        && seg[9..13].iter().all(u8::is_ascii_hexdigit)
        && seg[13] == b'-'
        && seg[14..18].iter().all(u8::is_ascii_hexdigit)
        && seg[18] == b'-'
        && seg[19..23].iter().all(u8::is_ascii_hexdigit)
        && seg[23] == b'-'
        && seg[24..36].iter().all(u8::is_ascii_hexdigit);
    if !valid {
        return None;
    }
    if bytes.get(start + 36).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 36)
}

pub(super) fn match_payment_processor_id(s: &str, start: usize) -> Option<usize> {
    const PREFIXES: &[&str] = &[
        "in_", "cus_", "pi_", "pm_", "ch_", "sub_", "cs_", "py_", "re_",
    ];
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        return None;
    }
    let tail = &s[start..];
    for prefix in PREFIXES {
        if let Some(after_prefix) = tail.strip_prefix(prefix) {
            let mut offset = prefix.len();
            if *prefix == "cs_"
                && (after_prefix.starts_with("test_") || after_prefix.starts_with("live_"))
            {
                offset += 5;
            }
            let body_start = offset;
            let mut p = offset;
            let mut has_digit = false;
            let mut has_upper = false;
            let mut has_lower = false;
            while p < tail.len() && tail.as_bytes()[p].is_ascii_alphanumeric() {
                let b = tail.as_bytes()[p];
                if b.is_ascii_digit() {
                    has_digit = true;
                } else if b.is_ascii_uppercase() {
                    has_upper = true;
                } else if b.is_ascii_lowercase() {
                    has_lower = true;
                }
                p += 1;
            }
            let body_len = p - body_start;
            let is_mixed_case = has_upper && has_lower;
            let trailing_underscore = tail.as_bytes().get(p) == Some(&b'_');
            if body_len >= 8
                && (!trailing_underscore || has_digit)
                && (has_digit || (is_mixed_case && body_len >= 12))
            {
                return Some(start + p);
            }
        }
    }
    None
}

pub(super) fn match_cn_resident_id(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 18 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 18];
    if !seg[..17].iter().all(u8::is_ascii_digit) {
        return None;
    }
    if !(seg[17].is_ascii_digit() || matches!(seg[17], b'X' | b'x')) {
        return None;
    }
    if bytes.get(start + 18).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 18)
}

fn is_uscc_char(b: u8) -> bool {
    b.is_ascii_digit()
        || matches!(
            b,
            b'A'..=b'H' | b'J'..=b'N' | b'P'..=b'R' | b'T' | b'U' | b'W'..=b'Y'
        )
}

pub(super) fn match_cn_uscc(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    if start + 18 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 18];
    if !(is_uscc_char(seg[0])
        && is_uscc_char(seg[1])
        && seg[2..8].iter().all(u8::is_ascii_digit)
        && seg[8..18].iter().copied().all(is_uscc_char))
    {
        return None;
    }
    if bytes.get(start + 18).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(start + 18)
}

pub(super) fn match_eu_vat(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let tail = bytes.get(start..)?;
    if tail.len() < 10 {
        return None;
    }
    let is_up_num = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
    let len = match [tail[0], tail[1]] {
        // DE\d{9}
        [b'D', b'E'] if tail.len() >= 11 && tail[2..11].iter().all(u8::is_ascii_digit) => Some(11),
        // FR[A-Z0-9]{2}\d{9}
        [b'F', b'R']
            if tail.len() >= 13
                && is_up_num(tail[2])
                && is_up_num(tail[3])
                && tail[4..13].iter().all(u8::is_ascii_digit) =>
        {
            Some(13)
        }
        // GB\d{12} or GB\d{9}
        [b'G', b'B'] if tail.len() >= 14 && tail[2..14].iter().all(u8::is_ascii_digit) => Some(14),
        [b'G', b'B'] if tail.len() >= 11 && tail[2..11].iter().all(u8::is_ascii_digit) => Some(11),
        // IE\d[A-Z0-9]\d{5}[A-Z]{1,2}
        [b'I', b'E']
            if tail.len() >= 10
                && tail[2].is_ascii_digit()
                && is_up_num(tail[3])
                && tail[4..9].iter().all(u8::is_ascii_digit)
                && tail[9].is_ascii_uppercase() =>
        {
            if tail.get(10).is_some_and(u8::is_ascii_uppercase) {
                Some(11)
            } else {
                Some(10)
            }
        }
        // NL\d{9}B\d{2}
        [b'N', b'L']
            if tail.len() >= 14
                && tail[2..11].iter().all(u8::is_ascii_digit)
                && tail[11] == b'B'
                && tail[12..14].iter().all(u8::is_ascii_digit) =>
        {
            Some(14)
        }
        // ES[A-Z0-9]\d{7}[A-Z0-9]
        [b'E', b'S']
            if tail.len() >= 11
                && is_up_num(tail[2])
                && tail[3..10].iter().all(u8::is_ascii_digit)
                && is_up_num(tail[10]) =>
        {
            Some(11)
        }
        // IT\d{11}
        [b'I', b'T'] if tail.len() >= 13 && tail[2..13].iter().all(u8::is_ascii_digit) => Some(13),
        _ => None,
    }?;
    let end = start + len;
    if bytes.get(end).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(end)
}

pub(super) fn match_us_ssn(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric() || matches!(bytes[start - 1], b'-' | b'.'))
    {
        return None;
    }
    if start + 11 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 11];
    if !(seg[0..3].iter().all(u8::is_ascii_digit)
        && seg[3] == b'-'
        && seg[4..6].iter().all(u8::is_ascii_digit)
        && seg[6] == b'-'
        && seg[7..11].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = start + 11;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || bytes[end] == b'-'
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    Some(end)
}

pub(super) fn match_us_ein(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric() || matches!(bytes[start - 1], b'-' | b'.'))
    {
        return None;
    }
    if start + 10 > bytes.len() {
        return None;
    }
    let seg = &bytes[start..start + 10];
    if !(seg[0..2].iter().all(u8::is_ascii_digit)
        && seg[2] == b'-'
        && seg[3..10].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = start + 10;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || bytes[end] == b'-'
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if !has_ein_context(s, start, end) {
        return None;
    }
    Some(end)
}

fn has_ein_context(s: &str, start: usize, end: usize) -> bool {
    let mut win_start = start.saturating_sub(48);
    while win_start > 0 && !s.is_char_boundary(win_start) {
        win_start -= 1;
    }
    let mut win_end = (end + 24).min(s.len());
    while win_end < s.len() && !s.is_char_boundary(win_end) {
        win_end += 1;
    }
    let window = s[win_start..win_end].to_ascii_lowercase();
    window.contains("tax")
        || window.contains("fein")
        || window.contains("employer")
        || window.contains("federal")
        || window.contains("税")
        || contains_ascii_word(&window, "ein")
        || contains_ascii_word(&window, "tin")
        || contains_ascii_word(&window, "irs")
}

fn contains_ascii_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = haystack[pos..].find(word) {
        let abs = pos + rel;
        let end = abs + word.len();
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphabetic();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphabetic();
        if before_ok && after_ok {
            return true;
        }
        pos = end;
    }
    false
}

pub(super) fn match_last4_card_ref(s: &str, start: usize) -> Option<(&str, &str, usize)> {
    let bytes = s.as_bytes();
    let tail = &s[start..];

    // 1. English last-4 references (word boundary before start)
    if start == 0 || !bytes[start - 1].is_ascii_alphanumeric() {
        const EN_PREFIXES: &[&str] = &["ending in", "ends in", "last 4 digits", "last 4 digit"];
        for prefix in EN_PREFIXES {
            if tail.len() > prefix.len() + 4
                && tail.is_char_boundary(prefix.len())
                && tail[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                let mut p = prefix.len();
                let mut had_colon = false;
                if tail.as_bytes().get(p) == Some(&b':') {
                    p += 1;
                    had_colon = true;
                }
                let ws_start = p;
                p = skip_inline_spaces(tail, p);
                if (p > ws_start || had_colon)
                    && p + 4 <= tail.len()
                    && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                    && !tail
                        .as_bytes()
                        .get(p + 4)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
                }
            }
        }
    }

    // 2. Chinese last-4 references (`卡号尾号`, `尾号`)
    const CJK_PREFIXES: &[&str] = &["卡号尾号", "尾号"];
    for prefix in CJK_PREFIXES {
        if tail.starts_with(prefix) {
            let mut p = prefix.len();
            if let Some(ch @ (':' | '：')) = tail[p..].chars().next() {
                p += ch.len_utf8();
            }
            p = skip_inline_spaces(tail, p);
            if p + 4 <= tail.len()
                && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                && !tail
                    .as_bytes()
                    .get(p + 4)
                    .is_some_and(u8::is_ascii_alphanumeric)
            {
                return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
            }
        }
    }

    // 3. Card network / bank brand + separator + last 4 digits (`Mastercard-4321`, `Visa 9876`, `银联-1234`)
    if start == 0 || !bytes[start - 1].is_ascii_alphanumeric() {
        const BRAND_PREFIXES: &[&str] = &[
            "american express",
            "mastercard",
            "master card",
            "unionpay",
            "discover",
            "diners club",
            "diners",
            "visa",
            "amex",
            "jcb",
            "银联",
            "信用卡",
            "借记卡",
        ];
        for brand in BRAND_PREFIXES {
            let matched = if brand.is_ascii() {
                tail.len() > brand.len() + 4
                    && tail.is_char_boundary(brand.len())
                    && tail[..brand.len()].eq_ignore_ascii_case(brand)
            } else {
                tail.starts_with(brand)
            };
            if matched {
                let mut p = brand.len();
                let mut has_sep = false;
                while p < tail.len() {
                    let ch = tail[p..].chars().next().unwrap();
                    if matches!(ch, '-' | '–' | ':' | '：' | ' ' | '\t' | '\u{00A0}' | '*' | '•' | '＊')
                    {
                        has_sep = true;
                        p += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if has_sep
                    && p + 4 <= tail.len()
                    && tail.as_bytes()[p..p + 4].iter().all(u8::is_ascii_digit)
                    && !tail
                        .as_bytes()
                        .get(p + 4)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    return Some((&tail[..p], &tail[p..p + 4], start + p + 4));
                }
            }
        }
    }

    None
}

pub(super) fn match_prefixed_code(s: &str, start: usize) -> Option<usize> {
    const PREFIXES: &[&str] = &[
        "INV", "ORD", "SUB", "TXN", "REF", "REC", "SYN", "ACCT", "CUST", "PO", "BILL", "CH",
        "INVOICE", "SOP", "GPA",
    ];
    let bytes = s.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let tail = &s[start..];
    for prefix in PREFIXES {
        let allow_dot = matches!(*prefix, "SOP" | "GPA");
        if tail.len() > prefix.len() + 2
            && tail.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
            && (matches!(tail.as_bytes()[prefix.len()], b'-' | b'_' | b'#')
                || (allow_dot && tail.as_bytes()[prefix.len()] == b'.'))
        {
            let mut p = prefix.len() + 1;
            let body_start = p;
            let mut has_digit = false;
            while p < tail.len()
                && (tail.as_bytes()[p].is_ascii_alphanumeric()
                    || matches!(tail.as_bytes()[p], b'-' | b'_')
                    || (allow_dot && tail.as_bytes()[p] == b'.'))
            {
                if tail.as_bytes()[p].is_ascii_digit() {
                    has_digit = true;
                }
                p += 1;
            }
            if p - body_start >= 3 && has_digit {
                return Some(start + p);
            }
        }
    }
    None
}

pub(super) fn match_masked_card(s: &str, start: usize) -> Option<usize> {
    let tail = &s[start..];
    if !(tail.starts_with("****")
        || tail.starts_with("••••")
        || tail.starts_with("＊＊＊＊")
        || tail.starts_with("XXXX"))
    {
        return None;
    }
    let mut p = 0usize;
    let mut digits = 0usize;
    for (idx, ch) in tail.char_indices() {
        if matches!(ch, '*' | '•' | '＊' | 'X' | 'x' | '-' | ' ') {
            p = idx + ch.len_utf8();
        } else if ch.is_ascii_digit() {
            digits += 1;
            p = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    while p > 0 && matches!(tail.as_bytes()[p - 1], b' ' | b'-') {
        p -= 1;
    }
    if digits >= 4 {
        Some(start + p)
    } else {
        None
    }
}

pub(super) fn match_mid_masked_card_or_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'*') {
        return None;
    }
    let tail = &s[start..];
    let mut p = 0usize;

    // Optional international prefix like `+86 ` before `138****8000`
    if bytes[start] == b'+' {
        p += 1;
        let cc_start = p;
        while p < tail.len() && tail.as_bytes()[p].is_ascii_digit() {
            p += 1;
        }
        if !(1..=3).contains(&(p - cc_start)) {
            return None;
        }
        if matches!(tail.as_bytes().get(p), Some(b' ' | b'-')) {
            p += 1;
        } else {
            return None;
        }
    }

    // Leading digits (e.g., `138`, `6222`, `4111 11`)
    let mut lead_digits = 0usize;
    while p < tail.len() {
        let b = tail.as_bytes()[p];
        if b.is_ascii_digit() {
            lead_digits += 1;
            p += 1;
        } else if matches!(b, b' ' | b'-')
            && lead_digits >= 2
            && tail.as_bytes().get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            p += 1;
        } else {
            break;
        }
    }
    if !(2..=8).contains(&lead_digits) {
        return None;
    }

    // Optional single space or hyphen between leading digits and mask
    if matches!(tail.as_bytes().get(p), Some(b' ' | b'-')) {
        p += 1;
    }

    // Mask run: >= 3 mask chars (`*`, `•`, `＊`, `X`, `x`) with optional internal spaces/hyphens
    let mut mask_chars = 0usize;
    let mut mask_end = p;
    while p < tail.len() {
        let ch = tail[p..].chars().next()?;
        if matches!(ch, '*' | '•' | '＊' | 'X' | 'x') {
            mask_chars += 1;
            p += ch.len_utf8();
            mask_end = p;
        } else if matches!(ch, ' ' | '-') && mask_chars > 0 {
            p += 1;
        } else {
            break;
        }
    }
    if mask_chars < 3 || p > mask_end + 1 {
        return None;
    }

    // Trailing digits (e.g., `1234`, `8000`)
    let mut trail_digits = 0usize;
    while p < tail.len() && tail.as_bytes()[p].is_ascii_digit() {
        trail_digits += 1;
        p += 1;
    }
    if !(4..=6).contains(&trail_digits) {
        return None;
    }

    if p < tail.len() && (tail.as_bytes()[p].is_ascii_alphanumeric() || tail.as_bytes()[p] == b'*')
    {
        return None;
    }
    Some(start + p)
}

pub(super) fn match_parenthesized_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut p = start;
    let mut total_digits = 0usize;

    // Optional `+CC ` or `+CC-` country code prefix before `(`
    if bytes[p] == b'+' {
        p += 1;
        let cc_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        let cc_len = p - cc_start;
        if !(1..=3).contains(&cc_len) {
            return None;
        }
        total_digits += cc_len;
        if matches!(bytes.get(p), Some(b' ' | b'-')) {
            p += 1;
        }
    }

    if bytes.get(p) != Some(&b'(') {
        return None;
    }
    p += 1;
    let area_start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    let area_len = p - area_start;
    if !(2..=4).contains(&area_len) || bytes.get(p) != Some(&b')') {
        return None;
    }
    total_digits += area_len;
    p += 1;

    if matches!(bytes.get(p), Some(b' ' | b'-' | b'.')) {
        p += 1;
    }
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }

    let mut sub_digits = 0usize;
    let mut last_digit_end = p;
    while p < bytes.len() {
        if bytes[p].is_ascii_digit() {
            sub_digits += 1;
            total_digits += 1;
            p += 1;
            last_digit_end = p;
        } else if matches!(bytes[p], b'-' | b' ' | b'.')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            p += 1;
        } else {
            break;
        }
    }

    if last_digit_end < bytes.len()
        && (bytes[last_digit_end].is_ascii_alphanumeric()
            || (bytes[last_digit_end] == b'.'
                && bytes
                    .get(last_digit_end + 1)
                    .is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if total_digits >= 10 && sub_digits >= 6 {
        Some(last_digit_end)
    } else {
        None
    }
}

pub(super) fn match_dotted_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut p = start;
    if bytes[p] == b'+' {
        p += 1;
        let cc_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if !(1..=3).contains(&(p - cc_start)) || bytes.get(p) != Some(&b'.') {
            return None;
        }
        p += 1;
    } else if bytes[p] == b'1' && bytes.get(p + 1) == Some(&b'.') {
        p += 2;
    }

    if p + 12 > bytes.len() {
        return None;
    }
    if !(bytes[p..p + 3].iter().all(u8::is_ascii_digit)
        && bytes[p + 3] == b'.'
        && bytes[p + 4..p + 7].iter().all(u8::is_ascii_digit)
        && bytes[p + 7] == b'.'
        && bytes[p + 8..p + 12].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let end = p + 12;
    if end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || (bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    Some(end)
}

pub(super) fn match_long_number_or_phone(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric()
            || bytes[start - 1] == b'.'
            || (bytes[start - 1] == b'-' && start >= 2 && bytes[start - 2].is_ascii_digit()))
    {
        return None;
    }
    let has_plus = bytes[start] == b'+';
    if !has_plus && !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut p = if has_plus { start + 1 } else { start };
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut digits = 0usize;
    let mut last_digit_end = p;
    let mut sep_count = 0usize;
    while p < bytes.len() {
        if bytes[p].is_ascii_digit() {
            digits += 1;
            p += 1;
            last_digit_end = p;
        } else if matches!(bytes[p], b'-' | b' ')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            sep_count += 1;
            p += 1;
        } else {
            break;
        }
    }
    if last_digit_end < bytes.len()
        && (bytes[last_digit_end].is_ascii_alphanumeric()
            || (bytes[last_digit_end] == b'.'
                && bytes
                    .get(last_digit_end + 1)
                    .is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    if (sep_count == 0 && digits >= 6)
        || (sep_count > 0 && digits >= 10)
        || (has_plus && digits >= 8)
    {
        // Guard against 6/8-digit CSS hex colors like `color: #333333;`
        if sep_count == 0 && matches!(digits, 6 | 8) && start > 0 && bytes[start - 1] == b'#' {
            let mut ctx_start = start.saturating_sub(32);
            while ctx_start > 0 && !s.is_char_boundary(ctx_start) {
                ctx_start -= 1;
            }
            let ctx = s[ctx_start..start - 1].to_ascii_lowercase();
            if ctx.contains("color")
                || ctx.contains("background")
                || ctx.contains("border")
                || ctx.contains("fill")
                || ctx.contains("stroke")
            {
                return None;
            }
        }
        Some(last_digit_end)
    } else {
        None
    }
}
