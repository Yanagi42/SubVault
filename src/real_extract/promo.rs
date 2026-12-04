use super::dates::find_date_in_str;
use super::money::find_all_money_tokens_in_str;
use super::text::{collapse_cjk_spaces, is_implicit_footer_marker, strip_prefix_ignore_ascii_case};
use super::types::{ExtractedPromoSchedule, RealLine};

fn convert_duration_to_cycles(n: u32, unit: &str, billing_cycle: Option<&str>) -> Option<u32> {
    if n == 0 || n > 120 {
        return None;
    }
    let cycles = match unit {
        "cycle" => n,
        "month" => match billing_cycle {
            None | Some("monthly") => n,
            Some("quarterly") if n % 3 == 0 => n / 3,
            Some("yearly") if n % 12 == 0 => n / 12,
            _ => return None,
        },
        "week" => match billing_cycle {
            None | Some("weekly") => n,
            _ => return None,
        },
        "year" => match billing_cycle {
            None | Some("yearly") => n,
            Some("monthly") => n.saturating_mul(12),
            Some("quarterly") => n.saturating_mul(4),
            _ => return None,
        },
        _ => return None,
    };
    if (1..=60).contains(&cycles) {
        Some(cycles)
    } else {
        None
    }
}

fn parse_en_count_prefix(s: &str) -> Option<(u32, &str)> {
    let s = s.trim_start();
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let n = s[..digit_len].parse::<u32>().ok()?;
        let rest = &s[digit_len..];
        if rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        return Some((n, rest));
    }
    let word_len = s.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if word_len == 0 {
        return None;
    }
    let word = s[..word_len].to_ascii_lowercase();
    let n = match word.as_str() {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        _ => return None,
    };
    Some((n, &s[word_len..]))
}

fn parse_en_duration_unit(s: &str) -> Option<&'static str> {
    let mut rest = s.trim_start_matches([' ', '\t', '-']);
    if let Some(after_billing) = strip_prefix_ignore_ascii_case(rest, "billing") {
        if after_billing
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_whitespace() || c == '-')
        {
            rest = after_billing.trim_start_matches([' ', '\t', '-']);
        }
    }
    let word_len = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if word_len == 0 {
        return None;
    }
    match rest[..word_len].to_ascii_lowercase().as_str() {
        "month" | "months" | "mo" | "mos" => Some("month"),
        "week" | "weeks" | "wk" | "wks" => Some("week"),
        "year" | "years" | "yr" | "yrs" => Some("year"),
        "cycle" | "cycles" => Some("cycle"),
        _ => None,
    }
}

fn parse_zh_count_prefix(s: &str) -> Option<(u32, &str)> {
    let s = s.trim_start();
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let n = s[..digit_len].parse::<u32>().ok()?;
        return Some((n, &s[digit_len..]));
    }
    const ZH_NUMS: &[(&str, u32)] = &[
        ("十二", 12),
        ("十一", 11),
        ("十", 10),
        ("九", 9),
        ("八", 8),
        ("七", 7),
        ("六", 6),
        ("五", 5),
        ("四", 4),
        ("三", 3),
        ("两", 2),
        ("二", 2),
        ("一", 1),
    ];
    for &(tok, n) in ZH_NUMS {
        if let Some(rest) = s.strip_prefix(tok) {
            return Some((n, rest));
        }
    }
    None
}

fn parse_zh_duration_unit(s: &str) -> Option<&'static str> {
    let s = s.trim_start();
    if s.starts_with("个月") || s.starts_with('月') {
        Some("month")
    } else if s.starts_with("周") || s.starts_with("星期") {
        Some("week")
    } else if s.starts_with('年') {
        Some("year")
    } else if s.starts_with('期') || s.starts_with("个账单周期") || s.starts_with("个计费周期") {
        Some("cycle")
    } else {
        None
    }
}

fn extract_promo_cycle_count(text: &str, billing_cycle: Option<&str>) -> Option<u32> {
    let norm = text.replace('\u{00a0}', " ");
    let lower = norm.to_ascii_lowercase();

    // 1. English duration phrases (`for 3 months`, `for the first 6 months`, `first 3 billing cycles`)
    const EN_PREFIXES: &[&str] = &[
        "for the first ",
        "for your first ",
        "for first ",
        "for ",
        "first ",
    ];
    for &prefix in EN_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(prefix) {
            let abs = search_from + rel;
            let left_ok = abs == 0
                || lower[..abs]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_ascii_alphabetic());
            if left_ok {
                let tail = &norm[abs + prefix.len()..];
                if let Some((n, after_n)) = parse_en_count_prefix(tail) {
                    if let Some(unit) = parse_en_duration_unit(after_n) {
                        if let Some(cycles) = convert_duration_to_cycles(n, unit, billing_cycle) {
                            return Some(cycles);
                        }
                    }
                }
            }
            search_from = abs + prefix.len();
        }
    }

    // 2. Chinese single-period shorthands (`首月` / `首周` / `首年` / `首期`)
    let cjk = collapse_cjk_spaces(&norm);
    for &(tok, unit) in &[
        ("首月", "month"),
        ("首周", "week"),
        ("首年", "year"),
        ("首期", "cycle"),
    ] {
        if cjk.contains(tok) {
            if let Some(cycles) = convert_duration_to_cycles(1, unit, billing_cycle) {
                return Some(cycles);
            }
        }
    }

    // 3. Chinese explicit numeric promo durations (`收取 3 个月的费用`, `前 3 个月`, `享 6 个月`, `连续 3 期`)
    const ZH_PREFIXES: &[&str] = &["收取", "前", "享", "连续", "持续", "为期", "优惠"];
    for &prefix in ZH_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = cjk[search_from..].find(prefix) {
            let tail = &cjk[search_from + rel + prefix.len()..];
            if let Some((n, after_n)) = parse_zh_count_prefix(tail) {
                if let Some(unit) = parse_zh_duration_unit(after_n) {
                    if let Some(cycles) = convert_duration_to_cycles(n, unit, billing_cycle) {
                        return Some(cycles);
                    }
                }
            }
            search_from += rel + prefix.len();
        }
    }

    None
}

