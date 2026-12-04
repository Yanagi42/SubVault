use std::collections::BTreeSet;

use serde_json::{json, Map};

use super::account::match_email_at;
use super::amounts::{
    document_has_nonzero_amount_due, match_explicit_paid_amount, match_total_amount,
};
use super::dates::match_period_line;
use super::hints::extract_hints_with_ctx;
use super::money::infer_yen_currency;
use super::text::collapse_cjk_spaces;
use super::types::{
    DocContext, ExtractedHints, RealBillExtraction, RealCandidate, RealLine, MAX_REAL_CANDIDATES,
    REAL_HTML_RULES_VERSION, REAL_OCR_RULES_VERSION, REAL_RULES_VERSION,
};

pub fn extract_real_pdf_from_pages(pages: Vec<(usize, Vec<String>)>) -> RealBillExtraction {
    let page_count = pages.len();
    let mut lines = Vec::new();
    for (page_num, page_lines) in pages {
        for (idx, text) in page_lines.into_iter().enumerate() {
            let page_line = idx + 1;
            lines.push(RealLine {
                locator: json!({
                    "kind": "pdf_real_line",
                    "rules_version": REAL_RULES_VERSION,
                    "pdf_page": page_num,
                    "line_no": page_line,
                    "excerpt": text,
                }),
                text,
            });
        }
    }
    extract_from_lines(&lines, page_count, REAL_RULES_VERSION)
}

pub fn extract_real_html(html: &str) -> RealBillExtraction {
    let doc = crate::html_dom::parse_html_doc(html);
    extract_from_parsed_html_doc(doc, None, REAL_HTML_RULES_VERSION)
}

