pub(super) fn skip_placeholder(s: &str, start: usize) -> Option<usize> {
    if !s.as_bytes().get(start).is_some_and(|&b| b == b'[') {
        return None;
    }
    let tail = &s[start..];
    if !(tail.starts_with("[REDACTED_")
        || tail.starts_with("[AMOUNT_")
        || tail.starts_with("[DATE_")
        || tail.starts_with("[STRIPPED_"))
    {
        return None;
    }
    let end_rel = tail.find(']')?;
    Some(start + end_rel + 1)
}

pub(super) fn is_only_placeholders(s: &str) -> bool {
    let mut i = 0;
    let bytes = s.as_bytes();
    let mut saw_any = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if let Some(end) = skip_placeholder(s, i) {
            saw_any = true;
            i = end;
            continue;
        }
        return false;
    }
    saw_any
}

pub(super) fn replace_case_insensitive(
    input: &str,
    needle: &str,
    mut make_replacement: impl FnMut(&str) -> String,
) -> String {
    let lower_in = input.to_lowercase();
    let lower_needle = needle.to_lowercase();
    if lower_needle.is_empty() {
        return input.to_string();
    }
    // Map lowercase char indices back to original char boundaries safely for Unicode
    let in_chars: Vec<(usize, char)> = input.char_indices().collect();
    let needle_chars: Vec<char> = lower_needle.chars().collect();
    if needle_chars.is_empty() || in_chars.len() < needle_chars.len() {
        return input.to_string();
    }
    // Fast ASCII path when both are ASCII
    if input.is_ascii() && needle.is_ascii() {
        let mut out = String::with_capacity(input.len());
        let mut pos = 0usize;
        while let Some(rel) = lower_in[pos..].find(&lower_needle) {
            let abs = pos + rel;
            out.push_str(&input[pos..abs]);
            let end = abs + lower_needle.len();
            out.push_str(&make_replacement(&input[abs..end]));
            pos = end;
        }
        out.push_str(&input[pos..]);
        return out;
    }
    // General Unicode-safe case-insensitive scan
    let lower_chars: Vec<char> = input
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut out = String::with_capacity(input.len());
    let mut ci = 0usize;
    let n_len = needle_chars.len();
    while ci < in_chars.len() {
        if ci + n_len <= lower_chars.len() && lower_chars[ci..ci + n_len] == needle_chars[..] {
            let byte_start = in_chars[ci].0;
            let byte_end = if ci + n_len < in_chars.len() {
                in_chars[ci + n_len].0
            } else {
                input.len()
            };
            out.push_str(&make_replacement(&input[byte_start..byte_end]));
            ci += n_len;
        } else {
            out.push(in_chars[ci].1);
            ci += 1;
        }
    }
    out
}

const ASCII_SENSITIVE_LABELS: &[&str] = &[
    "billing address",
    "billing name",
    "account holder",
    "account email",
    "account name",
    "account id",
    "apple account",
    "your account",
    "customer email",
    "customer name",
    "payment method",
    "card ending in",
    "card ending",
    "cardholder",
    "billed to",
    "bill to",
    "ship to",
    "full name",
    "subscriber",
    "recipient",
    "telephone",
    "customer",
    "username",
    "member id",
    "user id",
    "account",
    "address",
    "street",
    "mobile",
    "tax id",
    "vat id",
    "email",
    "phone",
    "name",
    "city",
    "vat",
    "gst",
    "tin",
];

const CJK_SENSITIVE_LABELS: &[&str] = &[
    "购买方名称",
    "购方名称",
    "买方名称",
    "发票抬头",
    "抬头",
    "名称",
    "纳税人识别号",
    "税号",
    "统一社会信用代码",
    "地址、电话",
    "地址电话",
    "开户行及账号",
    "开户银行",
    "银行账号",
    "开票人",
    "收款人",
    "复核",
    "复核人",
    "身份证号",
    "身份证号码",
    "发票代码",
    "发票号码",
    "校验码",
    "机器编号",
    "订单号",
    "订单编号",
    "交易单号",
    "商户单号",
    "商家订单号",
    "流水号",
    "客户姓名",
    "账单地址",
    "付款方式",
    "收件人",
    "微信昵称",
    "微信号",
    "支付宝账户",
    "支付宝账号",
    "导出账户",
    "导出账号",
    "对方账号",
    "您的账号",
    "你的账号",
    "昵称",
    "姓名",
    "账户",
    "账号",
    "地址",
    "电话",
    "手机",
    "邮箱",
    "卡号",
];

