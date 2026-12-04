use super::dates::{match_period_line, parse_date_token};
use super::money::{
    find_money_in_str, find_money_in_str_with_options, is_pure_money_or_qty, normalize_amount_text,
    split_prefix_before_money,
};
use super::text::{clean_hint_value, collapse_cjk_spaces, contains_ascii_word};
use super::types::RealLine;

pub(super) fn should_prefer_plan_candidate(existing: Option<&str>, new_plan: &str) -> bool {
    match existing {
        None => true,
        Some(ex) => {
            let ex_low = ex.to_ascii_lowercase();
            let np_low = new_plan.to_ascii_lowercase();
            np_low.len() > ex_low.len() && np_low.contains(&ex_low)
        }
    }
}

/// Extracts primary line-item plan name directly from structured 2D HTML tables
/// (works with or without `Item | Price` headers, handles `Summary` sections,
/// multi-line item cells, 2/3/4-column tables, and taxed/discounted bills where
/// item price differs from grand total).
pub(super) fn extract_plan_from_html_tables(
    tables: &[crate::html_dom::HtmlTable],
    yen_currency: &'static str,
) -> Option<(String, Option<String>)> {
    for table in tables {
        if table.section == crate::html_dom::LineSection::Footer {
            continue;
        }
        // Skip pure 2-row columnar metadata grids (e.g. `AMOUNT PAID | DATE PAID | PAYMENT METHOD`)
        if table.rows.len() == 2 {
            let r0_ne: Vec<&crate::html_dom::HtmlTableCell> = table.rows[0]
                .cells
                .iter()
                .filter(|c| !c.lines.is_empty())
                .collect();
            if r0_ne.len() >= 2
                && r0_ne.iter().all(|c| {
                    c.lines.len() == 1 && crate::html_dom::is_metadata_column_header(&c.lines[0])
                })
            {
                continue;
            }
        }

        for row in &table.rows {
            let ne: Vec<&crate::html_dom::HtmlTableCell> =
                row.cells.iter().filter(|c| !c.lines.is_empty()).collect();
            if ne.len() < 2 {
                continue;
            }
            // Skip pure header rows (`<th>Item</th><th>Price</th>`)
            if ne.iter().all(|c| c.is_header) {
                continue;
            }
            let last_cell = ne[ne.len() - 1];
            let last_joined = last_cell.lines.join(" ");
            if find_money_in_str_with_options(&last_joined, None, yen_currency).is_none() {
                continue;
            }
            // Pick the first text-bearing description cell (skipping leading numeric Qty cell like `1` or `1x`)
            let desc_cell = ne[..ne.len() - 1].iter().find(|c| {
                let first = c.lines[0].trim();
                !is_pure_money_or_qty(first, yen_currency)
                    && !first
                        .strip_suffix(['x', 'X'])
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            });
            let Some(desc_cell) = desc_cell else {
                continue;
            };
            let first_line = desc_cell.lines[0].trim();
            if is_non_item_row_label(first_line) {
                continue;
            }
            let plan = clean_hint_value(first_line);
            if is_plausible_plan_name(&plan) {
                // Include any cycle/subtext lines inside the description cell + price cell as cycle context
                let mut ctx_parts: Vec<&str> = Vec::new();
                ctx_parts.push(last_joined.as_str());
                for extra in desc_cell.lines.iter().skip(1) {
                    ctx_parts.push(extra.as_str());
                }
                return Some((plan, Some(ctx_parts.join(" "))));
            }
        }
    }
    None
}

/// Parses Chinese e-fapiao standardized `*类别*商品名称` line items, stripping trailing
/// numeric quantity/unit-price/amount/tax-rate columns cleanly.
pub(super) fn extract_chinese_tax_category_item(lines: &[RealLine]) -> Option<String> {
    for line in lines {
        let t = line.text.trim();
        let trimmed = t.strip_prefix('*').or_else(|| t.strip_prefix('＊'));
        let Some(after_first) = trimmed else {
            continue;
        };
        let Some(second_pos) = after_first.find(['*', '＊']) else {
            continue;
        };
        let cat_chars = after_first[..second_pos].chars().count();
        if !(1..=30).contains(&cat_chars) {
            continue;
        }
        let star_len = after_first[second_pos..].chars().next()?.len_utf8();
        let rest_after_cat = &after_first[second_pos + star_len..];
        // Stop at pipe table delimiter (` | `) emitted by multi-column PDF tables first
        let before_pipe = rest_after_cat.split('|').next().unwrap_or(rest_after_cat);
        // Truncate before trailing multi-column numeric fields (e.g. ` 1 92.45 92.45 6% 5.55`)
        let item_part = before_pipe
            .split_whitespace()
            .enumerate()
            .take_while(|&(idx, tok)| {
                let bare_int = idx > 0 && tok.bytes().all(|b| b.is_ascii_digit());
                !(tok == "|"
                    || bare_int
                    || normalize_amount_text(tok).is_some()
                    || tok.ends_with('%')
                    || find_money_in_str(tok).is_some())
            })
            .map(|(_, tok)| tok)
            .collect::<Vec<_>>()
            .join(" ");
        let full = if item_part.is_empty() {
            continue;
        } else {
            format!("*{}*{item_part}", &after_first[..second_pos])
        };
        let cleaned = clean_hint_value(&full);
        if is_plausible_plan_name(&cleaned) {
            return Some(cleaned);
        }
    }
    None
}