fn find_transition_split_pos(text: &str) -> Option<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    const EN_MARKERS: &[&str] = &[
        ", then ",
        "; then ",
        " then ",
        " followed by ",
        " after which ",
        " thereafter ",
        " afterwards ",
    ];
    for &m in EN_MARKERS {
        if let Some(pos) = lower.find(m) {
            return Some((pos, pos + m.len()));
        }
    }
    const ZH_MARKERS: &[&str] = &[
        "之后",
        "此后",
        "到期后",
        "优惠期后",
        "试用期后",
        "次月起",
        "随后",
        "然后",
    ];
    for &m in ZH_MARKERS {
        if let Some(pos) = text.find(m) {
            // Preserve `次月起` semantics while splitting intro (left) from regular (right)
            return Some((pos, pos + m.len()));
        }
    }
    None
}

fn try_extract_promo_from_text(
    text: &str,
    adopted_cur: &str,
    adopted_amt: &str,
    billing_cycle: Option<&str>,
    yen_currency: &'static str,
) -> Option<ExtractedPromoSchedule> {
    let norm = text.replace('\u{00a0}', " ");
    let (split_start, split_end) = find_transition_split_pos(&norm)?;
    let left = &norm[..split_start];
    let right = &norm[split_end..];

    let left_money = find_all_money_tokens_in_str(left, yen_currency);
    let right_money = find_all_money_tokens_in_str(right, yen_currency);
    // Use the intro amount closest to the transition marker on the left,
    // and the regular amount closest to the transition marker on the right.
    let (_, intro_cur, intro_amt) = left_money.last()?;
    let (_, reg_cur, reg_amt) = right_money.first()?;

    if *intro_cur != adopted_cur || intro_amt != adopted_amt {
        return None;
    }
    if *reg_cur != *intro_cur || reg_amt == intro_amt || reg_amt == "0.00" {
        return None;
    }

    let intro_cycles = extract_promo_cycle_count(left, billing_cycle);
    let step_up_date = find_date_in_str(right);
    if intro_cycles.is_none() && step_up_date.is_none() {
        return None;
    }

    Some(ExtractedPromoSchedule {
        intro_kind: if intro_amt == "0.00" {
            "trial".to_string()
        } else {
            "promo".to_string()
        },
        intro_currency: (*intro_cur).to_string(),
        intro_amount_text: intro_amt.clone(),
        intro_cycles,
        regular_currency: (*reg_cur).to_string(),
        regular_amount_text: reg_amt.clone(),
        step_up_date,
    })
}

fn find_companion_step_up_date(
    non_footer_lines: &[String],
    reg_cur: &str,
    reg_amt: &str,
    bill_date: Option<&str>,
    yen_currency: &'static str,
) -> Option<String> {
    for line in non_footer_lines {
        let lower = line.to_ascii_lowercase();
        let has_cue = lower.contains("continues for")
            || lower.contains("renews at")
            || lower.contains("renews for")
            || lower.contains("will renew")
            || lower.contains("starting ")
            || lower.contains("beginning ")
            || line.contains("续订")
            || line.contains("续费")
            || line.contains("恢复")
            || (line.contains('自') && line.contains('起'));
        if !has_cue {
            continue;
        }
        let tokens = find_all_money_tokens_in_str(line, yen_currency);
        if !tokens.iter().any(|(_, c, a)| *c == reg_cur && a == reg_amt) {
            continue;
        }
        if let Some(date) = find_date_in_str(line) {
            if bill_date.is_none_or(|bd| date.as_str() > bd) {
                return Some(date);
            }
        }
    }
    None
}