/// Extracts billing facts and metadata hints from raw `.eml` or `.mhtml`/`.mht` email bytes.
pub fn extract_real_email_bytes(bytes: &[u8]) -> RealBillExtraction {
    let Some(parsed) = crate::mime::parse_email_or_mhtml(bytes) else {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("email_unparsed"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    };

    let mut result = if let Some(ref html) = parsed.html_body {
        let doc = crate::html_dom::parse_html_doc(html);
        let html_res = if !doc.lines.is_empty() || doc.webmail_shell_iframe_only {
            Some(extract_from_parsed_html_doc(
                doc,
                Some(&parsed.headers),
                REAL_HTML_RULES_VERSION,
            ))
        } else {
            None
        };
        let should_try_plain = match &html_res {
            None => true,
            Some(r) => {
                r.status == "no_match"
                    && r.candidates.is_empty()
                    && !matches!(
                        r.reason,
                        Some(
                            "webmail_shell_iframe_only"
                                | "credit_note_total"
                                | "unjudged_order_total"
                        )
                    )
            }
        };
        if should_try_plain {
            if let Some(ref plain) = parsed.text_body {
                let plain_res =
                    extract_from_plain_text(plain, Some(&parsed.headers), REAL_HTML_RULES_VERSION);
                if plain_res.status != "no_match" || !plain_res.candidates.is_empty() {
                    plain_res
                } else {
                    html_res.unwrap_or(plain_res)
                }
            } else {
                html_res.unwrap_or_else(|| RealBillExtraction {
                    status: "no_match",
                    reason: Some("no_matching_lines"),
                    page_count: 1,
                    candidates: Vec::new(),
                    adopt_amount_idx: None,
                    adopt_period_idx: None,
                    hints: ExtractedHints::default(),
                })
            }
        } else {
            html_res.unwrap()
        }
    } else if let Some(ref plain) = parsed.text_body {
        extract_from_plain_text(plain, Some(&parsed.headers), REAL_HTML_RULES_VERSION)
    } else {
        RealBillExtraction {
            status: "no_match",
            reason: Some("no_matching_lines"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        }
    };

    if result.adopt_amount_idx.is_none()
        && result.status == "no_match"
        && parsed.has_pdf_attachment
        && result.reason != Some("webmail_shell_iframe_only")
    {
        result.reason = Some("email_has_pdf_attachment");
    }
    result
}

/// Extracts billing facts and metadata hints from Format 6 plain-text `.txt` bytes
/// (supports UTF-8, UTF-16 BOM, GB18030, Windows-1252).
pub fn extract_real_text_bytes(bytes: &[u8]) -> RealBillExtraction {
    let Some((decoded, _)) = crate::html_dom::decode_html_bytes_general(bytes) else {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("invalid_utf8"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    };
    extract_from_plain_text(&decoded, None, REAL_RULES_VERSION)
}

/// Extracts billing facts and metadata hints from local OCR lines (images / screenshots).
pub fn extract_real_ocr_lines(raw_lines: &[String]) -> RealBillExtraction {
    let mut lines = Vec::with_capacity(raw_lines.len());
    for (idx, raw) in raw_lines.iter().enumerate() {
        let trimmed = crate::html_dom::collapse_ws(raw);
        if trimmed.is_empty() {
            continue;
        }
        lines.push(RealLine {
            locator: json!({
                "kind": "ocr_real_line",
                "rules_version": REAL_OCR_RULES_VERSION,
                "line_no": idx + 1,
                "excerpt": trimmed,
            }),
            text: trimmed,
        });
    }
    let ctx = DocContext::default();
    extract_from_lines_with_ctx(&lines, 1, REAL_OCR_RULES_VERSION, &ctx)
}

fn extract_from_plain_text(
    text: &str,
    email_headers: Option<&crate::mime::EmailHeaders>,
    rules_version: &'static str,
) -> RealBillExtraction {
    let mut lines = Vec::new();
    for (idx, raw_line) in text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .enumerate()
    {
        let trimmed = crate::html_dom::collapse_ws(raw_line);
        if trimmed.is_empty() {
            continue;
        }
        lines.push(RealLine {
            locator: json!({
                "kind": "text_real_line",
                "rules_version": rules_version,
                "line_no": idx + 1,
                "excerpt": trimmed,
            }),
            text: trimmed,
        });
    }
    let ctx = DocContext {
        email_headers,
        ..Default::default()
    };
    extract_from_lines_with_ctx(&lines, 1, rules_version, &ctx)
}

fn extract_from_parsed_html_doc(
    doc: crate::html_dom::ParsedHtmlDoc,
    email_headers: Option<&crate::mime::EmailHeaders>,
    rules_version: &'static str,
) -> RealBillExtraction {
    if doc.webmail_shell_iframe_only {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("webmail_shell_iframe_only"),
            page_count: 1,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    }
    let mut lines = Vec::with_capacity(doc.lines.len());
    let mut line_sections = Vec::with_capacity(doc.lines.len());
    for (idx, dl) in doc.lines.into_iter().enumerate() {
        line_sections.push(dl.section);
        lines.push(RealLine {
            locator: json!({
                "kind": "html_real_line",
                "rules_version": rules_version,
                "line_no": idx + 1,
                "excerpt": dl.text,
            }),
            text: dl.text,
        });
    }
    let ctx = DocContext {
        title: doc.title,
        headings: doc.headings,
        header_img_alts: doc.header_img_alts,
        tables: doc.tables,
        line_sections,
        email_headers,
        webmail_shell_iframe_only: false,
    };
    extract_from_lines_with_ctx(&lines, 1, rules_version, &ctx)
}

pub fn extract_from_lines(
    lines: &[RealLine],
    page_count: usize,
    rules_version: &'static str,
) -> RealBillExtraction {
    extract_from_lines_with_ctx(lines, page_count, rules_version, &DocContext::default())
}

fn extract_from_lines_with_ctx(
    lines: &[RealLine],
    page_count: usize,
    rules_version: &'static str,
    ctx: &DocContext<'_>,
) -> RealBillExtraction {
    if ctx.webmail_shell_iframe_only {
        return RealBillExtraction {
            status: "no_match",
            reason: Some("webmail_shell_iframe_only"),
            page_count,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
            hints: ExtractedHints::default(),
        };
    }

    let joined_lower: String = lines
        .iter()
        .map(|l| l.text.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    let joined_raw: String = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let joined_cjk_norm = collapse_cjk_spaces(&joined_raw);

    let title_subject_lower = [
        ctx.title.as_deref().unwrap_or(""),
        ctx.email_headers
            .and_then(|h| h.subject.as_deref())
            .unwrap_or(""),
    ]
    .join(" ")
    .to_ascii_lowercase();
    let title_subject_raw = [
        ctx.title.as_deref().unwrap_or(""),
        ctx.email_headers
            .and_then(|h| h.subject.as_deref())
            .unwrap_or(""),
    ]
    .join(" ");

    let is_credit_or_refund = joined_lower.contains("credit note")
        || joined_lower.contains("credit memo")
        || joined_lower.contains("refund receipt")
        || joined_lower.contains("refund confirmation")
        || joined_lower.contains("amount refunded")
        || joined_lower.contains("total refunded")
        || joined_lower.contains("refund issued")
        || joined_lower.contains("refund has been")
        || joined_lower.contains("has been refunded")
        || joined_lower.contains("we refunded")
        || joined_lower.contains("we have refunded")
        || joined_lower.contains("refunded to your")
        || joined_lower.contains("order refunded")
        || joined_lower.contains("refund processed")
        || joined_lower.contains("this total is a credit-note total")
        || title_subject_lower.contains("credit note")
        || title_subject_lower.contains("refund")
        || joined_cjk_norm.contains("红字发票")
        || joined_cjk_norm.contains("红字")
        || joined_cjk_norm.contains("负数发票")
        || joined_cjk_norm.contains("销项负数")
        || joined_cjk_norm.contains("已退款")
        || joined_cjk_norm.contains("退款成功")
        || joined_cjk_norm.contains("退款金额")
        || joined_cjk_norm.contains("退款凭证")
        || joined_cjk_norm.contains("退款通知")
        || joined_cjk_norm.contains("退款详情")
        || joined_cjk_norm.contains("原路退回")
        || joined_cjk_norm.contains("退款至")
        || title_subject_raw.contains("退款");

    let is_failed_or_unpaid_doc = joined_lower.contains("order confirmation")
        || joined_lower.contains("payment nature is not stated")
        || joined_lower.contains("proforma")
        || joined_lower.contains("payment failed")
        || joined_lower.contains("payment was declined")
        || joined_lower.contains("payment declined")
        || joined_lower.contains("could not be renewed")
        || joined_lower.contains("could not be processed")
        || joined_lower.contains("unable to process your payment")
        || joined_lower.contains("payment unsuccessful")
        || joined_lower.contains("charge failed")
        || joined_lower.contains("card was declined")
        || joined_lower.contains("unpaid invoice")
        || title_subject_lower.contains("payment failed")
        || title_subject_lower.contains("payment declined")
        || joined_cjk_norm.contains("待付款")
        || joined_cjk_norm.contains("未支付")
        || joined_cjk_norm.contains("待支付")
        || joined_cjk_norm.contains("报价单")
        || joined_cjk_norm.contains("扣款失败")
        || joined_cjk_norm.contains("续费失败")
        || joined_cjk_norm.contains("支付失败")
        || joined_cjk_norm.contains("付款失败");

    // Strip future-tense receipt disclaimers so unpaid invoices or upcoming renewal reminders
    // saying "You will receive a receipt after payment" do not trigger `has_paid_doc_signal`.
    let paid_probe_lower = joined_lower
        .replace("receive a receipt", "")
        .replace("receipt will be", "")
        .replace("receipt available after", "")
        .replace("receipt once paid", "")
        .replace("receipt after payment", "");

    let is_explicit_upcoming_notice = joined_lower.contains("upcoming charge")
        || joined_lower.contains("upcoming renewal")
        || joined_lower.contains("upcoming payment")
        || joined_lower.contains("renewal reminder")
        || joined_lower.contains("due today; ")
        || title_subject_lower.contains("upcoming")
        || title_subject_lower.contains("reminder")
        || joined_cjk_norm.contains("续费提醒")
        || joined_cjk_norm.contains("即将自动续费")
        || joined_cjk_norm.contains("即将扣款")
        || title_subject_raw.contains("续费提醒");

    let is_free_trial_deferral = joined_lower.contains("free trial")
        || joined_lower.contains("no charge today")
        || joined_lower.contains("won't be charged until")
        || joined_lower.contains("will not be charged until");
    let is_subscription_confirmed_doc = !is_free_trial_deferral
        && (paid_probe_lower.contains("subscription confirmed")
            || paid_probe_lower.contains("your subscription is confirmed")
            || paid_probe_lower.contains("confirms your subscription purchase")
            || title_subject_lower.contains("subscription is confirmed")
            || title_subject_lower.contains("subscription confirmed"));

    let title_subject_cjk = collapse_cjk_spaces(&title_subject_raw);
    let has_past_tense_paid_signal = is_subscription_confirmed_doc
        || paid_probe_lower.contains("receipt")
        || paid_probe_lower.contains("order receipt")
        || paid_probe_lower.contains("payment confirmation")
        || paid_probe_lower.contains("invoice paid")
        || paid_probe_lower.contains("status: paid")
        || paid_probe_lower.contains("payment status: paid")
        || paid_probe_lower.contains("invoice status: paid")
        || paid_probe_lower.contains("paid in full")
        || paid_probe_lower.contains("payment successful")
        || paid_probe_lower.contains("charge succeeded")
        || paid_probe_lower.contains("you've been charged")
        || paid_probe_lower.contains("you have been charged")
        || paid_probe_lower.contains("thank you for your payment")
        || paid_probe_lower.contains("thank you for your purchase")
        || paid_probe_lower.contains("thanks for your payment")
        || paid_probe_lower.contains("you sent a payment")
        || paid_probe_lower.contains("has been renewed")
        || paid_probe_lower.contains("successfully renewed")
        || paid_probe_lower.contains("paid on")
        || title_subject_lower.contains("receipt")
        || title_subject_cjk.contains("收据")
        || title_subject_cjk.contains("电子发票")
        || title_subject_cjk.contains("数电票")
        || title_subject_cjk.contains("普通发票")
        || title_subject_cjk.contains("增值税发票")
        || title_subject_cjk.contains("付款成功")
        || title_subject_cjk.contains("支付成功")
        || title_subject_cjk.contains("已续订")
        || title_subject_cjk.contains("购买成功")
        || title_subject_cjk.contains("扣款成功")
        || title_subject_cjk.contains("交易成功")
        || joined_cjk_norm.contains("数电票")
        || joined_cjk_norm.contains("电子发票")
        || joined_cjk_norm.contains("电子普通发票")
        || joined_cjk_norm.contains("增值税普通发票")
        || joined_cjk_norm.contains("增值税专用发票")
        || joined_cjk_norm.contains("普通发票")
        || joined_cjk_norm.contains("支付成功")
        || joined_cjk_norm.contains("付款成功")
        || joined_cjk_norm.contains("交易成功")
        || joined_cjk_norm.contains("购买成功")
        || joined_cjk_norm.contains("扣款成功")
        || joined_cjk_norm.contains("已扣费")
        || joined_cjk_norm.contains("收款成功")
        || joined_cjk_norm.contains("已续订")
        || joined_cjk_norm.contains("续订成功")
        || joined_cjk_norm.contains("续费成功")
        || joined_cjk_norm.contains("已付款")
        || joined_cjk_norm.contains("已支付")
        || joined_cjk_norm.contains("收据");

    let is_soft_upcoming_only = !has_past_tense_paid_signal
        && (joined_lower.contains("will be charged on") || joined_lower.contains("will renew on"));
    let is_upcoming_notice = is_explicit_upcoming_notice || is_soft_upcoming_only;
    let has_paid_doc_signal = !is_explicit_upcoming_notice && has_past_tense_paid_signal;

    let is_unpaid_order = is_failed_or_unpaid_doc || is_upcoming_notice;
    let yen_currency = infer_yen_currency(&joined_lower, &joined_cjk_norm);
    let has_nonzero_amount_due = document_has_nonzero_amount_due(lines, yen_currency);

    let mut candidates: Vec<RealCandidate> = Vec::new();
    let mut explicit_paid: Vec<(usize, String, String)> = Vec::new();
    let mut fallback_totals: Vec<(usize, String, String)> = Vec::new();
    let mut periods: Vec<(usize, String, String)> = Vec::new();

    let mut skip_next = false;
    for i in 0..lines.len() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if candidates.len() >= MAX_REAL_CANDIDATES {
            break;
        }
        let line = &lines[i];
        let text = line.text.trim();
        let is_footer = ctx
            .line_sections
            .get(i)
            .is_some_and(|&s| s == crate::html_dom::LineSection::Footer);

        // 1. Explicit paid amount (same line, inline `$20.00 paid on <date>`, or label on line i + money on line i+1)
        if !is_footer {
            if let Some((cur, amt, used_next)) =
                match_explicit_paid_amount(lines, i, yen_currency, is_subscription_confirmed_doc)
            {
                let excerpt = if used_next {
                    format!("{} {}", text, lines[i + 1].text.trim())
                } else {
                    text.to_string()
                };
                if is_credit_or_refund {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("credit_note_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "credit_note_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if is_failed_or_unpaid_doc
                    || is_upcoming_notice
                    || (amt == "0.00" && has_nonzero_amount_due)
                {
                    // Suppress `$0.00` explicit-paid when a non-zero `Amount due` exists (unpaid invoice!)
                    // or when the document explicitly states payment failed / upcoming renewal.
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unjudged_order_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unjudged_order_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("stated_amount_paid"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    value.insert("rules_version".into(), json!(rules_version));
                    let idx = candidates.len();
                    explicit_paid.push((idx, cur.to_string(), amt));
                    candidates.push(RealCandidate {
                        kind: "stated_amount_paid".into(),
                        usable: true,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                }
                if used_next {
                    skip_next = true;
                }
                continue;
            }
        }

        // 2. Service / billing period
        if !is_footer {
            if let Some((start, end)) = match_period_line(text) {
                let mut value = Map::new();
                value.insert("kind".into(), json!("stated_service_period"));
                value.insert("period_start".into(), json!(start));
                value.insert("period_end".into(), json!(end));
                value.insert("rules_version".into(), json!(rules_version));
                let idx = candidates.len();
                periods.push((idx, start, end));
                candidates.push(RealCandidate {
                    kind: "stated_service_period".into(),
                    usable: true,
                    excerpt: text.to_string(),
                    value,
                    locator: line.locator.clone(),
                });
                continue;
            }
        }

        // 3. Generic Total line (honestly classified!)
        if !is_footer {
            if let Some((cur, amt, used_next)) =
                match_total_amount(lines, i, yen_currency, is_subscription_confirmed_doc)
            {
                let excerpt = if used_next {
                    format!("{} {}", text, lines[i + 1].text.trim())
                } else {
                    text.to_string()
                };
                if is_credit_or_refund {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("credit_note_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "credit_note_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if is_unpaid_order || (amt == "0.00" && has_nonzero_amount_due) {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unjudged_order_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unjudged_order_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else if has_paid_doc_signal {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("stated_amount_paid"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    value.insert("derived_from".into(), json!("paid_document_total"));
                    value.insert("rules_version".into(), json!(rules_version));
                    let idx = candidates.len();
                    fallback_totals.push((idx, cur.to_string(), amt));
                    candidates.push(RealCandidate {
                        kind: "stated_amount_paid".into(),
                        usable: true,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                } else {
                    let mut value = Map::new();
                    value.insert("kind".into(), json!("unresolved_total"));
                    value.insert("currency".into(), json!(cur));
                    value.insert("amount_text".into(), json!(amt));
                    value.insert("payment_verified".into(), json!(false));
                    candidates.push(RealCandidate {
                        kind: "unresolved_total".into(),
                        usable: false,
                        excerpt,
                        value,
                        locator: line.locator.clone(),
                    });
                }
                if used_next {
                    skip_next = true;
                }
                continue;
            }
        }

        // 4. Account email candidate (same line or bounded 1..=5 lookahead after customer header)
        if let Some((email, lines_consumed)) = match_email_at(lines, i, None) {
            let excerpt = if lines_consumed > 0 && i + lines_consumed < lines.len() {
                format!("{} {}", text, lines[i + lines_consumed].text.trim())
            } else {
                text.to_string()
            };
            let masked = email.contains('*');
            let kind = if masked {
                "masked_account_email"
            } else {
                "account_email"
            };
            let mut value = Map::new();
            value.insert("kind".into(), json!(kind));
            value.insert("email".into(), json!(email));
            value.insert("masked".into(), json!(masked));
            value.insert("attributed".into(), json!(false));
            candidates.push(RealCandidate {
                kind: kind.into(),
                usable: false,
                excerpt,
                value,
                locator: line.locator.clone(),
            });
            if lines_consumed == 1 {
                skip_next = true;
            }
        }
    }

    // Resolve amount: prefer explicit paid labels over fallback invoice totals
    let active_amounts = if !explicit_paid.is_empty() {
        for (idx, _, _) in &fallback_totals {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("superseded_by_explicit_paid"));
        }
        &explicit_paid
    } else {
        &fallback_totals
    };

    let mut has_conflict = false;
    let distinct_amounts: BTreeSet<(&str, &str)> = active_amounts
        .iter()
        .map(|(_, c, a)| (c.as_str(), a.as_str()))
        .collect();
    let adopt_amount_idx = if distinct_amounts.len() == 1 {
        let first = active_amounts[0].0;
        for (idx, _, _) in active_amounts.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_amounts.len() > 1 {
        has_conflict = true;
        for (idx, _, _) in active_amounts {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_amounts"));
        }
        None
    } else {
        None
    };

    // Resolve period
    let distinct_periods: BTreeSet<(&str, &str)> = periods
        .iter()
        .map(|(_, s, e)| (s.as_str(), e.as_str()))
        .collect();
    let adopt_period_idx = if distinct_periods.len() == 1 {
        let first = periods[0].0;
        for (idx, _, _) in periods.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_periods.len() > 1 {
        has_conflict = true;
        for (idx, _, _) in &periods {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_periods"));
        }
        None
    } else {
        None
    };

    let period_pair = adopt_period_idx.and_then(|idx| {
        let v = &candidates[idx].value;
        Some((
            v.get("period_start")?.as_str()?.to_string(),
            v.get("period_end")?.as_str()?.to_string(),
        ))
    });
    let adopted_amount = adopt_amount_idx.and_then(|idx| {
        let c = &candidates[idx];
        Some((
            c.value.get("currency")?.as_str()?.to_string(),
            c.value.get("amount_text")?.as_str()?.to_string(),
            c.excerpt.clone(),
        ))
    });
    let hints = extract_hints_with_ctx(
        lines,
        period_pair.as_ref(),
        adopted_amount.as_ref(),
        yen_currency,
        ctx,
    );

    let (status, reason) = if has_conflict {
        ("conflict", Some("conflicting_candidates"))
    } else if adopt_amount_idx.is_some() || adopt_period_idx.is_some() {
        ("matched", None)
    } else if !candidates.is_empty() {
        ("no_match", Some("no_adoptable_statement"))
    } else {
        ("no_match", Some("no_matching_lines"))
    };

    RealBillExtraction {
        status,
        reason,
        page_count,
        candidates,
        adopt_amount_idx,
        adopt_period_idx,
        hints,
    }
}