fn is_item_column_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "item"
            | "items"
            | "description"
            | "product"
            | "products"
            | "service"
            | "services"
            | "plan"
            | "subscription"
    ) || matches!(
        trimmed,
        "项" | "项目"
            | "项目名称"
            | "商品"
            | "商品名称"
            | "商品说明"
            | "商品/服务"
            | "服务名称"
            | "服务项目"
            | "套餐"
            | "订阅项目"
            | "购买项目"
    )
}

fn is_price_or_qty_column_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "price"
            | "unit price"
            | "amount"
            | "cost"
            | "total"
            | "subtotal"
            | "qty"
            | "quantity"
            | "tax"
            | "rate"
            | "period"
    ) || matches!(
        trimmed,
        "价格"
            | "单价"
            | "金额"
            | "费用"
            | "总计"
            | "小计"
            | "数量"
            | "税费"
            | "税额"
            | "规格型号"
            | "单位"
            | "税率"
    )
}

fn is_summary_section_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "summary"
            | "order summary"
            | "receipt summary"
            | "invoice summary"
            | "charge summary"
            | "billing summary"
            | "purchase details"
            | "order details"
    ) || matches!(
        trimmed,
        "摘要" | "订单明细" | "购买明细" | "消费明细" | "账单明细" | "商品明细"
    )
}

fn is_space_separated_table_header(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let has_item = contains_ascii_word(&low, "description")
        || contains_ascii_word(&low, "item")
        || contains_ascii_word(&low, "items")
        || contains_ascii_word(&low, "product")
        || line.contains("项目名称")
        || line.contains("货物或应税劳务")
        || line.contains("商品名称");
    let has_col2 = contains_ascii_word(&low, "amount")
        || contains_ascii_word(&low, "price")
        || contains_ascii_word(&low, "qty")
        || contains_ascii_word(&low, "total")
        || line.contains("单价")
        || line.contains("金额")
        || line.contains("规格型号")
        || line.contains("数量");
    has_item && has_col2 && find_money_in_str(line).is_none()
}

