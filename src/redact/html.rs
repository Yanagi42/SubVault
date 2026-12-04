use super::core::Redactor;
use super::patterns::{is_only_placeholders, is_sensitive_label};

#[derive(Default)]
pub(super) struct HtmlTableState {
    next_td_sensitive: bool,
    pub(super) inherited_sensitive: bool,
    pub(super) sensitive_td_saw_text: bool,
    pub(super) pending_inline_label: bool,
    pub(super) cell_mode: HtmlCellMode,
}

#[derive(Default)]
pub(super) enum HtmlCellMode {
    #[default]
    None,
    CapturingLabel(String),
    SensitiveTd,
}

pub(super) fn redact_sensitive_html_text(
    decoded: &str,
    redactor: &mut Redactor,
    prefer_inline_placeholder: bool,
) -> String {
    if decoded.trim().is_empty() {
        return decoded.to_string();
    }
    let trimmed = decoded.trim();
    let lead_len = decoded.len() - decoded.trim_start().len();
    let trail_start = decoded.trim_end().len();
    let lead = &decoded[..lead_len];
    let trail = &decoded[trail_start..];
    let after_terms = redactor.redact_custom_terms(trimmed);
    if is_only_placeholders(&after_terms) {
        return format!("{lead}{after_terms}{trail}");
    }
    if prefer_inline_placeholder {
        let after_inline = redactor.redact_inline_patterns(&after_terms);
        if is_only_placeholders(&after_inline) {
            return format!("{lead}{after_inline}{trail}");
        }
    }
    let ph = redactor.field_placeholder(trimmed);
    format!("{lead}{ph}{trail}")
}

pub(super) fn is_standalone_inline_sensitive_label(decoded: &str) -> bool {
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return false;
    }
    let ends_colon = trimmed.ends_with(':') || trimmed.ends_with('：');
    ends_colon && is_sensitive_label(trimmed)
}

pub(super) fn redact_html(html: &str, redactor: &mut Redactor) -> (String, Vec<usize>) {
    let normalized = html.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut i = 0usize;
    let bytes = normalized.as_bytes();
    let mut table_stack = vec![HtmlTableState::default()];
    while i < bytes.len() {
        if normalized[i..].starts_with("<!--") {
            if let Some(rel_end) = normalized[i + 4..].find("-->") {
                redactor.counts.stripped_comments += 1;
                i = i + 4 + rel_end + 3;
                continue;
            } else {
                redactor.counts.stripped_comments += 1;
                break;
            }
        }
        if bytes[i] == b'<' {
            if let Some(end_tag) = find_tag_end(&normalized, i) {
                let tag = &normalized[i..end_tag];
                let (is_closing, is_self_closing, lower_name) = html_tag_info(tag);
                if !is_closing && lower_name == "script" {
                    redactor.counts.stripped_scripts += 1;
                    out.push_str("<!-- [STRIPPED_SCRIPT] -->");
                    i = skip_until_closing_tag(&normalized, end_tag, "script");
                    continue;
                }
                if !is_closing && lower_name == "style" {
                    redactor.counts.stripped_styles += 1;
                    out.push_str("<!-- [STRIPPED_STYLE] -->");
                    i = skip_until_closing_tag(&normalized, end_tag, "style");
                    continue;
                }
                update_html_table_state(&mut table_stack, is_closing, is_self_closing, &lower_name);
                out.push_str(&sanitize_html_tag(tag, redactor));
                i = end_tag;
                continue;
            } else {
                out.push_str("&lt;");
                i += 1;
                continue;
            }
        }
        // Text node until next `<`
        let next_lt = normalized[i..]
            .find('<')
            .map(|rel| i + rel)
            .unwrap_or(normalized.len());
        let text_seg = &normalized[i..next_lt];
        let decoded = html_escape::decode_html_entities(text_seg);
        let state = table_stack.last_mut().expect("table_stack is non-empty");
        if state.inherited_sensitive || matches!(state.cell_mode, HtmlCellMode::SensitiveTd) {
            if !decoded.trim().is_empty() {
                state.sensitive_td_saw_text = true;
            }
            let redacted = redact_sensitive_html_text(&decoded, redactor, false);
            out.push_str(&escape_html_text(&redacted));
        } else if state.pending_inline_label && !decoded.trim().is_empty() {
            state.pending_inline_label = false;
            let redacted = redact_sensitive_html_text(&decoded, redactor, true);
            out.push_str(&escape_html_text(&redacted));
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
                    out.push_str(&escape_html_text(&redacted_seg));
                }
                HtmlCellMode::None | HtmlCellMode::SensitiveTd => {
                    let (redacted_seg, _) = redactor.redact_text_node(&decoded);
                    out.push_str(&escape_html_text(&redacted_seg));
                }
            }
        }
        i = next_lt;
    }
    let redacted_lines: Vec<usize> = out
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            line.contains("[REDACTED_")
                || line.contains("[AMOUNT_")
                || line.contains("[DATE_")
                || line.contains("[STRIPPED_")
        })
        .map(|(idx, _)| idx + 1)
        .collect();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    (out, redacted_lines)
}