pub(super) fn is_sensitive_label_raw(raw_label: &str) -> bool {
    let trimmed = raw_label.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().all(|c| c.is_ascii() || c.is_whitespace()) {
        let mut norm = String::with_capacity(trimmed.len());
        let mut prev_ws = false;
        for ch in trimmed.chars() {
            if ch.is_whitespace() {
                if !prev_ws {
                    norm.push(' ');
                    prev_ws = true;
                }
            } else {
                norm.push(ch.to_ascii_lowercase());
                prev_ws = false;
            }
        }
        return ASCII_SENSITIVE_LABELS.contains(&norm.as_str());
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    CJK_SENSITIVE_LABELS.contains(&compact.as_str())
}

pub(super) fn is_sensitive_label(cell_text: &str) -> bool {
    let stripped = cell_text
        .trim()
        .trim_end_matches(|c: char| matches!(c, ':' | '：') || c.is_whitespace());
    is_sensitive_label_raw(stripped)
}

pub(super) fn skip_inline_spaces(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if matches!(ch, ' ' | '\t' | '\u{00A0}' | '\u{3000}') {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

pub(super) fn match_url(s: &str, start: usize) -> Option<usize> {
    let tail = &s[start..];
    let lower = tail.to_ascii_lowercase();
    let matched_scheme = lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
        || (lower.starts_with("www.")
            && (start == 0 || !s.as_bytes()[start - 1].is_ascii_alphanumeric()));
    if !matched_scheme {
        return None;
    }
    let mut end = start;
    for (rel, ch) in tail.char_indices() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']') {
            break;
        }
        end = start + rel + ch.len_utf8();
    }
    while end > start && matches!(s.as_bytes()[end - 1], b'.' | b',' | b';' | b':') {
        end -= 1;
    }
    if end > start + 4 {
        Some(end)
    } else {
        None
    }
}

pub(super) fn match_ipv4(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut i = start;
    for part in 0..4 {
        let d_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == d_start || i - d_start > 3 {
            return None;
        }
        let val: u16 = s[d_start..i].parse().ok()?;
        if val > 255 {
            return None;
        }
        if part < 3 {
            if bytes.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.') {
        return None;
    }
    Some(i)
}

pub(super) fn match_email(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if start > 0 && is_email_local(bytes[start - 1]) {
        return None;
    }
    if !is_email_local_start(bytes[start]) {
        return None;
    }
    let mut i = start;
    while i < bytes.len() && is_email_local(bytes[i]) {
        i += 1;
    }
    if i == start || bytes.get(i) != Some(&b'@') {
        return None;
    }
    i += 1;
    let dom_start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'-')) {
        i += 1;
    }
    while i > dom_start && bytes[i - 1] == b'.' {
        i -= 1;
    }
    let domain = &s[dom_start..i];
    let dot = domain.rfind('.')?;
    let tld = &domain[dot + 1..];
    if dot == 0 || tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(i)
}

fn is_email_local_start(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'*')
}

fn is_email_local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-' | b'*')
}

