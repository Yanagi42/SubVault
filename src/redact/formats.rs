use serde_json::json;

use crate::engine::csv_ingest::xlsx;
use crate::model::{Fail, EXIT_REJECTED};
use crate::pdf_parse;

use super::core::{reject, Redactor};
use super::html::redact_html;
use super::patterns::{is_only_placeholders, is_sensitive_label};

pub(super) fn redact_email(
    bytes: &[u8],
    redactor: &mut Redactor,
) -> Result<(String, Vec<usize>), Fail> {
    let Some(parsed) = crate::mime::parse_email_or_mhtml(bytes) else {
        return Err(reject("email_redaction_unsupported"));
    };
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut line_no = 0usize;

    let has_any_header = parsed.headers.from.is_some()
        || parsed.headers.to.is_some()
        || parsed.headers.delivered_to.is_some()
        || parsed.headers.subject.is_some()
        || parsed.headers.date.is_some();

    if has_any_header {
        line_no += 1;
        out.push_str("--- EMAIL HEADERS ---\n");
        // Always redact full From/To/Delivered-To header values so personal display names &
        // email addresses never leak, even on forwarded personal receipts.
        for (label, val_opt) in [
            ("From", parsed.headers.from.as_deref()),
            ("To", parsed.headers.to.as_deref()),
            ("Delivered-To", parsed.headers.delivered_to.as_deref()),
        ] {
            if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                line_no += 1;
                let ph = redactor.field_placeholder(val);
                out.push_str(&format!("{label}: {ph}\n"));
                redacted_lines.push(line_no);
            }
        }
        for (label, val_opt) in [
            ("Subject", parsed.headers.subject.as_deref()),
            ("Date", parsed.headers.date.as_deref()),
        ] {
            if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                line_no += 1;
                let (redacted, changed) = redactor.redact_line(&format!("{label}: {val}"));
                if changed {
                    redacted_lines.push(line_no);
                }
                out.push_str(&redacted);
                out.push('\n');
            }
        }
    }

    line_no += 1;
    out.push_str("--- EMAIL BODY ---\n");
    let body_lines: Vec<String> = if let Some(ref html) = parsed.html_body {
        let visible = crate::html_dom::extract_visible_text_lines(html);
        if !visible.is_empty() {
            visible
        } else if let Some(ref plain) = parsed.text_body {
            plain
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .split('\n')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            Vec::new()
        }
    } else if let Some(ref plain) = parsed.text_body {
        plain
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .split('\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    for line in body_lines {
        line_no += 1;
        let (redacted, changed) = redactor.redact_line(&line);
        if changed {
            redacted_lines.push(line_no);
        }
        out.push_str(&redacted);
        out.push('\n');
    }

    if parsed.has_pdf_attachment {
        // Omit attachment filename & binary payload so personal filenames and base64 blobs never leak.
        out.push_str("# attachments: pdf_attachment_omitted\n");
    }

    Ok((out, redacted_lines))
}

