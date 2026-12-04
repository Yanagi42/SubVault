use super::core::{InputKind, LoadedInput, Redactor};
use super::html::{
    escape_html_attr, escape_html_text, find_tag_end, html_tag_info,
    is_standalone_inline_sensitive_label, redact_sensitive_html_text, skip_until_closing_tag,
    update_html_table_state, HtmlCellMode, HtmlTableState,
};
use super::patterns::skip_placeholder;

const PREVIEW_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; form-action 'none'; base-uri 'none'";

const PREVIEW_CHROME_CSS: &str = r#"
html, body {
  margin: 0;
  padding: 0;
  background: #ffffff;
  color: #14171f;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
  line-height: 1.55;
  overflow-wrap: anywhere;
}
.sv-redact-doc-wrap {
  padding: 14px 16px 24px;
}
.sv-mail-hdr {
  margin: 0 0 14px;
  padding: 11px 13px;
  border-radius: 10px;
  background: #f8fafc;
  border: 1px solid #e2e8f0;
  font-size: 12.5px;
  color: #334155;
}
.sv-mail-hdr-row {
  display: flex;
  gap: 8px;
  margin: 3px 0;
  align-items: baseline;
  flex-wrap: wrap;
}
.sv-mail-hdr-k {
  font-weight: 700;
  color: #475569;
  min-width: 68px;
  flex-shrink: 0;
}
.sv-mail-hdr-v {
  flex: 1;
  min-width: 0;
  word-break: break-word;
}
.sv-mail-att-badge {
  display: inline-block;
  margin-top: 6px;
  padding: 2px 8px;
  border-radius: 999px;
  background: #fffbeb;
  border: 1px solid #fde68a;
  color: #92400e;
  font-size: 11.5px;
  font-weight: 600;
}
mark.sv-rp {
  display: inline !important;
  padding: 1px 5px !important;
  margin: 0 1px !important;
  border-radius: 4px !important;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace !important;
  font-size: 0.88em !important;
  font-weight: 600 !important;
  line-height: 1.35 !important;
  text-decoration: none !important;
  border: 1px solid transparent !important;
  white-space: nowrap !important;
}
mark.sv-rp-term { background: #ffe4e6 !important; color: #9f1239 !important; border-color: #fda4af !important; }
mark.sv-rp-field { background: #fef3c7 !important; color: #92400e !important; border-color: #fcd34d !important; }
mark.sv-rp-email { background: #dbeafe !important; color: #1e40af !important; border-color: #93c5fd !important; }
mark.sv-rp-id { background: #ede9fe !important; color: #5b21b6 !important; border-color: #c4b5fd !important; }
mark.sv-rp-amount { background: #d1fae5 !important; color: #065f46 !important; border-color: #6ee7b7 !important; }
mark.sv-rp-date { background: #e0f2fe !important; color: #075985 !important; border-color: #7dd3fc !important; }
mark.sv-rp-url { background: #f1f5f9 !important; color: #475569 !important; border-color: #cbd5e1 !important; }
.sv-img-ph {
  display: inline-block !important;
  padding: 2px 7px !important;
  margin: 2px !important;
  border-radius: 5px !important;
  background: #f1f5f9 !important;
  border: 1px dashed #cbd5e1 !important;
  color: #64748b !important;
  font-size: 11px !important;
  font-style: normal !important;
  line-height: 1.3 !important;
}
"#;

pub(super) fn build_redacted_preview_html(
    loaded: &LoadedInput,
    kind: InputKind,
    redact_terms: &[String],
) -> Option<String> {
    let mut redactor = Redactor::new(redact_terms.to_vec());
    match kind {
        InputKind::Email => {
            let parsed = crate::mime::parse_email_or_mhtml(&loaded.bytes)?;
            let html_body = parsed.html_body.as_deref()?;
            if html_body.trim().is_empty() {
                return None;
            }
            let mut header_rows = String::new();
            for (label, val_opt) in [
                ("发件人", parsed.headers.from.as_deref()),
                ("收件人", parsed.headers.to.as_deref()),
                ("投递至", parsed.headers.delivered_to.as_deref()),
            ] {
                if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                    let ph = redactor.field_placeholder(val);
                    header_rows.push_str(&format!(
                        "<div class=\"sv-mail-hdr-row\"><span class=\"sv-mail-hdr-k\">{label}</span><span class=\"sv-mail-hdr-v\">{}</span></div>",
                        highlight_placeholders_html(&ph)
                    ));
                }
            }
            for (label, val_opt) in [
                ("主题", parsed.headers.subject.as_deref()),
                ("日期", parsed.headers.date.as_deref()),
            ] {
                if let Some(val) = val_opt.map(str::trim).filter(|v| !v.is_empty()) {
                    let (redacted, _) = redactor.redact_line(val);
                    header_rows.push_str(&format!(
                        "<div class=\"sv-mail-hdr-row\"><span class=\"sv-mail-hdr-k\">{label}</span><span class=\"sv-mail-hdr-v\">{}</span></div>",
                        highlight_placeholders_html(&redacted)
                    ));
                }
            }
            if parsed.has_pdf_attachment {
                header_rows.push_str(
                    "<div class=\"sv-mail-att-badge\">含 PDF 附件（脱敏模板已省略原始附件）</div>",
                );
            }
            let header_block = if header_rows.is_empty() {
                String::new()
            } else {
                format!("<div class=\"sv-mail-hdr\">{header_rows}</div>")
            };
            let body_html = redact_html_visual(html_body, &mut redactor);
            Some(wrap_redacted_preview_doc(&header_block, &body_html))
        }
        InputKind::Html => {
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let decoded = if allow_non_utf8 {
                crate::html_dom::decode_html_bytes_general(&loaded.bytes)
            } else {
                crate::engine::html::decode_html_bytes(&loaded.bytes, false)
            };
            let (text, _) = decoded?;
            if text.trim().is_empty() {
                return None;
            }
            let body_html = redact_html_visual(&text, &mut redactor);
            Some(wrap_redacted_preview_doc("", &body_html))
        }
        InputKind::Pdf | InputKind::Xlsx | InputKind::Xml | InputKind::Text => None,
    }
}

fn wrap_redacted_preview_doc(header_block: &str, body_html: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{PREVIEW_CSP}\"><style>{PREVIEW_CHROME_CSS}</style></head><body><div class=\"sv-redact-doc-wrap\">{header_block}{body_html}</div></body></html>"
    )
}

fn redact_html_visual(html: &str, redactor: &mut Redactor) -> String {
    let normalized = html.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 256);
    let mut i = 0usize;
    let bytes = normalized.as_bytes();
    let mut table_stack = vec![HtmlTableState::default()];

    while i < bytes.len() {
        if normalized[i..].starts_with("<!--") {
            if let Some(rel_end) = normalized[i + 4..].find("-->") {
                i = i + 4 + rel_end + 3;
                continue;
            } else {
                break;
            }
        }
        if bytes[i] == b'<' {
            if let Some(end_tag) = find_tag_end(&normalized, i) {
                let tag = &normalized[i..end_tag];
                let (is_closing, is_self_closing, lower_name) = html_tag_info(tag);

                if matches!(
                    lower_name.as_str(),
                    "script" | "iframe" | "object" | "title" | "noscript" | "svg"
                ) {
                    if !is_closing && !is_self_closing {
                        i = skip_until_closing_tag(&normalized, end_tag, &lower_name);
                    } else {
                        i = end_tag;
                    }
                    continue;
                }
                if lower_name == "style" {
                    if !is_closing && !is_self_closing {
                        let close_pos = find_closing_tag_start(&normalized, end_tag, "style");
                        let (css_end, next_i) = match close_pos {
                            Some((c_start, after_close)) => (c_start, after_close),
                            None => (normalized.len(), normalized.len()),
                        };
                        let raw_css = &normalized[end_tag..css_end];
                        let safe_css = sanitize_css_for_redacted_preview(raw_css, redactor);
                        if !safe_css.trim().is_empty() {
                            out.push_str("<style>");
                            out.push_str(&safe_css);
                            out.push_str("</style>");
                        }
                        i = next_i;
                    } else {
                        i = end_tag;
                    }
                    continue;
                }
                // Strip outer document wrapper / unsafe head tags so we emit one clean document.
                if lower_name.is_empty()
                    || matches!(
                        lower_name.as_str(),
                        "html" | "head" | "body" | "meta" | "link" | "base" | "embed"
                    )
                {
                    i = end_tag;
                    continue;
                }
                if lower_name == "img" && !is_closing {
                    out.push_str(&render_redacted_img_placeholder(tag, redactor));
                    i = end_tag;
                    continue;
                }
                update_html_table_state(&mut table_stack, is_closing, is_self_closing, &lower_name);
                out.push_str(&sanitize_visual_html_tag(tag, redactor));
                i = end_tag;
                continue;
            } else {
                out.push_str("&lt;");
                i += 1;
                continue;
            }
        }
        let next_lt = normalized[i..]
            .find('<')
            .map(|rel| i + rel)
            .unwrap_or(normalized.len());
        let text_seg = &normalized[i..next_lt];
        let decoded = html_escape::decode_html_entities(text_seg);
        let state = table_stack.last_mut().expect("table_stack is non-empty");
        let redacted =
            if state.inherited_sensitive || matches!(state.cell_mode, HtmlCellMode::SensitiveTd) {
                if !decoded.trim().is_empty() {
                    state.sensitive_td_saw_text = true;
                }
                redact_sensitive_html_text(&decoded, redactor, false)
            } else if state.pending_inline_label && !decoded.trim().is_empty() {
                state.pending_inline_label = false;
                redact_sensitive_html_text(&decoded, redactor, true)
            } else {
                if is_standalone_inline_sensitive_label(&decoded) {
                    state.pending_inline_label = true;
                }
                match &mut state.cell_mode {
                    HtmlCellMode::CapturingLabel(buf) => {
                        if buf.len() < 256 {
                            buf.push_str(&decoded);
                        }
                        let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                        redacted_seg
                    }
                    HtmlCellMode::None | HtmlCellMode::SensitiveTd => {
                        let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                        redacted_seg
                    }
                }
            };
        out.push_str(&highlight_placeholders_html(&redacted));
        i = next_lt;
    }
    out
}

fn find_closing_tag_start(s: &str, from: usize, tag_name: &str) -> Option<(usize, usize)> {
    let lower = s[from..].to_ascii_lowercase();
    let needle = format!("</{tag_name}");
    let rel = lower.find(&needle)?;
    let abs = from + rel;
    let end = s[abs..].find('>').map(|r| abs + r + 1).unwrap_or(s.len());
    Some((abs, end))
}

fn sanitize_css_for_redacted_preview(css: &str, redactor: &mut Redactor) -> String {
    let mut scrubbed = strip_css_at_imports(css);
    scrubbed = strip_css_fn_call(&scrubbed, "url(", "none");
    scrubbed = strip_css_fn_call(&scrubbed, "expression(", "0");
    let cleaned = redactor.redact_css_value(&scrubbed);
    cleaned.replace("</", "<\\/")
}

fn strip_css_at_imports(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes
            .get(i..i + 7)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"@import"))
        {
            i += 7;
            while i < bytes.len() && bytes[i] != b';' && bytes[i] != b'\n' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b';' {
                i += 1;
            }
            continue;
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_css_fn_call(css: &str, prefix_lower: &str, replacement: &str) -> String {
    let bytes = css.as_bytes();
    let needle = prefix_lower.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes
            .get(i..i + needle.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(needle))
        {
            i += needle.len();
            let mut depth = 1usize;
            let mut quote: Option<u8> = None;
            while i < bytes.len() && depth > 0 {
                let b = bytes[i];
                if let Some(q) = quote {
                    if b == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'(' {
                    depth += 1;
                } else if b == b')' {
                    depth -= 1;
                }
                i += 1;
            }
            out.push_str(replacement);
            continue;
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn render_redacted_img_placeholder(tag: &str, redactor: &mut Redactor) -> String {
    let inner = &tag[1..tag.len().saturating_sub(1)];
    let body = inner.trim().trim_end_matches('/').trim_end();
    let attr_str = body
        .find(char::is_whitespace)
        .map(|pos| body[pos..].trim())
        .unwrap_or("");
    let mut alt_text = String::new();
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ns = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = &attr_str[ns..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let val = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = &attr_str[vs..i];
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                &attr_str[vs..i]
            };
            if name.eq_ignore_ascii_case("alt") {
                let decoded = html_escape::decode_html_entities(val);
                let cleaned = redactor.redact_inline_only(decoded.trim());
                if !cleaned.is_empty() {
                    alt_text = cleaned;
                }
            }
        }
    }
    if alt_text.is_empty() {
        "<span class=\"sv-img-ph\">[图片已隐藏]</span>".to_string()
    } else {
        format!(
            "<span class=\"sv-img-ph\">[图片已隐藏: {}]</span>",
            highlight_placeholders_html(&alt_text)
        )
    }
}

fn sanitize_visual_html_tag(tag: &str, redactor: &mut Redactor) -> String {
    let inner = &tag[1..tag.len() - 1];
    let trimmed = inner.trim();
    if trimmed.starts_with('/') || trimmed.starts_with('!') || trimmed.starts_with('?') {
        return tag.to_string();
    }
    let self_closing = trimmed.ends_with('/');
    let body = if self_closing {
        trimmed[..trimmed.len() - 1].trim_end()
    } else {
        trimmed
    };
    let name_end = body
        .char_indices()
        .find(|(_, ch)| ch.is_ascii_whitespace())
        .map(|(idx, _)| idx)
        .unwrap_or(body.len());
    let tag_name = &body[..name_end];
    let attr_str = body[name_end..].trim();
    if attr_str.is_empty() {
        return if self_closing {
            format!("<{tag_name} />")
        } else {
            format!("<{tag_name}>")
        };
    }

    let mut out = format!("<{tag_name}");
    let bytes = attr_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let attr_name = &attr_str[name_start..i];
        let lower_attr = attr_name.to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let (raw_val, quote_char) =
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let q = bytes[i];
                    i += 1;
                    let v_start = i;
                    while i < bytes.len() && bytes[i] != q {
                        i += 1;
                    }
                    let val = &attr_str[v_start..i];
                    if i < bytes.len() {
                        i += 1;
                    }
                    (val, q as char)
                } else {
                    let v_start = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    (&attr_str[v_start..i], '"')
                };

            // Drop inline event handlers and navigable/network attributes in visual preview.
            if lower_attr.starts_with("on")
                || matches!(
                    lower_attr.as_str(),
                    "href"
                        | "src"
                        | "action"
                        | "poster"
                        | "cite"
                        | "srcset"
                        | "formaction"
                        | "xlink:href"
                        | "background"
                )
            {
                continue;
            }
            if lower_attr == "style" {
                let decoded_style = html_escape::decode_html_entities(raw_val);
                let safe_style = sanitize_css_for_redacted_preview(&decoded_style, redactor);
                let escaped = escape_html_attr(&safe_style, quote_char);
                out.push_str(&format!(" style={quote_char}{escaped}{quote_char}"));
                continue;
            }
            const SAFE_VISUAL_ATTRS: &[&str] = &[
                "colspan",
                "rowspan",
                "align",
                "valign",
                "scope",
                "role",
                "dir",
                "lang",
                "border",
                "cellpadding",
                "cellspacing",
                "width",
                "height",
                "bgcolor",
                "class",
            ];
            if SAFE_VISUAL_ATTRS.contains(&lower_attr.as_str()) {
                let escaped = escape_html_attr(raw_val, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            } else {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_inline_only(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            }
        } else if !attr_name.is_empty() && !lower_attr.starts_with("on") {
            out.push(' ');
            out.push_str(attr_name);
        }
    }
    if self_closing {
        out.push_str(" />");
    } else {
        out.push('>');
    }
    out
}

fn highlight_placeholders_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 32);
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;
    while i < bytes.len() {
        if let Some(end) = skip_placeholder(s, i) {
            if i > plain_start {
                out.push_str(&escape_html_text(&s[plain_start..i]));
            }
            let token = &s[i..end];
            let cls = if token.starts_with("[REDACTED_TERM_") {
                "sv-rp-term"
            } else if token.starts_with("[REDACTED_FIELD_") {
                "sv-rp-field"
            } else if token.starts_with("[REDACTED_EMAIL_") {
                "sv-rp-email"
            } else if token.starts_with("[REDACTED_ID_") {
                "sv-rp-id"
            } else if token.starts_with("[AMOUNT_") {
                "sv-rp-amount"
            } else if token.starts_with("[DATE_") {
                "sv-rp-date"
            } else {
                "sv-rp-url"
            };
            out.push_str("<mark class=\"sv-rp ");
            out.push_str(cls);
            out.push_str("\">");
            out.push_str(&escape_html_text(token));
            out.push_str("</mark>");
            i = end;
            plain_start = end;
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    if plain_start < bytes.len() {
        out.push_str(&escape_html_text(&s[plain_start..]));
    }
    out
}