pub(super) fn match_date(s: &str, start: usize) -> Option<(usize, &'static str)> {
    const MONTHS: &[&str] = &[
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "jan",
        "feb",
        "mar",
        "apr",
        "jun",
        "jul",
        "aug",
        "sep",
        "sept",
        "oct",
        "nov",
        "dec",
    ];

    let bytes = s.as_bytes();
    let prev_alnum = start > 0 && bytes[start - 1].is_ascii_alphanumeric();
    if prev_alnum {
        return None;
    }

    // 1. ISO / dotted: YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD
    if start + 10 <= bytes.len()
        && bytes[start..start + 4].iter().all(u8::is_ascii_digit)
        && matches!(bytes[start + 4], b'-' | b'/' | b'.')
        && bytes[start + 5..start + 7].iter().all(u8::is_ascii_digit)
        && bytes[start + 7] == bytes[start + 4]
        && bytes[start + 8..start + 10].iter().all(u8::is_ascii_digit)
        && !bytes.get(start + 10).is_some_and(u8::is_ascii_alphanumeric)
    {
        let sep = bytes[start + 4];
        let dot_boundary_bad = sep == b'.'
            && ((start > 0 && bytes[start - 1] == b'.')
                || (bytes.get(start + 10) == Some(&b'.')
                    && bytes.get(start + 11).is_some_and(u8::is_ascii_digit)));
        if !dot_boundary_bad {
            if let (Ok(year), Ok(month), Ok(day)) = (
                s[start..start + 4].parse::<u16>(),
                s[start + 5..start + 7].parse::<u8>(),
                s[start + 8..start + 10].parse::<u8>(),
            ) {
                if (1900..=2100).contains(&year)
                    && (1..=12).contains(&month)
                    && (1..=31).contains(&day)
                {
                    return Some((start + 10, "ISO"));
                }
            }
        }
    }

    // 2. Chinese YYYY年MM月DD日
    if start + 4 <= bytes.len() && bytes[start..start + 4].iter().all(u8::is_ascii_digit) {
        let rest = &s[start + 4..];
        if let Some(after_y) = rest.strip_prefix('年') {
            let m_len = after_y.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=2).contains(&m_len) {
                if let Some(after_m) = after_y[m_len..].strip_prefix('月') {
                    let d_len = after_m.bytes().take_while(u8::is_ascii_digit).count();
                    if (1..=2).contains(&d_len) {
                        if let Some(after_d) = after_m[d_len..].strip_prefix('日') {
                            if let (Ok(year), Ok(month), Ok(day)) = (
                                s[start..start + 4].parse::<u16>(),
                                after_y[..m_len].parse::<u8>(),
                                after_m[..d_len].parse::<u8>(),
                            ) {
                                if (1900..=2100).contains(&year)
                                    && (1..=12).contains(&month)
                                    && (1..=31).contains(&day)
                                {
                                    let consumed = s.len() - start - after_d.len();
                                    return Some((start + consumed, "CJK"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Slash MM/DD/YYYY or DD/MM/YYYY
    if start + 8 <= bytes.len() && bytes[start].is_ascii_digit() {
        let mut p = start;
        let a_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if (1..=2).contains(&(p - a_start)) && bytes.get(p) == Some(&b'/') {
            p += 1;
            let b_start = p;
            while p < bytes.len() && bytes[p].is_ascii_digit() {
                p += 1;
            }
            if (1..=2).contains(&(p - b_start)) && bytes.get(p) == Some(&b'/') {
                p += 1;
                let y_start = p;
                while p < bytes.len() && bytes[p].is_ascii_digit() {
                    p += 1;
                }
                if p - y_start == 4 && !bytes.get(p).is_some_and(u8::is_ascii_alphanumeric) {
                    if let (Ok(a), Ok(b), Ok(year)) = (
                        s[a_start..b_start - 1].parse::<u8>(),
                        s[b_start..y_start - 1].parse::<u8>(),
                        s[y_start..p].parse::<u16>(),
                    ) {
                        if (1900..=2100).contains(&year)
                            && (1..=31).contains(&a)
                            && (1..=31).contains(&b)
                            && (a <= 12 || b <= 12)
                        {
                            return Some((p, "SLASH"));
                        }
                    }
                }
            }
        }
    }

    let tail = &s[start..];

    // 4. English text date: `DD Mon YYYY` / `DD Month YYYY` (e.g., `15 Oct 2026`, `3 November 2026`)
    if tail.as_bytes()[0].is_ascii_digit() {
        let mut p = 0usize;
        while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
            p += 1;
        }
        if (1..=2).contains(&p) {
            if let Ok(day) = tail[..p].parse::<u8>() {
                if (1..=31).contains(&day) {
                    if tail.len() >= p + 2 {
                        let ord = &tail.as_bytes()[p..p + 2];
                        if ord.eq_ignore_ascii_case(b"st")
                            || ord.eq_ignore_ascii_case(b"nd")
                            || ord.eq_ignore_ascii_case(b"rd")
                            || ord.eq_ignore_ascii_case(b"th")
                        {
                            p += 2;
                        }
                    }
                    let ws1 = p;
                    p = skip_inline_spaces(tail, p);
                    if p > ws1 {
                        let m_start = p;
                        while tail.as_bytes().get(p).is_some_and(u8::is_ascii_alphabetic) {
                            p += 1;
                        }
                        if p > m_start {
                            let word = tail[m_start..p].to_ascii_lowercase();
                            if MONTHS.contains(&word.as_str()) {
                                if matches!(tail.as_bytes().get(p), Some(b'.' | b',')) {
                                    p += 1;
                                }
                                let ws2 = p;
                                p = skip_inline_spaces(tail, p);
                                if p > ws2 {
                                    let y_start = p;
                                    while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                                        p += 1;
                                    }
                                    if p - y_start == 4
                                        && !tail
                                            .as_bytes()
                                            .get(p)
                                            .is_some_and(u8::is_ascii_alphanumeric)
                                    {
                                        if let Ok(year) = tail[y_start..p].parse::<u16>() {
                                            if (1900..=2100).contains(&year) {
                                                return Some((start + p, "TEXT"));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 5. English text date: `Sep 01, 2026` / `September 1, 2026`
    if tail.as_bytes()[0].is_ascii_alphabetic() {
        let word_len = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
        let word = tail[..word_len].to_ascii_lowercase();
        if MONTHS.contains(&word.as_str()) {
            let mut p = word_len;
            if tail.as_bytes().get(p) == Some(&b'.') {
                p += 1;
            }
            let ws1 = p;
            p = skip_inline_spaces(tail, p);
            if p > ws1 {
                let d_start = p;
                while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                    p += 1;
                }
                if (1..=2).contains(&(p - d_start)) {
                    if let Ok(day) = tail[d_start..p].parse::<u8>() {
                        if (1..=31).contains(&day) {
                            if tail.len() >= p + 2 {
                                let ord = &tail.as_bytes()[p..p + 2];
                                if ord.eq_ignore_ascii_case(b"st")
                                    || ord.eq_ignore_ascii_case(b"nd")
                                    || ord.eq_ignore_ascii_case(b"rd")
                                    || ord.eq_ignore_ascii_case(b"th")
                                {
                                    p += 2;
                                }
                            }
                            if tail.as_bytes().get(p) == Some(&b',') {
                                p += 1;
                            }
                            let ws2 = p;
                            p = skip_inline_spaces(tail, p);
                            if p > ws2 {
                                let y_start = p;
                                while tail.as_bytes().get(p).is_some_and(u8::is_ascii_digit) {
                                    p += 1;
                                }
                                if p - y_start == 4
                                    && !tail
                                        .as_bytes()
                                        .get(p)
                                        .is_some_and(u8::is_ascii_alphanumeric)
                                {
                                    if let Ok(year) = tail[y_start..p].parse::<u16>() {
                                        if (1900..=2100).contains(&year) {
                                            return Some((start + p, "TEXT"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub(super) fn match_currency_amount(s: &str, start: usize) -> Option<(&str, &str, &str, usize)> {
    const CODES: &[&str] = &[
        "USD", "EUR", "GBP", "JPY", "CNY", "RMB", "HKD", "CAD", "AUD", "SGD", "CHF", "TWD", "KRW",
        "TRY", "TL",
    ];
    const SYMBOLS: &[&str] = &[
        "US$", "HK$", "CA$", "AU$", "NT$", "$", "€", "£", "¥", "￥", "₩", "₺",
    ];
    const SUFFIX_SYMBOLS: &[&str] = &["元", "€", "$", "£", "¥", "￥", "₩", "₺"];

    let bytes = s.as_bytes();
    let prev_alnum = start > 0 && bytes[start - 1].is_ascii_alphanumeric();
    let tail = &s[start..];

    // 1. Currency code prefix: `USD 15.99` / `EUR -10.00`
    if !prev_alnum {
        for code in CODES {
            if tail.starts_with(code)
                && tail[code.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, ' ' | '\t' | '\u{00A0}'))
            {
                let p = skip_inline_spaces(tail, code.len());
                if let Some((num_end, num_slice)) = scan_money_number(&tail[p..]) {
                    if *code == "TRY" && !num_slice.contains('.') && !num_slice.contains(',') {
                        let rest = tail[p + num_end..].trim_start();
                        let wlen = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                        let w = rest[..wlen].to_ascii_lowercase();
                        if matches!(
                            w.as_str(),
                            "day"
                                | "days"
                                | "week"
                                | "weeks"
                                | "month"
                                | "months"
                                | "year"
                                | "years"
                                | "free"
                                | "for"
                        ) {
                            continue;
                        }
                    }
                    let prefix = &tail[..p];
                    return Some((prefix, num_slice, "", start + p + num_end));
                }
            }
        }
    }

    // 2. Currency symbol prefix: `$15.99`, `US$ 15.99`, `€10,00`
    if !prev_alnum {
        for sym in SYMBOLS {
            if tail.starts_with(sym) {
                let p = skip_inline_spaces(tail, sym.len());
                if let Some((num_end, num_slice)) = scan_money_number(&tail[p..]) {
                    let prefix = &tail[..p];
                    return Some((prefix, num_slice, "", start + p + num_end));
                }
            }
        }
    }

    // 3. Number + currency code/symbol suffix: `15.99 USD`, `98.00元`, `19,99 €`, `20.00 $`, `15.00 £`
    let valid_num_start = bytes[start].is_ascii_digit()
        || (matches!(bytes[start], b'+' | b'-')
            && bytes.get(start + 1).is_some_and(u8::is_ascii_digit));
    if !prev_alnum && valid_num_start {
        if let Some((num_end, num_slice)) = scan_money_number(tail) {
            let p = skip_inline_spaces(tail, num_end);
            if p > num_end {
                for code in CODES {
                    if tail[p..].starts_with(code)
                        && !tail
                            .as_bytes()
                            .get(p + code.len())
                            .is_some_and(u8::is_ascii_alphanumeric)
                    {
                        let suffix = &tail[num_end..p + code.len()];
                        return Some(("", num_slice, suffix, start + p + code.len()));
                    }
                }
            }
            for sym in SUFFIX_SYMBOLS {
                if tail[p..].starts_with(sym) {
                    let after_sym = p + sym.len();
                    // Avoid mistaking a prefix symbol of the next amount (e.g., `Item 1 $9.99`)
                    // for a suffix of the preceding number.
                    if *sym != "元"
                        && tail
                            .as_bytes()
                            .get(after_sym)
                            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-'))
                    {
                        continue;
                    }
                    let suffix = &tail[num_end..after_sym];
                    return Some(("", num_slice, suffix, start + after_sym));
                }
            }
        }
    }

    None
}

fn scan_money_number(tail: &str) -> Option<(usize, &str)> {
    let bytes = tail.as_bytes();
    let mut p = 0usize;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        p += 1;
    }
    let d_start = p;
    if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut had_comma = false;
    while p < bytes.len() && (bytes[p].is_ascii_digit() || bytes[p] == b',') {
        if bytes[p] == b',' {
            had_comma = true;
        }
        p += 1;
    }
    while p > d_start && bytes[p - 1] == b',' {
        p -= 1;
    }
    if bytes.get(p) == Some(&b'.') && bytes.get(p + 1).is_some_and(u8::is_ascii_digit) {
        p += 1;
        let frac_start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        let frac_len = p - frac_start;
        // European thousands + decimal comma: e.g. `1.234,56`
        if !had_comma
            && frac_len == 3
            && bytes.get(p) == Some(&b',')
            && bytes.get(p + 1).is_some_and(u8::is_ascii_digit)
        {
            let dec_start = p + 1;
            let mut q = dec_start;
            while q < bytes.len() && bytes[q].is_ascii_digit() {
                q += 1;
            }
            if (1..=2).contains(&(q - dec_start))
                && !bytes.get(q).is_some_and(u8::is_ascii_alphanumeric)
            {
                p = q;
            }
        }
    }
    if bytes.get(p).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some((p, &tail[..p]))
}