fn is_xlsx_sensitive_col_header(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('\u{feff}');
    if is_sensitive_label(trimmed) {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(
        compact.as_str(),
        "交易单号"
            | "商户单号"
            | "商家订单号"
            | "对方账号"
            | "备注"
            | "买家备注"
            | "收款方账号"
            | "付款方账号"
    ) || matches!(
        low.as_str(),
        "order id"
            | "order number"
            | "transaction id"
            | "reference"
            | "memo"
            | "note"
            | "notes"
            | "remark"
            | "remarks"
    )
}

fn is_xlsx_amount_col_header(raw: &str) -> bool {
    let trimmed = raw.trim().trim_matches('\u{feff}');
    let low = trimmed.to_ascii_lowercase();
    let base_low = low.split(['(', '[']).next().unwrap_or(&low).trim();
    trimmed.contains("金额")
        || trimmed.contains("实付")
        || trimmed.contains("余额")
        || trimmed.contains("单价")
        || trimmed.contains("税额")
        || matches!(
            base_low,
            "amount"
                | "total"
                | "total amount"
                | "amount paid"
                | "debit"
                | "credit"
                | "balance"
                | "price"
                | "fee"
                | "tax"
                | "gross"
                | "net"
        )
}

fn redact_bare_amount_cell(cell: &str, redactor: &mut Redactor) -> (String, bool) {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return (String::new(), false);
    }
    let before = redactor.counts.total_redactions();
    let inline = redactor.redact_inline_only(trimmed);
    if redactor.counts.total_redactions() > before {
        return (inline, true);
    }
    let stripped_sign = trimmed
        .strip_prefix(['-', '+', '\u{2212}'])
        .unwrap_or(trimmed);
    let sign = &trimmed[..trimmed.len() - stripped_sign.len()];
    let inner = stripped_sign
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(stripped_sign)
        .trim();
    if crate::real_extract::normalize_amount_text(inner).is_some() {
        let ph = redactor.amount_placeholder(inner);
        let rendered = if stripped_sign.starts_with('(') && stripped_sign.ends_with(')') {
            format!("{sign}({ph})")
        } else {
            format!("{sign}{ph}")
        };
        return (rendered, true);
    }
    (inline, false)
}

pub(super) fn redact_xlsx(
    bytes: &[u8],
    redactor: &mut Redactor,
) -> Result<(String, Vec<usize>), Fail> {
    let rows = xlsx::parse_xlsx_rows(bytes).map_err(|reason| {
        reject("xlsx_redaction_unsupported").extra("xlsx_reason", json!(reason))
    })?;
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut sensitive_cols: Vec<usize> = Vec::new();
    let mut amount_cols: Vec<usize> = Vec::new();
    let mut header_seen = false;

    for (row_idx, row) in rows.iter().enumerate() {
        let line_no = row_idx + 1;
        // Detect the tabular header row once (row with >= 3 non-empty cells containing an amount
        // or date/sensitive column header) so subsequent rows redact bare amounts & PII columns.
        if !header_seen && row.len() >= 3 {
            let has_amt = row.iter().any(|c| is_xlsx_amount_col_header(c));
            let has_meta = row.iter().any(|c| {
                is_xlsx_sensitive_col_header(c)
                    || c.contains("时间")
                    || c.contains("日期")
                    || c.to_ascii_lowercase().contains("date")
            });
            if has_amt && has_meta {
                header_seen = true;
                for (ci, col) in row.iter().enumerate() {
                    if is_xlsx_sensitive_col_header(col) {
                        sensitive_cols.push(ci);
                    }
                    if is_xlsx_amount_col_header(col) {
                        amount_cols.push(ci);
                    }
                }
                let mut cells_out = Vec::with_capacity(row.len());
                let mut row_changed = false;
                for col in row {
                    let (r, ch) = redactor.redact_line(col);
                    row_changed |= ch;
                    cells_out.push(r);
                }
                if row_changed {
                    redacted_lines.push(line_no);
                }
                out.push_str(&cells_out.join(" | "));
                out.push('\n');
                continue;
            }
        }

        let mut cells_out = Vec::with_capacity(row.len());
        let mut row_changed = false;
        for (ci, cell) in row.iter().enumerate() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                cells_out.push(String::new());
                continue;
            }
            if header_seen && sensitive_cols.contains(&ci) {
                let after_terms = redactor.redact_custom_terms(trimmed);
                let replaced = if is_only_placeholders(&after_terms) {
                    after_terms
                } else {
                    redactor.field_placeholder(trimmed)
                };
                row_changed = true;
                cells_out.push(replaced);
            } else if header_seen && amount_cols.contains(&ci) {
                let (r, ch) = redact_bare_amount_cell(trimmed, redactor);
                row_changed |= ch;
                cells_out.push(r);
            } else {
                let (r, ch) = redactor.redact_line(trimmed);
                row_changed |= ch;
                cells_out.push(r);
            }
        }
        if row_changed {
            redacted_lines.push(line_no);
        }
        out.push_str(&cells_out.join(" | "));
        out.push('\n');
    }

    Ok((out, redacted_lines))
}