pub(super) fn extract_promo_schedule(
    lines: &[RealLine],
    line_sections: &[crate::html_dom::LineSection],
    adopted_amount: Option<&(String, String, String)>,
    bill_date: Option<&str>,
    billing_cycle: Option<&str>,
    yen_currency: &'static str,
) -> Option<ExtractedPromoSchedule> {
    let (adopted_cur, adopted_amt, _) = adopted_amount?;
    if billing_cycle.is_some_and(|c| !crate::subscriptions::is_billing_cycle_recurring(c)) {
        return None;
    }

    let mut non_footer_lines: Vec<String> = Vec::new();
    let mut in_implicit_footer = false;
    for (idx, line) in lines.iter().enumerate() {
        let raw = line.text.trim();
        if is_implicit_footer_marker(raw) {
            in_implicit_footer = true;
        }
        let is_footer = line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if !is_footer && !raw.is_empty() {
            non_footer_lines.push(raw.replace('\u{00a0}', " "));
        }
    }

    // Pass 1: Explicit single-line promo -> regular transition sentence
    let mut found: Option<ExtractedPromoSchedule> = None;
    for line in &non_footer_lines {
        if let Some(sched) =
            try_extract_promo_from_text(line, adopted_cur, adopted_amt, billing_cycle, yen_currency)
        {
            found = Some(sched);
            break;
        }
    }

    // Pass 2: Adjacent-line fallback (when HTML `<br>` splits intro and `then`/`之后` across two lines)
    if found.is_none() && non_footer_lines.len() >= 2 {
        for pair in non_footer_lines.windows(2) {
            let joined = format!("{} {}", pair[0], pair[1]);
            if let Some(sched) = try_extract_promo_from_text(
                &joined,
                adopted_cur,
                adopted_amt,
                billing_cycle,
                yen_currency,
            ) {
                found = Some(sched);
                break;
            }
        }
    }

    // Pass 3: Split-sentence fallback (line A states `<intro> for N months`, line B states
    // `continues for <regular> starting <date>` or `Renewal Price: <regular>`)
    if found.is_none() {
        let mut intro_cycles: Option<u32> = None;
        for line in &non_footer_lines {
            // Never misread the post-transition half of `X for N months, then Y` as an intro line!
            if find_transition_split_pos(line).is_some() {
                continue;
            }
            let tokens = find_all_money_tokens_in_str(line, yen_currency);
            if tokens
                .iter()
                .any(|(_, c, a)| *c == adopted_cur && a == adopted_amt)
            {
                if let Some(c) = extract_promo_cycle_count(line, billing_cycle) {
                    intro_cycles = Some(c);
                    break;
                }
            }
        }
        if let Some(cycles) = intro_cycles {
            for (idx, line) in non_footer_lines.iter().enumerate() {
                let lower = line.to_ascii_lowercase();
                let is_reg_cue = lower.contains("continues for")
                    || lower.contains("renews at")
                    || lower.contains("renews for")
                    || lower.starts_with("renewal price")
                    || line.contains("续订价格")
                    || line.contains("恢复原价");
                if !is_reg_cue {
                    continue;
                }
                let next_val = non_footer_lines.get(idx + 1).map(String::as_str).unwrap_or("");
                let tokens = find_all_money_tokens_in_str(line, yen_currency);
                let had_inline_money = !tokens.is_empty();
                let picked = tokens
                    .into_iter()
                    .find(|(_, c, a)| *c == adopted_cur && a != adopted_amt && a != "0.00")
                    .or_else(|| {
                        if !had_inline_money && lower.starts_with("renewal price") {
                            find_all_money_tokens_in_str(next_val, yen_currency)
                                .into_iter()
                                .find(|(_, c, a)| *c == adopted_cur && a != adopted_amt && a != "0.00")
                        } else {
                            None
                        }
                    });
                if let Some((_, reg_cur, reg_amt)) = picked {
                    let step_up_date = find_date_in_str(line)
                        .filter(|d| bill_date.is_none_or(|bd| d.as_str() > bd));
                    found = Some(ExtractedPromoSchedule {
                        intro_kind: if adopted_amt == "0.00" {
                            "trial".to_string()
                        } else {
                            "promo".to_string()
                        },
                        intro_currency: adopted_cur.to_string(),
                        intro_amount_text: adopted_amt.to_string(),
                        intro_cycles: Some(cycles),
                        regular_currency: reg_cur.to_string(),
                        regular_amount_text: reg_amt,
                        step_up_date,
                    });
                    break;
                }
            }
        }
    }

    let mut sched = found?;
    // Validate any extracted step_up_date against bill_date (must be strictly after purchase date)
    if let (Some(bd), Some(ref sd)) = (bill_date, &sched.step_up_date) {
        if sd.as_str() <= bd {
            sched.step_up_date = None;
        }
    }
    // Enrich missing step_up_date from companion body sentence (e.g. Apple's
    // `Your subscription continues for ₺2,049.99/month starting 25 February 2027 until cancelled.`)
    if sched.step_up_date.is_none() {
        sched.step_up_date = find_companion_step_up_date(
            &non_footer_lines,
            &sched.regular_currency,
            &sched.regular_amount_text,
            bill_date,
            yen_currency,
        );
    }
    if sched.intro_cycles.is_none() && sched.step_up_date.is_none() {
        return None;
    }
    Some(sched)
}
