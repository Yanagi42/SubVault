use super::account::{
    extract_recipient_email_from_sentence, extract_sender_domain, first_email_token,
    is_non_customer_email, match_account_label_at, match_email_at,
};
use super::amounts::match_inline_money_paid_on;
use super::cycle::infer_billing_cycle;
use super::dates::{
    extract_date_from_title_or_subject, is_future_or_renewal_date_line, parse_date_token,
};
use super::plan_table::{
    extract_chinese_tax_category_item, extract_plan_from_amount_row, extract_plan_from_html_tables,
    extract_plan_from_item_table, is_plausible_plan_name, should_prefer_plan_candidate,
};
use super::promo::extract_promo_schedule;
use super::text::{
    clean_hint_value, collapse_cjk_spaces, contains_ascii_word, is_implicit_footer_marker,
    strip_label_ascii, strip_label_ascii_kv, strip_label_zh, strip_label_zh_delimited,
    strip_label_zh_strict_colon,
};
use super::types::{DocContext, ExtractedHints, RealLine};
use super::vendor::{
    extract_sender_display_name, extract_vendor_before_bill_to,
    extract_vendor_from_title_or_heading, is_payment_processor_name, is_plausible_vendor,
};

pub(super) fn extract_hints_with_ctx(
    lines: &[RealLine],
    period: Option<&(String, String)>,
    adopted_amount: Option<&(String, String, String)>,
    yen_currency: &'static str,
    ctx: &DocContext<'_>,
) -> ExtractedHints {
    let mut hints = ExtractedHints::default();
    let mut processor_vendor_fallback: Option<String> = None;
    let mut app_vendor: Option<String> = None;
    let mut email_account: Option<String> = None;
    let mut fallback_account: Option<String> = None;
    let mut header_to_email: Option<String> = None;
    let mut sentence_recipient_email: Option<String> = None;
    let mut tier1_date: Option<String> = None;
    let mut tier2_date: Option<String> = None;

    let sender_domain = extract_sender_domain(ctx.email_headers.and_then(|h| h.from.as_deref()));

    const VENDOR_LABELS_EN: &[&str] = &[
        "merchant",
        "vendor",
        "billed by",
        "issued by",
        "seller",
        "from",
        "provider",
        "company",
    ];
    const VENDOR_LABELS_ZH: &[&str] = &[
        "收款方名称",
        "收款方",
        "商户名称",
        "商家名称",
        "销售方名称",
        "销方名称",
        "卖方名称",
        "服务提供方",
        "开票单位",
        "开票方",
        "销售方",
        "销方",
        "卖方",
        "商户",
        "商家",
        "服务商",
    ];
    const PLAN_LABELS_EN: &[&str] = &[
        "plan",
        "subscription",
        "product",
        "item",
        "description",
        "service",
        "membership",
    ];
    const PLAN_LABELS_ZH: &[&str] = &[
        "套餐",
        "订阅项目",
        "订阅方案",
        "订阅名称",
        "货物或应税劳务、服务名称",
        "项目名称",
        "商品名称",
        "服务名称",
        "服务项目",
        "商品说明",
        "购买项目",
        "订阅",
    ];
    // Tier 1: explicit payment / order / invoice / issue dates (NEVER future renewal dates!)
    const DATE_LABELS_EN_T1: &[&str] = &[
        "date paid",
        "payment date",
        "date of issue",
        "date issued",
        "issue date",
        "issued on",
        "invoice date",
        "receipt date",
        "order date",
        "purchase date",
        "date of purchase",
        "purchased on",
        "transaction date",
        "billing date",
        "statement date",
        "billed on",
        "charged on",
        "paid on",
        "renewed on",
    ];
    const DATE_LABELS_EN_T2: &[&str] = &["date", "issued", "created", "sent on", "sent"];
    const DATE_LABELS_ZH_T1: &[&str] = &[
        "开票日期",
        "订购时间",
        "订购日期",
        "订单时间",
        "订单日期",
        "购买日期",
        "购买时间",
        "下单日期",
        "下单时间",
        "支付完成时间",
        "支付时间",
        "支付日期",
        "付款时间",
        "付款日期",
        "交易时间",
        "交易日期",
        "成交时间",
        "账单日期",
        "账单时间",
        "扣款时间",
        "扣款日期",
        "扣费时间",
        "扣费日期",
        "消费时间",
        "消费日期",
        "开具日期",
        "收据日期",
    ];
    const DATE_LABELS_ZH_T2: &[&str] = &["日期", "发件时间", "发送时间", "创建时间", "时间"];

    let mut in_implicit_footer = false;
    let mut party_block: u8 = 0; // 0 = neutral, 1 = buyer (购买方), 2 = seller (销售方)

    for idx in 0..lines.len() {
        let t = lines[idx].text.trim();
        let cjk_t = collapse_cjk_spaces(t);
        let next_line = lines.get(idx + 1).map(|l| l.text.trim());

        let is_footer = ctx
            .line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if is_implicit_footer_marker(t) {
            in_implicit_footer = true;
        }

        // Capture footer "This email was sent to <email>" recipient fallback before skipping footer!
        if sentence_recipient_email.is_none() {
            sentence_recipient_email =
                extract_recipient_email_from_sentence(t, sender_domain.as_deref());
        }
        if is_footer {
            continue;
        }

        // Track Chinese e-fapiao buyer vs seller sections (`购买方信息` vs `销售方信息`)
        if cjk_t.starts_with("购买方") || cjk_t == "购方" || cjk_t == "购方信息" {
            party_block = 1;
        } else if cjk_t.starts_with("销售方") || cjk_t == "销方" || cjk_t == "销方信息" {
            party_block = 2;
        } else if cjk_t.starts_with("项目名称")
            || cjk_t.starts_with("价税合计")
            || cjk_t.starts_with("备注")
        {
            party_block = 0;
        }

        // 1. Vendor KV extraction
        if hints.vendor.is_none() {
            for &lbl in VENDOR_LABELS_EN {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let extracted = extract_sender_display_name(candidate)
                        .unwrap_or_else(|| clean_hint_value(candidate));
                    if is_plausible_vendor(&extracted) {
                        if is_payment_processor_name(&extracted) {
                            processor_vendor_fallback.get_or_insert(extracted);
                        } else {
                            hints.vendor = Some(extracted);
                            break;
                        }
                    }
                }
            }
        }
        if hints.vendor.is_none() {
            for &lbl in VENDOR_LABELS_ZH {
                // Strictly require `:` / `：` / standalone header so `销售方信息` NEVER yields `"信息"`!
                if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_vendor(&v) {
                        if is_payment_processor_name(&v) {
                            processor_vendor_fallback.get_or_insert(v);
                        } else {
                            hints.vendor = Some(v);
                            break;
                        }
                    }
                }
            }
        }
        // Inside Chinese e-fapiao seller block (`销售方信息`), `名称：某某公司` is the seller!
        if hints.vendor.is_none() && party_block == 2 {
            if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, "名称") {
                let candidate = if rest.is_empty() {
                    next_line.unwrap_or("")
                } else {
                    rest
                };
                let v = clean_hint_value(candidate);
                if is_plausible_vendor(&v) {
                    hints.vendor = Some(v);
                }
            }
        }

        // Capture explicit App / Application KV row (e.g. Apple App Store `App | Google One`)
        if app_vendor.is_none() {
            for &lbl in ["app", "application"].iter() {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_vendor(&v) && !is_payment_processor_name(&v) {
                        app_vendor = Some(v);
                        break;
                    }
                }
            }
        }

        // Capture Thunderbird / exported-HTML `To: <email>` header recipient fallback (top 15 lines only)
        if header_to_email.is_none() && idx < 15 {
            let rest_opt = strip_label_ascii_kv(t, "to")
                .or_else(|| strip_label_zh_strict_colon(&cjk_t, "收件人"));
            if let Some(rest) = rest_opt {
                let candidate = if rest.is_empty() {
                    next_line.unwrap_or("")
                } else {
                    rest
                };
                if let Some(email) = first_email_token(candidate) {
                    if !email.contains('*') && !is_non_customer_email(&email, sender_domain.as_deref())
                    {
                        header_to_email = Some(email);
                    }
                }
            }
        }

        // 2. Plan KV extraction
        if hints.plan_name.is_none() {
            for &lbl in PLAN_LABELS_EN {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_plan_name(&v) {
                        hints.plan_name = Some(v);
                        break;
                    }
                }
            }
        }
        if hints.plan_name.is_none() {
            for &lbl in PLAN_LABELS_ZH {
                if let Some(rest) = strip_label_zh_delimited(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    let v = clean_hint_value(candidate);
                    if is_plausible_plan_name(&v) {
                        hints.plan_name = Some(v);
                        break;
                    }
                }
            }
        }

        // 3. Account email & label
        if email_account.is_none() {
            if let Some((email, _)) = match_email_at(lines, idx, sender_domain.as_deref()) {
                if !email.contains('*') {
                    email_account = Some(email);
                }
            }
        }
        if fallback_account.is_none() {
            if let Some(lbl) = match_account_label_at(lines, idx, sender_domain.as_deref()) {
                fallback_account = Some(lbl);
            }
        }

        // 4. Tiered bill_date extraction
        if tier1_date.is_none() {
            if let Some((_, _, Some(inline_d))) = match_inline_money_paid_on(t, yen_currency) {
                tier1_date = Some(inline_d);
            }
        }
        if tier1_date.is_none() {
            for &lbl in DATE_LABELS_EN_T1 {
                if let Some(rest) = strip_label_ascii(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier1_date = Some(d);
                        break;
                    }
                }
            }
        }
        if tier1_date.is_none() {
            for &lbl in DATE_LABELS_ZH_T1 {
                if let Some(rest) = strip_label_zh(&cjk_t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier1_date = Some(d);
                        break;
                    }
                }
            }
        }
        if tier1_date.is_none() && tier2_date.is_none() && !is_future_or_renewal_date_line(t) {
            for &lbl in DATE_LABELS_EN_T2 {
                if let Some(rest) = strip_label_ascii_kv(t, lbl) {
                    let candidate = if rest.is_empty() {
                        next_line.unwrap_or("")
                    } else {
                        rest
                    };
                    if let Some(d) = parse_date_token(candidate) {
                        tier2_date = Some(d);
                        break;
                    }
                }
            }
            if tier2_date.is_none() {
                for &lbl in DATE_LABELS_ZH_T2 {
                    if let Some(rest) = strip_label_zh_strict_colon(&cjk_t, lbl) {
                        let candidate = if rest.is_empty() {
                            next_line.unwrap_or("")
                        } else {
                            rest
                        };
                        if let Some(d) = parse_date_token(candidate) {
                            tier2_date = Some(d);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Tier 3 date fallbacks: MIME Date header or Subject/Title date
    let tier3_date = ctx
        .email_headers
        .and_then(|h| h.date.as_deref())
        .and_then(parse_date_token)
        .or_else(|| {
            ctx.email_headers
                .and_then(|h| h.subject.as_deref())
                .and_then(extract_date_from_title_or_subject)
        })
        .or_else(|| {
            ctx.title
                .as_deref()
                .and_then(extract_date_from_title_or_subject)
        });
    hints.bill_date = tier1_date.or(tier2_date).or(tier3_date);

    // Account label fallback chain: explicit email -> explicit label -> MIME recipient -> footer "sent to"
    let mime_recipient_email = ctx.email_headers.and_then(|h| {
        h.delivered_to
            .as_deref()
            .and_then(first_email_token)
            .or_else(|| h.to.as_deref().and_then(first_email_token))
            .filter(|e| !e.contains('*') && !is_non_customer_email(e, sender_domain.as_deref()))
    });
    hints.account_label = email_account
        .or(fallback_account)
        .or(mime_recipient_email)
        .or(header_to_email)
        .or(sentence_recipient_email);

    // Structured 2D HTML table -> flat table -> Chinese `*类别*商品` -> amount-row plan extraction
    let mut item_price_line: Option<String> = None;
    if let Some((table_plan, price_ctx)) = extract_plan_from_html_tables(&ctx.tables, yen_currency)
    {
        if should_prefer_plan_candidate(hints.plan_name.as_deref(), &table_plan) {
            hints.plan_name = Some(table_plan);
        }
        item_price_line = price_ctx;
    }
    if let Some((table_plan, price_ctx)) = extract_plan_from_item_table(lines, yen_currency) {
        if should_prefer_plan_candidate(hints.plan_name.as_deref(), &table_plan) {
            hints.plan_name = Some(table_plan);
        }
        if item_price_line.is_none() {
            item_price_line = price_ctx;
        }
    }
    if hints.plan_name.is_none() {
        if let Some(fapiao_plan) = extract_chinese_tax_category_item(lines) {
            hints.plan_name = Some(fapiao_plan);
        }
    }
    if hints.plan_name.is_none() {
        if let Some((row_plan, price_ctx)) =
            extract_plan_from_amount_row(lines, adopted_amount, yen_currency, &ctx.line_sections)
        {
            hints.plan_name = Some(row_plan);
            if item_price_line.is_none() {
                item_price_line = price_ctx;
            }
        }
    }

    // Prefer explicit third-party `App` row (e.g. `App: Google One`) over storefront `From: Apple`
    if let Some(app) = app_vendor {
        let current_is_storefront = hints
            .vendor
            .as_deref()
            .is_none_or(|v| v.eq_ignore_ascii_case("apple") || is_payment_processor_name(v));
        if current_is_storefront && !app.eq_ignore_ascii_case("apple") {
            hints.vendor = Some(app);
        }
    }

    // Tiered general vendor resolution (structural sources BEFORE any dictionary fallback!)
    // Tier 2: Title / MIME Subject / HTML headings / top 12 body lines (`Receipt from <V>`, `Payment to <V>`, `来自 <V> 的...`)
    if hints.vendor.is_none() {
        let mut title_sources: Vec<&str> = Vec::new();
        if let Some(subj) = ctx.email_headers.and_then(|h| h.subject.as_deref()) {
            title_sources.push(subj);
        }
        if let Some(title) = ctx.title.as_deref() {
            title_sources.push(title);
        }
        for h in &ctx.headings {
            title_sources.push(h.as_str());
        }
        for (idx, l) in lines.iter().take(12).enumerate() {
            if ctx
                .line_sections
                .get(idx)
                .is_none_or(|&s| s != crate::html_dom::LineSection::Footer)
            {
                title_sources.push(l.text.as_str());
            }
        }
        for src in title_sources {
            if let Some(v) = extract_vendor_from_title_or_heading(src) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                    break;
                }
            }
        }
    }

    // Tier 3: MIME `From:` header display name / sender domain
    if hints.vendor.is_none() {
        if let Some(from_hdr) = ctx.email_headers.and_then(|h| h.from.as_deref()) {
            if let Some(v) = extract_sender_display_name(from_hdr) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                }
            }
        }
    }

    // Tier 4: Header `<img alt="...">` logo brand name
    if hints.vendor.is_none() {
        for alt in &ctx.header_img_alts {
            let v = clean_hint_value(alt);
            if is_plausible_vendor(&v) {
                if is_payment_processor_name(&v) {
                    processor_vendor_fallback.get_or_insert(v);
                } else {
                    hints.vendor = Some(v);
                    break;
                }
            }
        }
    }

    // Tier 4.5: Unlabeled top-left sender organization block appearing before `Bill to` /
    // `Billed to` / `Invoice to` / `Customer` on Stripe-style & generic SaaS PDFs/HTMLs.
    if hints.vendor.is_none() {
        if let Some(v) = extract_vendor_before_bill_to(lines, &ctx.line_sections) {
            hints.vendor = Some(v);
        }
    }

    // Tier 5: Word-boundary `KNOWN_VENDORS` strictly scoped to non-footer text (primarily for
    // category enrichment & last-resort vendor resolution when structural cues are absent)
    let non_footer_text = collect_non_footer_text(lines, ctx);
    let non_footer_lower = non_footer_text.to_ascii_lowercase();
    let non_footer_no_powered = non_footer_lower
        .replace("powered by stripe", "")
        .replace("download on the apple app store", "")
        .replace("get it on google play", "")
        .replace("apple pay", "")
        .replace("google pay", "");

    const KNOWN_VENDORS: &[(&str, &str, &str)] = &[
        ("openai", "OpenAI", "AI 工具"),
        ("chatgpt", "OpenAI", "AI 工具"),
        ("anthropic", "Anthropic", "AI 工具"),
        ("claude", "Anthropic", "AI 工具"),
        ("xai", "xAI", "AI 工具"),
        ("grok", "xAI", "AI 工具"),
        ("cursor", "Cursor", "开发工具"),
        ("github", "GitHub", "开发工具"),
        ("jetbrains", "JetBrains", "开发工具"),
        ("vercel", "Vercel", "云服务"),
        ("cloudflare", "Cloudflare", "云服务"),
        ("amazon web services", "AWS", "云服务"),
        ("google cloud", "Google Cloud", "云服务"),
        ("google one", "Google One", "云存储"),
        ("icloud", "Apple iCloud", "云存储"),
        ("apple", "Apple", "数字服务"),
        ("netflix", "Netflix", "影音娱乐"),
        ("spotify", "Spotify", "影音娱乐"),
        ("youtube", "YouTube", "影音娱乐"),
        ("notion", "Notion", "办公效率"),
        ("figma", "Figma", "设计办公"),
        ("adobe", "Adobe", "设计办公"),
        ("microsoft 365", "Microsoft 365", "办公效率"),
        ("dropbox", "Dropbox", "云存储"),
        ("1password", "1Password", "安全工具"),
        ("steam", "Steam", "游戏娱乐"),
        ("阿里云", "阿里云", "云服务"),
        ("腾讯云", "腾讯云", "云服务"),
        ("华为云", "华为云", "云服务"),
        ("百度网盘", "百度网盘", "云存储"),
        ("金山办公", "WPS", "办公效率"),
        ("wps", "WPS", "办公效率"),
        ("哔哩哔哩", "哔哩哔哩", "影音娱乐"),
        ("腾讯视频", "腾讯视频", "影音娱乐"),
        ("爱奇艺", "爱奇艺", "影音娱乐"),
        ("网易云音乐", "网易云音乐", "影音娱乐"),
        ("qq音乐", "QQ音乐", "影音娱乐"),
        ("京东", "京东", "购物会员"),
        ("stripe", "Stripe", "软件服务"),
    ];
    let vendor_and_plan_lower = format!(
        "{} {}",
        hints.vendor.as_deref().unwrap_or(""),
        hints.plan_name.as_deref().unwrap_or("")
    )
    .to_ascii_lowercase();
    for &(needle, display, cat) in KNOWN_VENDORS {
        let matched_vp = if needle.is_ascii() {
            contains_ascii_word(&vendor_and_plan_lower, needle)
        } else {
            vendor_and_plan_lower.contains(needle)
        };
        let matched_doc = if needle.is_ascii() {
            contains_ascii_word(&non_footer_no_powered, needle)
        } else {
            non_footer_text.contains(needle)
        };
        if matched_vp || (hints.vendor.is_none() && matched_doc) {
            if hints.vendor.is_none() {
                if needle == "stripe" {
                    if let Some(proc_vendor) = processor_vendor_fallback.take() {
                        hints.vendor = Some(proc_vendor);
                    } else {
                        hints.vendor = Some(display.to_string());
                    }
                } else {
                    hints.vendor = Some(display.to_string());
                }
            }
            if hints.category.is_none() {
                hints.category = Some(cat.to_string());
            }
            break;
        }
    }
    if hints.vendor.is_none() {
        hints.vendor = processor_vendor_fallback;
    }

    // Tiered billing cycle inference:
    // 1. Adopted period length -> 2. Priority snippets (amount/item/plan) -> 3. Non-footer billing lines (conflict -> None)
    let mut priority_snippets: Vec<&str> = Vec::new();
    if let Some((_, _, excerpt)) = adopted_amount {
        priority_snippets.push(excerpt.as_str());
    }
    if let Some(ref price_ctx) = item_price_line {
        priority_snippets.push(price_ctx.as_str());
    }
    if let Some(ref plan) = hints.plan_name {
        priority_snippets.push(plan.as_str());
    }
    hints.billing_cycle =
        infer_billing_cycle(lines, &ctx.line_sections, period, &priority_snippets);
    hints.promo_schedule = extract_promo_schedule(
        lines,
        &ctx.line_sections,
        adopted_amount,
        hints.bill_date.as_deref(),
        hints.billing_cycle.as_deref(),
        yen_currency,
    );
    hints
}

fn collect_non_footer_text(lines: &[RealLine], ctx: &DocContext<'_>) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(subj) = ctx.email_headers.and_then(|h| h.subject.as_deref()) {
        parts.push(subj);
    }
    if let Some(title) = ctx.title.as_deref() {
        parts.push(title);
    }
    let mut in_implicit_footer = false;
    for (idx, l) in lines.iter().enumerate() {
        if is_implicit_footer_marker(l.text.trim()) {
            in_implicit_footer = true;
        }
        let is_footer = ctx
            .line_sections
            .get(idx)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer)
            || in_implicit_footer;
        if !is_footer {
            parts.push(l.text.as_str());
        }
    }
    parts.join("\n")
}