pub(super) fn is_non_item_row_label(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']).trim();
    if trimmed.is_empty() {
        return true;
    }
    if is_item_column_header(trimmed)
        || is_price_or_qty_column_header(trimmed)
        || is_summary_section_header(trimmed)
    {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    const NON_ITEM_EN_PREFIXES: &[&str] = &[
        "total",
        "grand total",
        "order total",
        "invoice total",
        "subtotal",
        "sub-total",
        "sub total",
        "amount",
        "balance",
        "paid",
        "charged",
        "payment",
        "tax",
        "estimated tax",
        "sales tax",
        "consumption tax",
        "vat",
        "gst",
        "hst",
        "fee",
        "fees",
        "service fee",
        "handling fee",
        "shipping",
        "delivery",
        "discount",
        "promo",
        "coupon",
        "credit",
        "applied balance",
        "starting balance",
        "ending balance",
        "gift card",
        "store credit",
        "refund",
        "savings",
        "price",
        "auto-renew",
        "auto renew",
        "renewal price",
        "recurring price",
        "next charge",
        "you paid",
        "billed",
        "order number",
        "order id",
        "order date",
        "invoice number",
        "invoice date",
        "receipt",
        "date",
        "your account",
        "apple id",
        "apple account",
        "account",
        "email",
        "from",
        "to",
        "merchant",
        "vendor",
        "seller",
        "visa",
        "mastercard",
        "amex",
        "paypal",
    ];
    for &p in NON_ITEM_EN_PREFIXES {
        if low == p
            || low.starts_with(&format!("{p} "))
            || low.starts_with(&format!("{p}:"))
            || low.starts_with(&format!("{p}("))
            || low.starts_with(&format!("{p}-"))
        {
            return true;
        }
    }
    const NON_ITEM_ZH_PREFIXES: &[&str] = &[
        "总计",
        "合计",
        "总额",
        "小计",
        "税费",
        "税额",
        "税金",
        "税率",
        "增值税",
        "价税合计",
        "开票金额",
        "应付金额",
        "应付款",
        "实付",
        "实际支付",
        "支付金额",
        "已付",
        "已支付",
        "付款金额",
        "扣款金额",
        "已扣款",
        "优惠",
        "折扣",
        "减免",
        "满减",
        "余额抵扣",
        "退款",
        "运费",
        "手续费",
        "自动续订价格",
        "续订价格",
        "续费价格",
        "续订费用",
        "下次扣款",
        "小写",
        "大写",
        "付款方式",
        "支付方式",
        "订单号",
        "订单编号",
        "发票号",
        "发票代码",
        "发票号码",
        "订购日期",
        "订单日期",
        "开票日期",
        "账单日期",
        "支付时间",
        "交易时间",
        "您的账号",
        "你的账号",
        "账号",
        "账户",
        "邮箱",
        "收款方",
        "销售方",
        "销方",
        "购买方",
        "购方",
    ];
    let cjk_norm = collapse_cjk_spaces(trimmed);
    NON_ITEM_ZH_PREFIXES
        .iter()
        .any(|&p| trimmed.starts_with(p) || cjk_norm.starts_with(p))
}

pub(super) fn looks_like_order_id(v: &str) -> bool {
    let trimmed = v.trim();
    if trimmed.contains(' ') {
        return false;
    }
    let up = trimmed.to_ascii_uppercase();
    if up.starts_with("GPA.")
        || up.starts_with("SOP.")
        || up.starts_with("INV-")
        || up.starts_with("ORD-")
    {
        return true;
    }
    let digit_count = trimmed.bytes().filter(u8::is_ascii_digit).count();
    let alpha_count = trimmed.bytes().filter(u8::is_ascii_alphabetic).count();
    digit_count >= 6
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && alpha_count <= 6
}

pub(super) fn looks_like_table_header_row_text(trimmed: &str) -> bool {
    let low = trimmed.to_ascii_lowercase();
    let zh_hits = [
        "规格型号",
        "单位",
        "数量",
        "单价",
        "金额",
        "税率",
        "征收率",
        "税额",
        "项目名称",
    ]
    .iter()
    .filter(|&&tok| trimmed.contains(tok))
    .count();
    if zh_hits >= 2 {
        return true;
    }
    let en_hits = [
        "unit price",
        "qty",
        "quantity",
        "amount",
        "subtotal",
        "price",
        "tax",
        "description",
    ]
    .iter()
    .filter(|&&tok| contains_ascii_word(&low, tok))
    .count();
    en_hits >= 2
}

pub(super) fn is_plausible_plan_name(v: &str) -> bool {
    let trimmed = v.trim();
    let char_len = trimmed.chars().count();
    if !(2..=100).contains(&char_len) {
        return false;
    }
    if trimmed.contains('@') || trimmed.contains("http://") || trimmed.contains("https://") {
        return false;
    }
    if parse_date_token(trimmed).is_some() || match_period_line(trimmed).is_some() {
        return false;
    }
    if is_non_item_row_label(trimmed)
        || looks_like_order_id(trimmed)
        || looks_like_table_header_row_text(trimmed)
    {
        return false;
    }
    if is_pure_money_or_qty(trimmed, "CNY") {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if char_len > 30 && (trimmed.ends_with('.') || trimmed.ends_with('。')) {
        return false;
    }
    const PROSE_STARTS: &[&str] = &[
        "will ",
        "is ",
        "are ",
        "was ",
        "has ",
        "have ",
        "can ",
        "may ",
        "renews ",
        "automatically ",
        "changes ",
        "thank you",
        "thanks ",
        "please ",
        "if you ",
        "by subscribing",
    ];
    if PROSE_STARTS.iter().any(|&p| low.starts_with(p)) {
        return false;
    }
    const ZH_PROSE_STARTS: &[&str] = &[
        "感谢您",
        "非常感谢",
        "除非您",
        "您可以随时",
        "如需",
        "如果",
        "请注意",
    ];
    if ZH_PROSE_STARTS.iter().any(|&p| trimmed.starts_with(p)) {
        return false;
    }
    !matches!(
        low.as_str(),
        "n/a"
            | "none"
            | "unknown"
            | "renewed"
            | "active"
            | "paid"
            | "completed"
            | "receipt"
            | "invoice"
            | "order receipt"
    ) && !matches!(
        trimmed,
        "无" | "收据"
            | "发票"
            | "电子发票"
            | "订单收据"
            | "已续订"
            | "已付款"
            | "已完成"
            | "信息"
    )
}

pub(super) fn extract_plan_from_item_table(
    lines: &[RealLine],
    yen_currency: &'static str,
) -> Option<(String, Option<String>)> {
    let mut i = 0usize;
    while i < lines.len() {
        let t = lines[i].text.trim();

        // Case 1: Pipe-separated multi-column table header (`Description | Qty | Unit price | Amount`,
        // `项目名称 | 数量 | 单价 | 金额`) or merged 2-col header (`Item: Price`, `项: 价格`)
        let header_end = if t.contains('|') {
            let cols: Vec<&str> = t
                .split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            if cols.len() >= 2
                && cols.iter().any(|c| is_item_column_header(c))
                && cols.iter().any(|c| is_price_or_qty_column_header(c))
            {
                Some(i)
            } else {
                None
            }
        } else if let Some((left, right)) = t.split_once(": ").or_else(|| t.split_once('：')) {
            if is_item_column_header(left) && is_price_or_qty_column_header(right) {
                Some(i)
            } else {
                None
            }
        } else if is_space_separated_table_header(t) || is_summary_section_header(t) {
            // Case 2: Space-separated multi-col PDF header (`Description Qty Unit price Amount`)
            // or section heading (`Summary` / `购买明细`)
            Some(i)
        } else if is_item_column_header(t) {
            // Case 3: Multi-line split header (`项` / `价格` or `Description` / `Qty` / `Unit price` / `Amount`)
            let mut end = i;
            let mut saw_price_col = false;
            while end + 1 < lines.len() && end - i < 5 {
                let next = lines[end + 1].text.trim();
                if is_price_or_qty_column_header(next) {
                    saw_price_col = true;
                    end += 1;
                } else {
                    break;
                }
            }
            if saw_price_col {
                Some(end)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(h_end) = header_end {
            let mut j = h_end + 1;
            let scan_limit = (h_end + 8).min(lines.len());
            while j < scan_limit {
                let row = lines[j].text.trim();
                if row.is_empty() {
                    j += 1;
                    continue;
                }
                if is_non_item_row_label(row) {
                    break;
                }
                // Subcase A1: Pipe-joined multi-column PDF row (`Compute Pro Plan | 1 | $20.00 | $20.00`
                // or `*信息技术服务*星澜云年卡 | 1 | 92.45 | 92.45`)
                if row.contains('|') {
                    let cols: Vec<&str> = row
                        .split('|')
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .collect();
                    if cols.len() >= 2 {
                        let has_value_col = cols.iter().skip(1).any(|c| {
                            find_money_in_str_with_options(c, None, yen_currency).is_some()
                                || normalize_amount_text(c).is_some()
                        });
                        if has_value_col {
                            if let Some(&desc_col) = cols.iter().find(|&&c| {
                                !is_pure_money_or_qty(c, yen_currency) && !is_non_item_row_label(c)
                            }) {
                                let plan = clean_hint_value(desc_col);
                                if is_plausible_plan_name(&plan) {
                                    return Some((plan, Some(row.to_string())));
                                }
                            }
                        }
                    }
                }
                // Subcase A2: Merged 2-col row `<item>: <price>`
                if let Some((left, right)) = row.split_once(": ").or_else(|| row.split_once('：'))
                {
                    if find_money_in_str_with_options(right, None, yen_currency).is_some()
                        && !is_non_item_row_label(left)
                    {
                        let plan = clean_hint_value(left);
                        if is_plausible_plan_name(&plan) {
                            return Some((plan, Some(row.to_string())));
                        }
                    }
                }
                // Subcase B: Single line `<item> [qty] <price>` (e.g. `2 TB (Google One) $9.99/月` or `Pro Plan 1 $20.00 $20.00`)
                if find_money_in_str_with_options(row, None, yen_currency).is_some() {
                    if let Some(prefix) = split_prefix_before_money(row, yen_currency) {
                        // Trim trailing standalone quantity token like ` 1` from `Pro Plan 1`
                        let trimmed_qty = strip_trailing_qty_token(prefix);
                        let plan = clean_hint_value(trimmed_qty);
                        if is_plausible_plan_name(&plan) {
                            return Some((plan, Some(row.to_string())));
                        }
                    }
                    j += 1;
                    continue;
                }
                // Subcase C: Split across consecutive lines (`<item>` followed within 1..=3 lines by `<price>`)
                // Also strip trailing tabular numeric/percent columns (e.g. e-fapiao `1 92.45 92.45 6% 5.55`).
                let row_stripped = strip_trailing_tabular_numeric_cols(row);
                let plan = clean_hint_value(row_stripped);
                if is_plausible_plan_name(&plan) {
                    let look_end = (j + 4).min(lines.len());
                    for next_line in lines.iter().take(look_end).skip(j + 1) {
                        let cand = next_line.text.trim();
                        if is_non_item_row_label(cand) {
                            break;
                        }
                        if find_money_in_str_with_options(cand, None, yen_currency).is_some() {
                            return Some((plan, Some(cand.to_string())));
                        }
                    }
                    // If the row itself had >= 2 tabular numeric columns stripped (like an e-fapiao
                    // item row `item 1 92.45 92.45 6% 5.55`), return it directly!
                    if row_stripped.len() < row.trim().len() {
                        return Some((plan, Some(row.to_string())));
                    }
                }
                j += 1;
            }
            i = h_end + 1;
            continue;
        }
        i += 1;
    }
    None
}

fn strip_trailing_tabular_numeric_cols(s: &str) -> &str {
    let trimmed = s.trim();
    let tokens: Vec<(usize, &str)> = {
        let mut out = Vec::new();
        let mut in_tok = false;
        let mut start = 0usize;
        for (idx, ch) in trimmed.char_indices() {
            if ch.is_whitespace() {
                if in_tok {
                    out.push((start, &trimmed[start..idx]));
                    in_tok = false;
                }
            } else if !in_tok {
                start = idx;
                in_tok = true;
            }
        }
        if in_tok {
            out.push((start, &trimmed[start..]));
        }
        out
    };
    if tokens.len() < 3 {
        return trimmed;
    }
    let mut cut = tokens.len();
    let mut numeric_count = 0usize;
    while cut > 1 {
        let tok = tokens[cut - 1].1;
        let is_num = normalize_amount_text(tok).is_some()
            || tok
                .strip_suffix('%')
                .is_some_and(|n| !n.is_empty() && normalize_amount_text(n).is_some())
            || find_money_in_str(tok).is_some();
        let is_unit = matches!(
            tok,
            "项" | "个" | "次" | "年" | "月" | "套" | "份" | "张" | "台" | "件"
        );
        if is_num {
            numeric_count += 1;
            cut -= 1;
        } else if is_unit && numeric_count >= 2 {
            cut -= 1;
        } else {
            break;
        }
    }
    if numeric_count >= 2 && cut > 0 {
        let end = tokens[cut - 1].0 + tokens[cut - 1].1.len();
        let candidate = trimmed[..end].trim();
        if candidate.chars().count() >= 2 {
            return candidate;
        }
    }
    trimmed
}

fn strip_trailing_qty_token(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some((before, last)) = trimmed.rsplit_once(' ') {
        if !last.is_empty()
            && last.len() <= 3
            && last.bytes().all(|b| b.is_ascii_digit())
            && before.trim().chars().count() >= 2
        {
            return before.trim();
        }
    }
    trimmed
}

pub(super) fn extract_plan_from_amount_row(
    lines: &[RealLine],
    adopted_amount: Option<&(String, String, String)>,
    yen_currency: &'static str,
    line_sections: &[crate::html_dom::LineSection],
) -> Option<(String, Option<String>)> {
    let mut fallback: Option<(String, Option<String>)> = None;
    for (idx, line) in lines.iter().enumerate() {
        if line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
        {
            continue;
        }
        let t = line.text.trim();
        let Some((left, right)) = t.split_once(": ").or_else(|| t.split_once('：')) else {
            continue;
        };
        if is_non_item_row_label(left) {
            continue;
        }
        if let Some((cur, amt)) = find_money_in_str_with_options(right, None, yen_currency) {
            let plan = clean_hint_value(left);
            if !is_plausible_plan_name(&plan) {
                continue;
            }
            if let Some((adopted_cur, adopted_amt, _)) = adopted_amount {
                if cur == adopted_cur && amt == *adopted_amt {
                    return Some((plan, Some(t.to_string())));
                }
            }
            if fallback.is_none() {
                fallback = Some((plan, Some(t.to_string())));
            }
        }
    }
    fallback
}