pub(super) fn update_html_table_state(
    table_stack: &mut Vec<HtmlTableState>,
    is_closing: bool,
    is_self_closing: bool,
    lower_name: &str,
) {
    if matches!(
        lower_name,
        "br" | "div" | "p" | "tr" | "td" | "th" | "li" | "table" | "hr"
    ) {
        if let Some(top) = table_stack.last_mut() {
            top.pending_inline_label = false;
        }
    }
    match (is_closing, lower_name) {
        (false, "table") if !is_self_closing => {
            let child_inherited = if let Some(top) = table_stack.last_mut() {
                if matches!(top.cell_mode, HtmlCellMode::CapturingLabel(_)) {
                    top.cell_mode = HtmlCellMode::None;
                }
                let sens =
                    top.inherited_sensitive || matches!(top.cell_mode, HtmlCellMode::SensitiveTd);
                if sens {
                    top.sensitive_td_saw_text = true;
                }
                sens
            } else {
                false
            };
            table_stack.push(HtmlTableState {
                inherited_sensitive: child_inherited,
                ..HtmlTableState::default()
            });
        }
        (true, "table") => {
            if table_stack.len() > 1 {
                table_stack.pop();
            } else if let Some(top) = table_stack.last_mut() {
                *top = HtmlTableState::default();
            }
        }
        (_, "tr") => {
            if let Some(top) = table_stack.last_mut() {
                top.cell_mode = HtmlCellMode::None;
                top.next_td_sensitive = false;
                top.sensitive_td_saw_text = false;
            }
        }
        (false, "th") => {
            if let Some(top) = table_stack.last_mut() {
                top.next_td_sensitive = false;
                top.sensitive_td_saw_text = false;
                top.cell_mode = if is_self_closing {
                    HtmlCellMode::None
                } else {
                    HtmlCellMode::CapturingLabel(String::new())
                };
            }
        }
        (false, "td") => {
            if let Some(top) = table_stack.last_mut() {
                if let HtmlCellMode::CapturingLabel(buf) = std::mem::take(&mut top.cell_mode) {
                    if is_sensitive_label(&buf) {
                        top.next_td_sensitive = true;
                    }
                }
                top.sensitive_td_saw_text = false;
                if is_self_closing {
                    top.cell_mode = HtmlCellMode::None;
                } else if top.next_td_sensitive {
                    top.next_td_sensitive = false;
                    top.cell_mode = HtmlCellMode::SensitiveTd;
                } else {
                    top.cell_mode = HtmlCellMode::CapturingLabel(String::new());
                }
            }
        }
        (true, "th" | "td") => {
            if let Some(top) = table_stack.last_mut() {
                let saw_text = top.sensitive_td_saw_text;
                top.sensitive_td_saw_text = false;
                top.next_td_sensitive = match std::mem::take(&mut top.cell_mode) {
                    HtmlCellMode::CapturingLabel(buf) => is_sensitive_label(&buf),
                    // Preserve sensitivity across empty gutter/spacer cells like `<td width="10"></td>`
                    HtmlCellMode::SensitiveTd => !saw_text,
                    HtmlCellMode::None => false,
                };
            }
        }
        _ => {}
    }
}

pub(super) fn escape_html_text(s: &str) -> String {
    if !s.contains(['&', '<', '>']) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn escape_html_attr(s: &str, quote_char: char) -> String {
    if !s.contains(['&', '<', '>', quote_char]) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quote_char == '"' => out.push_str("&quot;"),
            '\'' if quote_char == '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn find_tag_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

pub(super) fn html_tag_info(tag: &str) -> (bool, bool, String) {
    let inner = tag.strip_prefix('<').unwrap_or(tag);
    let inner = inner.strip_suffix('>').unwrap_or(inner).trim();
    if inner.starts_with('!') || inner.starts_with('?') {
        return (false, false, String::new());
    }
    let (is_closing, rest) = if let Some(after_slash) = inner.strip_prefix('/') {
        (true, after_slash.trim_start())
    } else {
        (false, inner)
    };
    let is_self_closing = !is_closing && rest.ends_with('/');
    let name = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':')
        .collect::<String>()
        .to_ascii_lowercase();
    (is_closing, is_self_closing, name)
}

pub(super) fn skip_until_closing_tag(s: &str, from: usize, tag_name: &str) -> usize {
    let lower = s[from..].to_ascii_lowercase();
    let needle = format!("</{tag_name}");
    if let Some(rel) = lower.find(&needle) {
        let abs = from + rel;
        if let Some(end) = s[abs..].find('>') {
            return abs + end + 1;
        }
    }
    s.len()
}

fn sanitize_html_tag(tag: &str, redactor: &mut Redactor) -> String {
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
    let mut chars = body.char_indices();
    let mut name_end = body.len();
    for (idx, ch) in &mut chars {
        if ch.is_ascii_whitespace() {
            name_end = idx;
            break;
        }
    }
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

            const SAFE_STRUCT_ATTRS: &[&str] = &[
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
            ];
            if SAFE_STRUCT_ATTRS.contains(&lower_attr.as_str()) {
                out.push_str(&format!(" {attr_name}={quote_char}{raw_val}{quote_char}"));
            } else if matches!(
                lower_attr.as_str(),
                "href"
                    | "src"
                    | "action"
                    | "poster"
                    | "cite"
                    | "srcset"
                    | "formaction"
                    | "xlink:href"
            ) {
                let ph = redactor.url_placeholder(raw_val);
                out.push_str(&format!(" {attr_name}={quote_char}{ph}{quote_char}"));
            } else if lower_attr == "style" {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_css_value(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            } else {
                let decoded_attr = html_escape::decode_html_entities(raw_val);
                let cleaned = redactor.redact_inline_only(&decoded_attr);
                let escaped = escape_html_attr(&cleaned, quote_char);
                out.push_str(&format!(" {attr_name}={quote_char}{escaped}{quote_char}"));
            }
        } else if !attr_name.is_empty() {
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