pub(super) fn redact_xml(
    bytes: &[u8],
    redactor: &mut Redactor,
) -> Result<(String, Vec<usize>), Fail> {
    if let Some(fp) = xlsx::parse_fapiao_xml(bytes) {
        let mut out = String::new();
        let mut redacted_lines = Vec::new();
        let mut line_no = 0usize;

        let mut push_redacted = |line: String, redactor: &mut Redactor| {
            line_no += 1;
            let (redacted, changed) = redactor.redact_line(&line);
            if changed {
                redacted_lines.push(line_no);
            }
            out.push_str(&redacted);
            out.push('\n');
        };

        if let Some(ref inv_type) = fp.invoice_type {
            push_redacted(format!("发票类型：{inv_type}"), redactor);
        }
        if let Some(ref inv_no) = fp.invoice_number {
            push_redacted(format!("发票号码：{inv_no}"), redactor);
        }
        if let Some(ref date) = fp.issue_date {
            push_redacted(format!("开票日期：{date}"), redactor);
        }
        if let Some(ref buyer) = fp.buyer_name {
            push_redacted(format!("购买方名称：{buyer}"), redactor);
        }
        if let Some(ref seller) = fp.seller_name {
            push_redacted(format!("销售方名称：{seller}"), redactor);
        }
        if let Some(ref cat) = fp.item_category {
            push_redacted(format!("商品类别：{cat}"), redactor);
        }
        for item in &fp.item_names {
            push_redacted(format!("项目名称：{item}"), redactor);
        }
        if let Some(ref amt) = fp.amount_text {
            let sign = if fp.is_credit_note { "-" } else { "" };
            push_redacted(format!("价税合计：{sign}¥{amt}"), redactor);
        }
        if let Some(ref remark) = fp.remark {
            let trimmed = remark.trim();
            if !trimmed.is_empty() {
                line_no += 1;
                let ph = redactor.field_placeholder(trimmed);
                out.push_str(&format!("备注：{ph}\n"));
                redacted_lines.push(line_no);
            }
        }
        return Ok((out, redacted_lines));
    }

    let Some((decoded, _)) = crate::html_dom::decode_html_bytes_general(bytes) else {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
            .extra("read_only", json!(true))
            .extra("output_written", json!(false)));
    };
    Ok(redact_html(&decoded, redactor))
}

pub(super) fn redact_pdf(
    bytes: &[u8],
    redactor: &mut Redactor,
) -> Result<(String, Vec<usize>), Fail> {
    let pages = pdf_parse::extract_pages_for_redaction(bytes)
        .map_err(|reason| reject("pdf_redaction_unsupported").extra("pdf_reason", json!(reason)))?;
    let mut out = String::new();
    let mut redacted_lines = Vec::new();
    let mut line_no = 0usize;
    for (page_num, lines) in pages {
        line_no += 1;
        out.push_str(&format!("--- PAGE {page_num} ---\n"));
        for line in lines {
            line_no += 1;
            let (redacted, changed) = redactor.redact_line(&line);
            if changed {
                redacted_lines.push(line_no);
            }
            out.push_str(&redacted);
            out.push('\n');
        }
    }
    Ok((out, redacted_lines))
}

pub(super) fn redact_plain_text(text: &str, redactor: &mut Redactor) -> (String, Vec<usize>) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut redacted_lines = Vec::new();
    for (idx, line) in normalized.split('\n').enumerate() {
        let (redacted, changed) = redactor.redact_line(line);
        if changed {
            redacted_lines.push(idx + 1);
        }
        out.push_str(&redacted);
        out.push('\n');
    }
    if !normalized.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    (out, redacted_lines)
}
