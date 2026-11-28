//! Pure-Rust, bounded, HTML5-resilient static HTML parser and structural extractor
//! for Format 6 real-world email receipts and webmail saves.
//!
//! Designed specifically to overcome naive DOM parser failures on real emails:
//! - Proper rawtext scanning for `<script>`, `<style>`, `<noscript>`, `<template>`, `<svg>`
//!   (so JS `for (i = 0; i < n; i++)` never swallows `<body>`).
//! - Full skipping of `<!DOCTYPE ...>` (including XHTML 1.0 `PUBLIC ...`), `<!-- ... -->`,
//!   `<![if ...]>`, `<![CDATA[...]]>`, and `<?xml ...?>`.
//! - Case-insensitive tag names and void elements (`<META>`, `<IMG>`, `<BR>`, `<HR>`, etc.),
//!   `\r`/`\t` tag whitespace, and bounded HTML5 stack unwinding on unclosed tags.
//! - Distinguishes non-overridable CSS subtree hiding (`display:none`, `opacity:0`,
//!   `mso-hide:all`, `hidden`, `aria-hidden="true"`, `max-height:0 + overflow:hidden`,
//!   strikethrough) from inherited properties (`font-size:0`, `visibility:hidden`) that
//!   descendants can override (fixing MJML and responsive multi-column emails).
//! - Preserves `<title>`, headings, header `<img alt>`, structured 2D tables (columnar
//!   metadata header+value grids and multi-line line-item rows), webmail chrome stripping,
//!   and external-`<iframe>` webmail shell detection.

use std::borrow::Cow;

const MAX_NODES: usize = 100_000;
const MAX_DEPTH: usize = 128;
const MAX_LINES: usize = 10_000;
const MAX_TABLES: usize = 512;
const MAX_ATTRS_PER_TAG: usize = 64;
const MAX_UNWIND_STEPS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSection {
    Header,
    Body,
    Footer,
}

#[derive(Clone, Debug)]
pub struct HtmlDocLine {
    pub text: String,
    pub section: LineSection,
    pub is_heading: bool,
    pub from_table: bool,
}

#[derive(Clone, Debug)]
pub struct HtmlTableCell {
    pub lines: Vec<String>,
    pub is_header: bool,
}

#[derive(Clone, Debug)]
pub struct HtmlTableRow {
    pub cells: Vec<HtmlTableCell>,
}

#[derive(Clone, Debug)]
pub struct HtmlTable {
    pub rows: Vec<HtmlTableRow>,
    pub section: LineSection,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedHtmlDoc {
    pub title: Option<String>,
    pub headings: Vec<String>,
    pub header_img_alts: Vec<String>,
    pub tables: Vec<HtmlTable>,
    pub lines: Vec<HtmlDocLine>,
    pub has_external_iframe: bool,
    pub webmail_shell_iframe_only: bool,
    pub scoped_to_webmail_body: bool,
}

// --- Unified Charset-Aware HTML / Text Byte Decoder ---

/// Decodes HTML or text bytes in Format 6 using BOM, `<meta charset>` prescan,
/// UTF-8 fast path, and `encoding_rs` fallbacks (GB18030, Big5, Shift_JIS, EUC-JP,
/// EUC-KR, Windows-1252, ISO-8859-1, etc.) while rejecting binary payloads.
///
/// Returns `Some((decoded_utf8, is_plain_utf8))` where `is_plain_utf8` is `true`
/// only for clean BOM-less UTF-8.
pub fn decode_html_bytes_general(bytes: &[u8]) -> Option<(String, bool)> {
    if bytes.is_empty() {
        return None;
    }
    // 1. UTF-16LE / UTF-16BE BOM
    if bytes.starts_with(&[0xFF, 0xFE]) {
        if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
            return None;
        }
        let (decoded, _, had_errors) = encoding_rs::UTF_16LE.decode(bytes);
        if had_errors || is_binary_text(&decoded, true) {
            return None;
        }
        return Some((decoded.trim_start_matches('\u{feff}').to_string(), false));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
            return None;
        }
        let (decoded, _, had_errors) = encoding_rs::UTF_16BE.decode(bytes);
        if had_errors || is_binary_text(&decoded, true) {
            return None;
        }
        return Some((decoded.trim_start_matches('\u{feff}').to_string(), false));
    }
    // Reject NUL bytes in non-UTF-16 inputs so binary files (PNG/ZIP/PDF) are never accepted
    if bytes.contains(&0) {
        return None;
    }
    // 2. UTF-8 BOM
    if let Some(stripped) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(stripped) {
            if is_binary_text(s, false) {
                return None;
            }
            return Some((s.to_string(), false));
        }
    }
    // 3. Clean BOM-less UTF-8 fast path (preferred even if a browser left a stale <meta charset>)
    if let Ok(s) = std::str::from_utf8(bytes) {
        if is_binary_text(s, false) {
            return None;
        }
        return Some((s.to_string(), true));
    }
    // 4. Declared `<meta charset>` / `<meta http-equiv="Content-Type" content="...; charset=...">`
    if let Some(label) = prescan_meta_charset(bytes) {
        if let Some(enc) = encoding_rs::Encoding::for_label(label.as_bytes()) {
            if enc != encoding_rs::UTF_8
                && enc != encoding_rs::UTF_16LE
                && enc != encoding_rs::UTF_16BE
            {
                let (decoded, _, had_errors) = enc.decode(bytes);
                if !is_binary_text(&decoded, true)
                    && (!had_errors || tiny_replacement_ratio(&decoded))
                {
                    return Some((decoded.into_owned(), false));
                }
            }
        }
    }
    // 5. Fallback: GB18030 (Chinese legacy HTML/emails) -> Windows-1252 (Western legacy HTML/emails)
    let (gb_decoded, _, gb_errors) = encoding_rs::GB18030.decode(bytes);
    if !gb_errors && !is_binary_text(&gb_decoded, true) {
        return Some((gb_decoded.into_owned(), false));
    }
    if !is_binary_text(&gb_decoded, true)
        && tiny_replacement_ratio(&gb_decoded)
        && count_cjk_chars(&gb_decoded) >= 8
    {
        return Some((gb_decoded.into_owned(), false));
    }
    let (win_decoded, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
    if !is_binary_text(&win_decoded, true) {
        return Some((win_decoded.into_owned(), false));
    }
    None
}

/// Decodes arbitrary plain-text bytes (used by Format 6 `.txt` and MIME parts) with an optional
/// MIME `charset` hint.
pub fn decode_bytes_with_charset(bytes: &[u8], charset_hint: Option<&str>) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    if let Some(label) = charset_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(enc) = encoding_rs::Encoding::for_label(label.as_bytes()) {
            if enc == encoding_rs::UTF_8 {
                if let Ok(s) =
                    std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
                {
                    if !is_binary_text(s, false) {
                        return Some(s.to_string());
                    }
                }
            } else if enc == encoding_rs::UTF_16LE || enc == encoding_rs::UTF_16BE {
                if bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
                    let (decoded, _, had_errors) = enc.decode(bytes);
                    if !had_errors && !is_binary_text(&decoded, true) {
                        return Some(decoded.trim_start_matches('\u{feff}').to_string());
                    }
                }
            } else if !bytes.contains(&0) {
                let (decoded, _, had_errors) = enc.decode(bytes);
                if !is_binary_text(&decoded, true)
                    && (!had_errors || tiny_replacement_ratio(&decoded))
                {
                    return Some(decoded.into_owned());
                }
            }
        }
    }
    decode_html_bytes_general(bytes).map(|(s, _)| s)
}

fn tiny_replacement_ratio(s: &str) -> bool {
    let mut total = 0usize;
    let mut repl = 0usize;
    for ch in s.chars() {
        total += 1;
        if ch == '\u{FFFD}' {
            repl += 1;
        }
    }
    total > 0 && repl <= (total / 200).max(2)
}

fn count_cjk_chars(s: &str) -> usize {
    s.chars()
        .filter(|&c| matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF))
        .take(32)
        .count()
}

pub(crate) fn is_binary_text(text: &str, strict_controls: bool) -> bool {
    let mut total = 0usize;
    let mut bad_controls = 0usize;
    for ch in text.chars() {
        if ch == '\0' {
            return true;
        }
        total += 1;
        let code = ch as u32;
        if (code < 0x20 && !matches!(ch, '\t' | '\n' | '\r' | '\u{000c}')) || code == 0x7F {
            bad_controls += 1;
            if strict_controls {
                return true;
            }
        }
    }
    total == 0 || (bad_controls > 0 && bad_controls * 20 >= total)
}

/// Prescans the first 4 KiB of raw bytes for `<meta charset=...>` or
/// `<meta http-equiv="content-type" content="...; charset=...">`.
pub fn prescan_meta_charset(bytes: &[u8]) -> Option<String> {
    let head_len = bytes.len().min(4096);
    let ascii: String = bytes[..head_len]
        .iter()
        .map(|&b| if b < 0x80 { b as char } else { ' ' })
        .collect();
    let lower = ascii.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<meta") {
        let start = pos + rel;
        let after_meta = start + 5;
        if let Some(next_ch) = lower.as_bytes().get(after_meta).copied() {
            if !next_ch.is_ascii_whitespace() && next_ch != b'/' && next_ch != b'>' {
                pos = after_meta;
                continue;
            }
        }
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let tag_lower = &lower[start..start + end_rel + 1];
        if let Some(cs) = extract_charset_from_meta_tag(tag_lower) {
            return Some(cs);
        }
        pos = start + end_rel + 1;
    }
    None
}

fn extract_charset_from_meta_tag(tag_lower: &str) -> Option<String> {
    let mut search = 0usize;
    while let Some(rel) = tag_lower[search..].find("charset") {
        let abs = search + rel;
        let left_ok = abs == 0
            || !tag_lower.as_bytes()[abs - 1].is_ascii_alphanumeric()
                && tag_lower.as_bytes()[abs - 1] != b'-';
        let after = &tag_lower[abs + "charset".len()..];
        let trimmed = after.trim_start_matches([' ', '\t', '\r', '\n']);
        if left_ok {
            if let Some(eq_rest) = trimmed.strip_prefix('=') {
                let val_start = eq_rest.trim_start_matches([' ', '\t', '\r', '\n']);
                let raw_val = if let Some(q) = val_start.strip_prefix('"') {
                    q.split(['"', ';', ' ', '\t', '\r', '\n', '>'])
                        .next()
                        .unwrap_or("")
                } else if let Some(q) = val_start.strip_prefix('\'') {
                    q.split(['\'', ';', ' ', '\t', '\r', '\n', '>'])
                        .next()
                        .unwrap_or("")
                } else {
                    val_start
                        .split([';', ' ', '\t', '\r', '\n', '"', '\'', '/', '>'])
                        .next()
                        .unwrap_or("")
                };
                let cleaned = raw_val.trim();
                if !cleaned.is_empty()
                    && cleaned.len() <= 40
                    && cleaned
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                {
                    return Some(cleaned.to_string());
                }
            }
        }
        search = abs + "charset".len();
    }
    None
}

// --- Lightweight Arena DOM ---

#[derive(Debug)]
struct ElementNode {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<usize>,
}

impl ElementNode {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn has_attr(&self, key: &str) -> bool {
        self.attrs.iter().any(|(k, _)| k == key)
    }
}

#[derive(Debug)]
enum DomNode {
    Element(ElementNode),
    Text(String),
}

struct DomTree {
    nodes: Vec<DomNode>,
    roots: Vec<usize>,
    title: Option<String>,
    has_external_iframe: bool,
    has_frameset: bool,
    raw_webmail_markers: bool,
}

fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "command"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_rawtext_skip_tag(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "noscript" | "template" | "svg" | "textarea"
    )
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "p"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "aside"
            | "nav"
            | "blockquote"
            | "pre"
            | "form"
            | "fieldset"
            | "figure"
            | "figcaption"
            | "address"
            | "hr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "center"
    )
}

fn parse_dom(html: &str) -> DomTree {
    let mut tree = DomTree {
        nodes: Vec::new(),
        roots: Vec::new(),
        title: None,
        has_external_iframe: false,
        has_frameset: false,
        raw_webmail_markers: detect_raw_webmail_markers(html),
    };
    let mut stack: Vec<usize> = Vec::new();
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len && tree.nodes.len() < MAX_NODES {
        if bytes[i] != b'<' {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            let slice = &html[start..i];
            if !slice.is_empty() {
                let decoded = html_escape::decode_html_entities(slice).into_owned();
                let id = push_node(&mut tree, &stack, DomNode::Text(decoded));
                let _ = id;
            }
            continue;
        }

        // Starts with '<'
        if i + 1 >= len {
            break;
        }
        let next = bytes[i + 1];

        // Comment or declaration (`<!-- ... -->`, `<!DOCTYPE ...>`, `<![CDATA[...]]>`, `<![if ...]>`)
        if next == b'!' {
            if html[i..].starts_with("<!--") {
                if let Some(rel) = html[i + 4..].find("-->") {
                    i = i + 4 + rel + 3;
                } else {
                    break;
                }
            } else if html[i..].starts_with("<![CDATA[") {
                if let Some(rel) = html[i + 9..].find("]]>") {
                    i = i + 9 + rel + 3;
                } else {
                    break;
                }
            } else if let Some(rel) = html[i + 2..].find('>') {
                i = i + 2 + rel + 1;
            } else {
                break;
            }
            continue;
        }

        // Processing instruction `<?xml ...?>`
        if next == b'?' {
            if let Some(rel) = html[i + 2..].find('>') {
                i = i + 2 + rel + 1;
            } else {
                break;
            }
            continue;
        }

        // Closing tag `</name ...>`
        if next == b'/' {
            let mut j = i + 2;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let name_start = j;
            while j < len && is_tag_name_byte(bytes[j]) {
                j += 1;
            }
            let close_name = html[name_start..j].to_ascii_lowercase();
            // Advance to '>'
            while j < len && bytes[j] != b'>' {
                j += 1;
            }
            i = if j < len { j + 1 } else { len };
            if !close_name.is_empty() {
                unwind_stack_for_close(&tree.nodes, &mut stack, &close_name);
            }
            continue;
        }

        // Not a valid tag opener (e.g. stray `< ` or `<10` in text) -> treat `<` as literal text
        if !next.is_ascii_alphabetic() {
            push_node(&mut tree, &stack, DomNode::Text("<".to_string()));
            i += 1;
            continue;
        }

        // Opening tag `<name attrs...>`
        let mut j = i + 1;
        let name_start = j;
        while j < len && is_tag_name_byte(bytes[j]) {
            j += 1;
        }
        let tag_name = html[name_start..j].to_ascii_lowercase();
        let (attrs, self_closing, next_i) = parse_tag_attrs(html, j);
        i = next_i;

        // Track external iframes & framesets
        if tag_name == "frameset" || tag_name == "frame" {
            tree.has_frameset = true;
            if let Some((_, src)) = attrs.iter().find(|(k, _)| k == "src") {
                if is_external_frame_src(src) {
                    tree.has_external_iframe = true;
                }
            }
        }
        if tag_name == "iframe" {
            if let Some((_, src)) = attrs.iter().find(|(k, _)| k == "src") {
                if is_external_frame_src(src) {
                    tree.has_external_iframe = true;
                }
            }
            if !self_closing {
                i = skip_rawtext_until_close(html, i, "iframe");
            }
            continue;
        }

        // Capture `<title>...</title>` cleanly (RCDATA)
        if tag_name == "title" {
            if !self_closing {
                let end_pos = find_rawtext_close_start(html, i, "title");
                let raw_title = &html[i..end_pos.0];
                let decoded = collapse_ws(&html_escape::decode_html_entities(raw_title));
                if !decoded.is_empty() && tree.title.is_none() {
                    tree.title = Some(decoded);
                }
                i = end_pos.1;
            }
            continue;
        }

        // Rawtext skipped tags: consume verbatim until matching `</tag>` so JS/CSS `<` never breaks DOM
        if is_rawtext_skip_tag(&tag_name) {
            if !self_closing {
                i = skip_rawtext_until_close(html, i, &tag_name);
            }
            continue;
        }

        // HTML5 implicit auto-closures before inserting element
        auto_close_for_open(&tree.nodes, &mut stack, &tag_name);

        let node = DomNode::Element(ElementNode {
            name: tag_name.clone(),
            attrs,
            children: Vec::new(),
        });
        let id = push_node(&mut tree, &stack, node);
        if !self_closing && !is_void_tag(&tag_name) && stack.len() < MAX_DEPTH {
            stack.push(id);
        }
    }

    tree
}

fn push_node(tree: &mut DomTree, stack: &[usize], node: DomNode) -> usize {
    let id = tree.nodes.len();
    tree.nodes.push(node);
    if let Some(&parent_id) = stack.last() {
        if let Some(DomNode::Element(parent)) = tree.nodes.get_mut(parent_id) {
            parent.children.push(id);
        }
    } else {
        tree.roots.push(id);
    }
    id
}

fn is_tag_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')
}

fn parse_tag_attrs(html: &str, mut j: usize) -> (Vec<(String, String)>, bool, usize) {
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut self_closing = false;

    while j < len {
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= len {
            break;
        }
        if bytes[j] == b'>' {
            j += 1;
            break;
        }
        if bytes[j] == b'/' {
            j += 1;
            if j < len && bytes[j] == b'>' {
                self_closing = true;
                j += 1;
                break;
            }
            continue;
        }
        // Attribute name
        let k_start = j;
        while j < len && !bytes[j].is_ascii_whitespace() && !matches!(bytes[j], b'=' | b'>' | b'/')
        {
            j += 1;
        }
        if j == k_start {
            j += 1;
            continue;
        }
        let key = html[k_start..j].to_ascii_lowercase();
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        let val = if j < len && bytes[j] == b'=' {
            j += 1;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                let quote = bytes[j];
                j += 1;
                let v_start = j;
                while j < len && bytes[j] != quote {
                    j += 1;
                }
                let raw_val = &html[v_start..j];
                if j < len {
                    j += 1;
                }
                decode_attr_if_needed(&key, raw_val)
            } else {
                let v_start = j;
                while j < len && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                    j += 1;
                }
                let raw_val = &html[v_start..j];
                decode_attr_if_needed(&key, raw_val)
            }
        } else {
            String::new()
        };

        if attrs.len() < MAX_ATTRS_PER_TAG && keep_attr(&key) {
            if let Some(existing) = attrs.iter_mut().find(|(k, _)| k == &key) {
                existing.1 = val;
            } else {
                attrs.push((key, val));
            }
        }
    }

    (attrs, self_closing, j)
}

fn keep_attr(key: &str) -> bool {
    matches!(
        key,
        "style"
            | "class"
            | "id"
            | "role"
            | "hidden"
            | "aria-hidden"
            | "aria-label"
            | "alt"
            | "src"
            | "width"
            | "height"
            | "data-message-id"
    )
}

fn decode_attr_if_needed(key: &str, raw: &str) -> String {
    if raw.contains('&') && matches!(key, "alt" | "style" | "aria-label" | "src") {
        html_escape::decode_html_entities(raw).into_owned()
    } else {
        raw.to_string()
    }
}

fn find_rawtext_close_start(html: &str, start: usize, tag_name: &str) -> (usize, usize) {
    let bytes = html.as_bytes();
    let len = bytes.len();
    let needle = tag_name.as_bytes();
    let nlen = needle.len();
    let mut i = start;
    while i + 2 + nlen <= len {
        if bytes[i] == b'<' && bytes[i + 1] == b'/' {
            let mut k = i + 2;
            while k < len && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k + nlen <= len
                && bytes[k..k + nlen].eq_ignore_ascii_case(needle)
                && bytes
                    .get(k + nlen)
                    .is_none_or(|&b| b.is_ascii_whitespace() || b == b'>' || b == b'/')
            {
                let mut end = k + nlen;
                while end < len && bytes[end] != b'>' {
                    end += 1;
                }
                let after = if end < len { end + 1 } else { len };
                return (i, after);
            }
        }
        i += 1;
    }
    (len, len)
}

fn skip_rawtext_until_close(html: &str, start: usize, tag_name: &str) -> usize {
    find_rawtext_close_start(html, start, tag_name).1
}

fn stack_tag_name(nodes: &[DomNode], id: usize) -> Option<&str> {
    match nodes.get(id) {
        Some(DomNode::Element(el)) => Some(el.name.as_str()),
        _ => None,
    }
}

fn auto_close_for_open(nodes: &[DomNode], stack: &mut Vec<usize>, open: &str) {
    match open {
        "body" => {
            if let Some(pos) = stack
                .iter()
                .rposition(|&id| stack_tag_name(nodes, id) == Some("head"))
            {
                stack.truncate(pos);
            }
        }
        "p" => {
            if let Some(pos) = find_in_scope(
                nodes,
                stack,
                &["p"],
                &["td", "th", "table", "div", "li", "body"],
            ) {
                stack.truncate(pos);
            }
        }
        "li" => {
            if let Some(pos) = find_in_scope(nodes, stack, &["li"], &["ul", "ol", "table", "body"])
            {
                stack.truncate(pos);
            }
        }
        "dt" | "dd" => {
            if let Some(pos) = find_in_scope(nodes, stack, &["dt", "dd"], &["dl", "table", "body"])
            {
                stack.truncate(pos);
            }
        }
        "td" | "th" => {
            if let Some(pos) = find_in_scope(nodes, stack, &["td", "th"], &["tr", "table", "body"])
            {
                stack.truncate(pos);
            }
        }
        "tr" => {
            if let Some(pos) = find_in_scope(
                nodes,
                stack,
                &["tr", "td", "th"],
                &["table", "thead", "tbody", "tfoot", "body"],
            ) {
                stack.truncate(pos);
            }
        }
        _ => {}
    }
}

fn find_in_scope(
    nodes: &[DomNode],
    stack: &[usize],
    targets: &[&str],
    barriers: &[&str],
) -> Option<usize> {
    for (idx, &id) in stack.iter().enumerate().rev().take(MAX_UNWIND_STEPS) {
        let Some(name) = stack_tag_name(nodes, id) else {
            continue;
        };
        if targets.contains(&name) {
            return Some(idx);
        }
        if barriers.contains(&name) {
            return None;
        }
    }
    None
}

fn unwind_stack_for_close(nodes: &[DomNode], stack: &mut Vec<usize>, close: &str) {
    let barriers: &[&str] = match close {
        "td" | "th" => &["tr", "table", "body", "html"],
        "tr" => &["table", "body", "html"],
        "thead" | "tbody" | "tfoot" => &["table", "body", "html"],
        "table" => &["body", "html"],
        "li" => &["ul", "ol", "body", "html"],
        "body" | "head" => &["html"],
        _ => &["table", "body", "html"],
    };
    for (idx, &id) in stack.iter().enumerate().rev().take(MAX_UNWIND_STEPS) {
        let Some(name) = stack_tag_name(nodes, id) else {
            continue;
        };
        if name == close {
            stack.truncate(idx);
            return;
        }
        if barriers.contains(&name) {
            return;
        }
    }
}

fn is_external_frame_src(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("about:") || low.starts_with("javascript:") || low.starts_with("data:") {
        return false;
    }
    low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("//")
        || low.starts_with("cid:")
        || low.starts_with("/cgi-bin/")
        || low.contains("readmail")
        || low.ends_with(".html")
        || low.ends_with(".htm")
}

fn detect_raw_webmail_markers(html: &str) -> bool {
    let probe_len = html.len().min(32_768);
    let mut end = probe_len;
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    let low = html[..end].to_ascii_lowercase();
    low.contains("mail.qq.com")
        || low.contains("mail.163.com")
        || low.contains("mail.126.com")
        || low.contains("mail.google.com")
        || low.contains("outlook.live.com")
        || low.contains("outlook.office")
        || low.contains("mainframe")
        || low.contains("readmail")
        || html[..end].contains("QQ邮箱")
        || html[..end].contains("网易邮箱")
}

// --- CSS Visibility & Display Parsing ---

#[derive(Clone, Copy, Debug, Default)]
struct VisState {
    font_size_zero: bool,
    visibility_hidden: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct StyleAnalysis {
    prune_subtree: bool,
    font_size_override: Option<bool>, // Some(true) = zero, Some(false) = non-zero
    visibility_override: Option<bool>, // Some(true) = hidden, Some(false) = visible
    is_block_display: bool,
}

fn analyze_element_style(el: &ElementNode) -> StyleAnalysis {
    let mut out = StyleAnalysis::default();
    if el.has_attr("hidden") {
        out.prune_subtree = true;
        return out;
    }
    if el
        .attr("aria-hidden")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
    {
        out.prune_subtree = true;
        return out;
    }
    let Some(style) = el.attr("style") else {
        return out;
    };

    let mut max_height_zero = false;
    let mut overflow_hidden = false;

    for decl in style.split(';') {
        let Some((raw_prop, raw_val)) = decl.split_once(':') else {
            continue;
        };
        let prop = raw_prop.trim().to_ascii_lowercase();
        let val_low = raw_val.trim().to_ascii_lowercase();
        let val = val_low
            .strip_suffix("!important")
            .map_or(val_low.as_str(), str::trim);
        match prop.as_str() {
            "display" => {
                if val == "none" {
                    out.prune_subtree = true;
                    return out;
                }
                if matches!(
                    val,
                    "block"
                        | "table"
                        | "table-row"
                        | "table-cell"
                        | "list-item"
                        | "flex"
                        | "grid"
                        | "flow-root"
                ) {
                    out.is_block_display = true;
                }
            }
            "mso-hide" if val == "all" => {
                out.prune_subtree = true;
                return out;
            }
            "opacity" if is_css_exact_zero(val, &["%"]) => {
                out.prune_subtree = true;
                return out;
            }
            "text-decoration" | "text-decoration-line" => {
                if val.split_whitespace().any(|tok| tok == "line-through") {
                    out.prune_subtree = true;
                    return out;
                }
            }
            "visibility" => {
                if val == "hidden" || val == "collapse" {
                    out.visibility_override = Some(true);
                } else if val == "visible" {
                    out.visibility_override = Some(false);
                }
            }
            "font-size" => {
                if is_css_exact_zero(val, &["rem", "px", "pt", "em", "%"]) {
                    out.font_size_override = Some(true);
                } else if !val.is_empty() && val != "inherit" {
                    out.font_size_override = Some(false);
                }
            }
            "max-height" if is_css_exact_zero(val, &["rem", "px", "pt", "em", "%"]) => {
                max_height_zero = true;
            }
            "overflow" | "overflow-y" if val == "hidden" => {
                overflow_hidden = true;
            }
            _ => {}
        }
    }

    if max_height_zero && (overflow_hidden || out.visibility_override == Some(true)) {
        out.prune_subtree = true;
    }
    out
}

fn is_css_exact_zero(val: &str, units: &[&str]) -> bool {
    let mut num = val.trim();
    if num.is_empty() {
        return false;
    }
    for unit in units {
        if let Some(before) = num.strip_suffix(unit) {
            num = before.trim();
            break;
        }
    }
    if num.is_empty() {
        return false;
    }
    let mut seen_digit = false;
    let mut seen_dot = false;
    for ch in num.chars() {
        if ch == '0' {
            seen_digit = true;
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return false;
        }
    }
    seen_digit
}

fn is_chrome_element(el: &ElementNode) -> bool {
    if matches!(el.name.as_str(), "nav" | "aside") {
        return true;
    }
    if let Some(role) = el.attr("role") {
        let r = role.trim().to_ascii_lowercase();
        if matches!(
            r.as_str(),
            "navigation"
                | "banner"
                | "search"
                | "toolbar"
                | "complementary"
                | "menubar"
                | "menu"
                | "tablist"
        ) {
            return true;
        }
    }
    false
}

fn is_skipped_element(el: &ElementNode) -> bool {
    matches!(
        el.name.as_str(),
        "head"
            | "script"
            | "style"
            | "noscript"
            | "template"
            | "svg"
            | "meta"
            | "link"
            | "del"
            | "s"
            | "iframe"
    ) || is_chrome_element(el)
}

// --- Webmail Message Body Scoping ---

fn find_webmail_body_roots(tree: &DomTree) -> Vec<usize> {
    // Only scope to a webmail reading-pane container when the document actually looks like
    // a saved webmail SPA (has chrome roles or Gmail/Outlook/QQ/163 markers).
    let mut has_chrome = tree.raw_webmail_markers;
    let mut gmail_bodies = Vec::new();
    let mut gmail_headers = Vec::new();
    let mut outlook_bodies = Vec::new();
    let mut qq_or_163_bodies = Vec::new();

    for (id, node) in tree.nodes.iter().enumerate() {
        let DomNode::Element(el) = node else {
            continue;
        };
        if is_chrome_element(el) {
            has_chrome = true;
        }
        if let Some(cls) = el.attr("class") {
            let classes: Vec<&str> = cls.split_whitespace().collect();
            if classes.contains(&"a3s") {
                gmail_bodies.push(id);
            }
            if classes.contains(&"hP") || classes.contains(&"gE") {
                gmail_headers.push(id);
            }
            if classes.contains(&"netease_mail_readhtml") || classes.contains(&"ReadingPaneContent")
            {
                outlook_bodies.push(id);
            }
        }
        if let Some(aria) = el.attr("aria-label") {
            if aria.eq_ignore_ascii_case("message body") {
                outlook_bodies.push(id);
            }
        }
        if let Some(el_id) = el.attr("id") {
            if matches!(el_id, "mailContentContainer" | "contentDiv" | "qm_con_body") {
                qq_or_163_bodies.push(id);
            }
        }
    }

    if !has_chrome {
        return Vec::new();
    }
    if !gmail_bodies.is_empty() {
        let mut roots = gmail_headers;
        roots.extend(gmail_bodies);
        return roots;
    }
    if !outlook_bodies.is_empty() {
        return outlook_bodies;
    }
    if !qq_or_163_bodies.is_empty() {
        return qq_or_163_bodies;
    }
    Vec::new()
}

// --- Tree Walk -> Structured ParsedHtmlDoc ---

struct WalkCtx {
    doc: ParsedHtmlDoc,
}

impl WalkCtx {
    fn push_line(
        &mut self,
        text: String,
        section: LineSection,
        is_heading: bool,
        from_table: bool,
    ) {
        if self.doc.lines.len() >= MAX_LINES {
            return;
        }
        let folded = collapse_ws(&text);
        if folded.is_empty() {
            return;
        }
        if is_heading && self.doc.headings.len() < 32 {
            self.doc.headings.push(folded.clone());
        }
        self.doc.lines.push(HtmlDocLine {
            text: folded,
            section,
            is_heading,
            from_table,
        });
    }

    fn flush_inline(&mut self, buf: &mut String, section: LineSection, is_heading: bool) {
        if !buf.is_empty() {
            let text = std::mem::take(buf);
            self.push_line(text, section, is_heading, false);
        }
    }
}

pub fn parse_html_doc(html: &str) -> ParsedHtmlDoc {
    let tree = parse_dom(html);
    let mut ctx = WalkCtx {
        doc: ParsedHtmlDoc {
            title: tree.title.clone(),
            has_external_iframe: tree.has_external_iframe,
            ..Default::default()
        },
    };

    let scoped_roots = find_webmail_body_roots(&tree);
    if !scoped_roots.is_empty() {
        let mut scoped_ctx = WalkCtx {
            doc: ParsedHtmlDoc {
                title: tree.title.clone(),
                has_external_iframe: tree.has_external_iframe,
                scoped_to_webmail_body: true,
                ..Default::default()
            },
        };
        walk_nodes(
            &tree,
            &scoped_roots,
            LineSection::Body,
            VisState::default(),
            false,
            0,
            &mut scoped_ctx,
        );
        if !scoped_ctx.doc.lines.is_empty() {
            ctx = scoped_ctx;
        } else {
            walk_nodes(
                &tree,
                &tree.roots,
                LineSection::Body,
                VisState::default(),
                false,
                0,
                &mut ctx,
            );
        }
    } else {
        walk_nodes(
            &tree,
            &tree.roots,
            LineSection::Body,
            VisState::default(),
            false,
            0,
            &mut ctx,
        );
    }

    // Mark webmail external-iframe-only shell when visible body has near-zero content
    if (tree.has_external_iframe || tree.has_frameset)
        && ctx.doc.lines.len() < 8
        && (tree.raw_webmail_markers || tree.has_frameset)
        && !ctx
            .doc
            .lines
            .iter()
            .any(|l| looks_like_has_amount_cue(&l.text))
    {
        ctx.doc.webmail_shell_iframe_only = true;
    }

    ctx.doc
}

pub fn extract_visible_text_lines(html: &str) -> Vec<String> {
    parse_html_doc(html)
        .lines
        .into_iter()
        .map(|l| l.text)
        .collect()
}

pub fn is_webmail_shell_iframe_only(html: &str) -> bool {
    parse_html_doc(html).webmail_shell_iframe_only
}

fn looks_like_has_amount_cue(s: &str) -> bool {
    s.contains('$')
        || s.contains('¥')
        || s.contains('￥')
        || s.contains('€')
        || s.contains('£')
        || s.contains('₩')
        || s.contains('₺')
}

fn walk_nodes(
    tree: &DomTree,
    node_ids: &[usize],
    section: LineSection,
    vis: VisState,
    in_heading: bool,
    depth: usize,
    ctx: &mut WalkCtx,
) {
    if depth >= MAX_DEPTH || ctx.doc.lines.len() >= MAX_LINES {
        return;
    }
    let mut inline_buf = String::new();
    for &id in node_ids {
        let Some(node) = tree.nodes.get(id) else {
            continue;
        };
        match node {
            DomNode::Text(text) => {
                if !vis.font_size_zero && !vis.visibility_hidden {
                    inline_buf.push_str(text);
                }
            }
            DomNode::Element(el) => {
                if is_skipped_element(el) {
                    continue;
                }
                let style = analyze_element_style(el);
                if style.prune_subtree {
                    continue;
                }
                let child_vis = VisState {
                    font_size_zero: style.font_size_override.unwrap_or(vis.font_size_zero),
                    visibility_hidden: style.visibility_override.unwrap_or(vis.visibility_hidden),
                };
                let child_section = if el.name == "footer"
                    || el.attr("class").is_some_and(class_looks_like_footer)
                    || el
                        .attr("id")
                        .is_some_and(|id| id.to_ascii_lowercase().contains("footer"))
                {
                    LineSection::Footer
                } else if el.name == "header" && section != LineSection::Footer {
                    LineSection::Header
                } else {
                    section
                };

                if el.name == "br" {
                    ctx.flush_inline(&mut inline_buf, section, in_heading);
                    continue;
                }
                if el.name == "hr" {
                    ctx.flush_inline(&mut inline_buf, section, in_heading);
                    continue;
                }
                if el.name == "img" {
                    maybe_capture_header_img_alt(el, child_section, ctx);
                    continue;
                }

                // Table handling: preserve structured 2D rows & detect columnar header+value grids!
                if el.name == "table" {
                    ctx.flush_inline(&mut inline_buf, section, in_heading);
                    walk_table(tree, el, child_section, child_vis, depth + 1, ctx);
                    continue;
                }

                let is_heading_tag = matches!(el.name.as_str(), "h1" | "h2" | "h3" | "h4");
                let child_heading = in_heading || is_heading_tag;
                let treat_as_block = is_block_tag(&el.name) || style.is_block_display;

                if treat_as_block || subtree_has_block_or_css_block(tree, &el.children, depth + 1) {
                    ctx.flush_inline(&mut inline_buf, section, in_heading);
                    walk_nodes(
                        tree,
                        &el.children,
                        child_section,
                        child_vis,
                        child_heading,
                        depth + 1,
                        ctx,
                    );
                } else {
                    append_inline(
                        tree,
                        &el.children,
                        child_section,
                        child_vis,
                        child_heading,
                        &mut inline_buf,
                        depth + 1,
                        ctx,
                    );
                }
            }
        }
    }
    ctx.flush_inline(&mut inline_buf, section, in_heading);
}

#[allow(clippy::too_many_arguments)]
fn append_inline(
    tree: &DomTree,
    node_ids: &[usize],
    section: LineSection,
    vis: VisState,
    in_heading: bool,
    buf: &mut String,
    depth: usize,
    ctx: &mut WalkCtx,
) {
    if depth >= MAX_DEPTH || ctx.doc.lines.len() >= MAX_LINES {
        return;
    }
    for &id in node_ids {
        let Some(node) = tree.nodes.get(id) else {
            continue;
        };
        match node {
            DomNode::Text(text) => {
                if !vis.font_size_zero && !vis.visibility_hidden {
                    buf.push_str(text);
                }
            }
            DomNode::Element(el) => {
                if is_skipped_element(el) {
                    continue;
                }
                let style = analyze_element_style(el);
                if style.prune_subtree {
                    continue;
                }
                let child_vis = VisState {
                    font_size_zero: style.font_size_override.unwrap_or(vis.font_size_zero),
                    visibility_hidden: style.visibility_override.unwrap_or(vis.visibility_hidden),
                };
                if el.name == "br" {
                    ctx.flush_inline(buf, section, in_heading);
                    continue;
                }
                if el.name == "img" {
                    maybe_capture_header_img_alt(el, section, ctx);
                    continue;
                }
                if style.is_block_display || is_block_tag(&el.name) {
                    ctx.flush_inline(buf, section, in_heading);
                    walk_nodes(
                        tree,
                        &el.children,
                        section,
                        child_vis,
                        in_heading,
                        depth + 1,
                        ctx,
                    );
                } else {
                    append_inline(
                        tree,
                        &el.children,
                        section,
                        child_vis,
                        in_heading,
                        buf,
                        depth + 1,
                        ctx,
                    );
                }
            }
        }
    }
}

fn subtree_has_block_or_css_block(tree: &DomTree, node_ids: &[usize], depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for &id in node_ids {
        if let Some(DomNode::Element(el)) = tree.nodes.get(id) {
            if is_skipped_element(el) {
                continue;
            }
            let style = analyze_element_style(el);
            if style.prune_subtree {
                continue;
            }
            if is_block_tag(&el.name) || style.is_block_display {
                return true;
            }
            if subtree_has_block_or_css_block(tree, &el.children, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn class_looks_like_footer(cls: &str) -> bool {
    cls.split_whitespace().any(|tok| {
        let low = tok.to_ascii_lowercase();
        low == "footer"
            || low.ends_with("-footer")
            || low.ends_with("_footer")
            || low.starts_with("footer-")
            || low.starts_with("email-footer")
    })
}

fn maybe_capture_header_img_alt(el: &ElementNode, section: LineSection, ctx: &mut WalkCtx) {
    if section == LineSection::Footer
        || ctx.doc.lines.len() > 12
        || ctx.doc.header_img_alts.len() >= 8
    {
        return;
    }
    if el
        .attr("width")
        .is_some_and(|w| matches!(w.trim(), "0" | "1" | "1px"))
        || el
            .attr("height")
            .is_some_and(|h| matches!(h.trim(), "0" | "1" | "1px"))
    {
        return;
    }
    let Some(raw_alt) = el.attr("alt") else {
        return;
    };
    let mut alt = collapse_ws(raw_alt);
    for suffix in [" logo", " Logo", " LOGO", " icon", " Icon", " wordmark"] {
        if let Some(stripped) = alt.strip_suffix(suffix) {
            alt = stripped.trim().to_string();
        }
    }
    let char_len = alt.chars().count();
    if !(2..=48).contains(&char_len) {
        return;
    }
    let low = alt.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "logo"
            | "icon"
            | "image"
            | "img"
            | "banner"
            | "avatar"
            | "header"
            | "divider"
            | "spacer"
            | "tracking"
            | "pixel"
            | "checkmark"
            | "check"
            | "facebook"
            | "twitter"
            | "instagram"
            | "linkedin"
            | "youtube"
            | "tiktok"
            | "wechat"
            | "weibo"
            | "app store"
            | "google play"
            | "download on the app store"
            | "get it on google play"
    ) {
        return;
    }
    if !ctx
        .doc
        .header_img_alts
        .iter()
        .any(|x| x.eq_ignore_ascii_case(&alt))
    {
        ctx.doc.header_img_alts.push(alt);
    }
}

// --- Structured Table Extraction ---

fn collect_direct_tr_nodes(tree: &DomTree, table: &ElementNode) -> Vec<(usize, LineSection)> {
    let mut out = Vec::new();
    for &child_id in &table.children {
        let Some(DomNode::Element(child)) = tree.nodes.get(child_id) else {
            continue;
        };
        if is_skipped_element(child) || analyze_element_style(child).prune_subtree {
            continue;
        }
        if child.name == "tr" {
            out.push((child_id, LineSection::Body));
        } else if matches!(child.name.as_str(), "thead" | "tbody" | "tfoot") {
            for &grand_id in &child.children {
                if let Some(DomNode::Element(g)) = tree.nodes.get(grand_id) {
                    if g.name == "tr"
                        && !is_skipped_element(g)
                        && !analyze_element_style(g).prune_subtree
                    {
                        out.push((grand_id, LineSection::Body));
                    }
                }
            }
        }
    }
    out
}

fn element_has_nested_table_or_list(tree: &DomTree, node_ids: &[usize], depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for &id in node_ids {
        if let Some(DomNode::Element(el)) = tree.nodes.get(id) {
            if is_skipped_element(el) || analyze_element_style(el).prune_subtree {
                continue;
            }
            if matches!(
                el.name.as_str(),
                "table" | "thead" | "tbody" | "tfoot" | "tr" | "ul" | "ol" | "dl"
            ) {
                return true;
            }
            if element_has_nested_table_or_list(tree, &el.children, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn extract_leaf_tr(
    tree: &DomTree,
    tr: &ElementNode,
    section: LineSection,
    vis: VisState,
    depth: usize,
    ctx: &mut WalkCtx,
) -> Option<HtmlTableRow> {
    let mut cells = Vec::new();
    let mut saw_cell = false;
    for &child_id in &tr.children {
        let Some(DomNode::Element(child)) = tree.nodes.get(child_id) else {
            continue;
        };
        if is_skipped_element(child) {
            continue;
        }
        let style = analyze_element_style(child);
        if style.prune_subtree {
            continue;
        }
        if child.name == "td" || child.name == "th" {
            saw_cell = true;
            if element_has_nested_table_or_list(tree, &child.children, depth + 1) {
                return None;
            }
            let cell_vis = VisState {
                font_size_zero: style.font_size_override.unwrap_or(vis.font_size_zero),
                visibility_hidden: style.visibility_override.unwrap_or(vis.visibility_hidden),
            };
            let mut sub_ctx = WalkCtx {
                doc: ParsedHtmlDoc::default(),
            };
            walk_nodes(
                tree,
                &child.children,
                section,
                cell_vis,
                false,
                depth + 1,
                &mut sub_ctx,
            );
            for h in sub_ctx.doc.headings {
                if ctx.doc.headings.len() < 32 {
                    ctx.doc.headings.push(h);
                }
            }
            for alt in sub_ctx.doc.header_img_alts {
                if ctx.doc.header_img_alts.len() < 8
                    && !ctx
                        .doc
                        .header_img_alts
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(&alt))
                {
                    ctx.doc.header_img_alts.push(alt);
                }
            }
            let lines: Vec<String> = sub_ctx.doc.lines.into_iter().map(|l| l.text).collect();
            cells.push(HtmlTableCell {
                lines,
                is_header: child.name == "th",
            });
        } else if is_block_tag(&child.name) {
            return None;
        }
    }
    if saw_cell {
        Some(HtmlTableRow { cells })
    } else {
        None
    }
}

fn walk_table(
    tree: &DomTree,
    table: &ElementNode,
    section: LineSection,
    vis: VisState,
    depth: usize,
    ctx: &mut WalkCtx,
) {
    if depth >= MAX_DEPTH || ctx.doc.lines.len() >= MAX_LINES {
        return;
    }
    let tr_list = collect_direct_tr_nodes(tree, table);
    if tr_list.is_empty() {
        // Malformed table with content directly inside `<table>`
        walk_nodes(tree, &table.children, section, vis, false, depth + 1, ctx);
        return;
    }

    let mut pending_rows: Vec<HtmlTableRow> = Vec::new();
    for (tr_id, _) in tr_list {
        let Some(DomNode::Element(tr)) = tree.nodes.get(tr_id) else {
            continue;
        };
        let tr_style = analyze_element_style(tr);
        if tr_style.prune_subtree {
            continue;
        }
        let tr_vis = VisState {
            font_size_zero: tr_style.font_size_override.unwrap_or(vis.font_size_zero),
            visibility_hidden: tr_style
                .visibility_override
                .unwrap_or(vis.visibility_hidden),
        };
        let tr_section = if tr.attr("class").is_some_and(class_looks_like_footer) {
            LineSection::Footer
        } else {
            section
        };
        if let Some(row) = extract_leaf_tr(tree, tr, tr_section, tr_vis, depth + 1, ctx) {
            pending_rows.push(row);
        } else {
            flush_table_rows(&mut pending_rows, section, ctx);
            walk_nodes(
                tree,
                &tr.children,
                tr_section,
                tr_vis,
                false,
                depth + 1,
                ctx,
            );
        }
    }
    flush_table_rows(&mut pending_rows, section, ctx);
}

fn flush_table_rows(rows: &mut Vec<HtmlTableRow>, section: LineSection, ctx: &mut WalkCtx) {
    if rows.is_empty() {
        return;
    }
    let taken = std::mem::take(rows);

    // Emit lines from the structured 2D table, pairing columnar metadata grids cleanly!
    let mut r = 0usize;
    while r < taken.len() {
        // Check for columnar metadata header + value row pair (e.g. Stripe `AMOUNT PAID | DATE PAID | PAYMENT METHOD`,
        // Apple `DATE | ORDER ID | DOCUMENT NO.`, 2-col `Order date | Your account`)
        if r + 1 < taken.len() && is_columnar_metadata_pair(&taken[r], &taken[r + 1]) {
            let hdr_cells = non_empty_cells(&taken[r]);
            let val_cells = non_empty_cells(&taken[r + 1]);
            for (hc, vc) in hdr_cells.iter().zip(val_cells.iter()) {
                let key = &hc.lines[0];
                let sep = if key.ends_with(':') || key.ends_with('：') {
                    " "
                } else {
                    ": "
                };
                ctx.push_line(format!("{key}{sep}{}", vc.lines[0]), section, false, true);
                for extra in vc.lines.iter().skip(1) {
                    ctx.push_line(extra.clone(), section, false, true);
                }
            }
            r += 2;
            continue;
        }

        let ne = non_empty_cells(&taken[r]);
        let is_header_row = ne.len() >= 2
            && ne.iter().all(|c| c.lines.len() == 1)
            && (ne.iter().all(|c| c.is_header)
                || (ne.iter().any(|c| is_line_item_header_cell(&c.lines[0]))
                    && ne.iter().all(|c| {
                        is_line_item_header_cell(&c.lines[0])
                            || is_metadata_column_header(&c.lines[0])
                    })));
        if is_header_row {
            let joined = ne
                .iter()
                .map(|c| c.lines[0].as_str())
                .collect::<Vec<_>>()
                .join("  ");
            ctx.push_line(joined, section, false, true);
        } else if ne.len() == 2
            && ne[0].lines.len() == 1
            && ne[1].lines.len() == 1
            && !has_embedded_kv_colon(&ne[0].lines[0])
            && !has_embedded_kv_colon(&ne[1].lines[0])
            && ne[0].lines[0].chars().count() <= 80
            && !(is_metadata_column_header(&ne[0].lines[0])
                && is_metadata_column_header(&ne[1].lines[0]))
        {
            let sep = if ne[0].lines[0].ends_with(':') || ne[0].lines[0].ends_with('：') {
                " "
            } else {
                ": "
            };
            ctx.push_line(
                format!("{}{sep}{}", ne[0].lines[0], ne[1].lines[0]),
                section,
                false,
                true,
            );
        } else {
            for cell in ne {
                for line in &cell.lines {
                    ctx.push_line(line.clone(), section, false, true);
                }
            }
        }
        r += 1;
    }

    if ctx.doc.tables.len() < MAX_TABLES {
        ctx.doc.tables.push(HtmlTable {
            rows: taken,
            section,
        });
    }
}

fn non_empty_cells(row: &HtmlTableRow) -> Vec<&HtmlTableCell> {
    row.cells.iter().filter(|c| !c.lines.is_empty()).collect()
}

fn is_columnar_metadata_pair(hdr: &HtmlTableRow, val: &HtmlTableRow) -> bool {
    let hc = non_empty_cells(hdr);
    let vc = non_empty_cells(val);
    if hc.len() < 2 || hc.len() != vc.len() {
        return false;
    }
    if !hc.iter().all(|c| c.lines.len() == 1) {
        return false;
    }
    // Never treat an `Item | Price` / `Description | Qty | Amount` line-item header as metadata KV!
    if hc.iter().any(|c| is_line_item_header_cell(&c.lines[0])) {
        return false;
    }
    let meta_hits = hc
        .iter()
        .filter(|c| is_metadata_column_header(&c.lines[0]))
        .count();
    let val_is_not_hdr = !vc
        .iter()
        .all(|c| c.lines.len() == 1 && is_metadata_column_header(&c.lines[0]));
    val_is_not_hdr && ((hc.len() == 2 && meta_hits == 2) || (hc.len() >= 3 && meta_hits >= 2))
}

fn is_line_item_header_cell(s: &str) -> bool {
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
            | "qty"
            | "quantity"
            | "unit price"
            | "price"
            | "rate"
    ) || matches!(
        trimmed,
        "项" | "项目"
            | "项目名称"
            | "商品"
            | "商品名称"
            | "商品说明"
            | "服务名称"
            | "单价"
            | "价格"
            | "数量"
            | "规格型号"
    )
}

pub(crate) fn is_metadata_column_header(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "amount paid"
            | "total paid"
            | "amount charged"
            | "total"
            | "date paid"
            | "payment date"
            | "order date"
            | "invoice date"
            | "receipt date"
            | "date issued"
            | "date of issue"
            | "purchase date"
            | "billing date"
            | "date"
            | "payment method"
            | "paid with"
            | "order id"
            | "order number"
            | "order no."
            | "order no"
            | "invoice number"
            | "invoice no."
            | "invoice no"
            | "receipt number"
            | "document no."
            | "document no"
            | "transaction id"
            | "apple id"
            | "apple account"
            | "your account"
            | "google account"
            | "account"
            | "account name"
            | "account email"
            | "billed to"
            | "bill to"
            | "status"
            | "payment status"
            | "billing period"
            | "service period"
    ) || matches!(
        trimmed,
        "实付金额"
            | "实付款"
            | "支付金额"
            | "付款金额"
            | "扣款金额"
            | "总计"
            | "合计"
            | "订购日期"
            | "订单日期"
            | "开票日期"
            | "账单日期"
            | "支付时间"
            | "付款时间"
            | "交易时间"
            | "下单时间"
            | "日期"
            | "付款方式"
            | "支付方式"
            | "订单号"
            | "订单编号"
            | "订单 id"
            | "文稿编号"
            | "交易单号"
            | "您的账号"
            | "你的账号"
            | "账号"
            | "账户"
            | "apple 账户"
            | "计费对象"
            | "状态"
    )
}

pub(crate) fn has_embedded_kv_colon(s: &str) -> bool {
    // Reject merging two cells when a cell already contains an inline `Label: Value` or `Label:Value`
    // (while ignoring timestamps like `10:23` and URLs like `https://`).
    if let Some((left, right)) = s.split_once('：') {
        if !left.trim().is_empty() && !right.trim().is_empty() {
            return true;
        }
    }
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b':' || idx == 0 || idx + 1 >= bytes.len() {
            continue;
        }
        let prev = bytes[idx - 1];
        let next = bytes[idx + 1];
        // Skip timestamps `10:23` and URL schemes `http://`
        if prev.is_ascii_digit() && next.is_ascii_digit() {
            continue;
        }
        if s[idx..].starts_with("://") {
            continue;
        }
        let left = s[..idx].trim();
        let right = s[idx + 1..].trim();
        if !left.is_empty() && !right.is_empty() && left.chars().count() <= 40 {
            return true;
        }
    }
    false
}

pub(crate) fn is_zero_width_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}'
    )
}

pub(crate) fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if is_zero_width_char(ch) {
            continue;
        }
        if ch.is_whitespace() || ch == '\u{00a0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Helper for callers needing a lightweight `Cow<str>` clean title without webmail app suffixes.
pub fn strip_webmail_title_suffix(title: &str) -> Cow<'_, str> {
    let trimmed = title.trim();
    for marker in [
        " - Gmail",
        " - Google Mail",
        " - Outlook",
        " - QQ邮箱",
        " - 网易邮箱",
        " - 163网易免费邮",
        " - Yahoo Mail",
        " - Fastmail",
        " - Proton Mail",
    ] {
        if let Some(before) = trimmed.strip_suffix(marker) {
            // Gmail titles often look like: `Subject - user@gmail.com - Gmail`
            let cleaned = if let Some((subj, tail)) = before.rsplit_once(" - ") {
                if tail.contains('@') && !subj.trim().is_empty() {
                    subj.trim()
                } else {
                    before.trim()
                }
            } else {
                before.trim()
            };
            return Cow::Owned(cleaned.to_string());
        }
    }
    Cow::Borrowed(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_script_lt_uppercase_void_tags_xhtml_doctype_and_unclosed_hidden_spans() {
        let html = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" ",
            "\"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">\r\n",
            "<HTML><HEAD><META http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">",
            "<TITLE>Receipt from Kestrel Cloud - user@gmail.com - Gmail</TITLE>",
            "<SCRIPT>for (var i = 0; i < items.length; i++) { var s = \"<div>\"; }</SCRIPT>",
            "</HEAD><BODY>",
            "<div style=\"display:none\"><span>Hidden preheader $999.00</div>",
            "<H1>Receipt from Kestrel Cloud</H1>",
            "<IMG src=\"logo.png\" alt=\"Kestrel Cloud Logo\"><BR>",
            "<P>Amount paid: $29.00</P>",
            "</BODY></HTML>"
        );
        let doc = parse_html_doc(html);
        assert_eq!(
            doc.title.as_deref().map(strip_webmail_title_suffix),
            Some(Cow::Borrowed("Receipt from Kestrel Cloud"))
        );
        assert_eq!(doc.header_img_alts, vec!["Kestrel Cloud"]);
        let texts: Vec<&str> = doc.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(!texts.iter().any(|l| l.contains("UBLIC")), "{texts:?}");
        assert!(!texts.iter().any(|l| l.contains("999.00")), "{texts:?}");
        assert!(texts.contains(&"Receipt from Kestrel Cloud"), "{texts:?}");
        assert!(texts.contains(&"Amount paid: $29.00"), "{texts:?}");
    }

    #[test]
    fn preserves_mjml_font_size_zero_wrappers_and_display_block_spans() {
        let html = r#"<html><body>
          <table><tr><td style="direction:ltr;font-size:0px;padding:20px 0;">
            hidden-whitespace-text
            <div style="font-size:14px;">
              <span style="display:block;">Amount Paid</span>
              <span style="display:block;">$32.48</span>
              <span style="display:block;">Order date: Oct 15, 2026</span>
              <span style="display:block;">Order number: GPA.1234</span>
            </div>
          </td></tr></table>
          <div style="font-size:0px;">Pure zero hidden $888.00</div>
          <div style="max-height:0px; overflow:hidden;">Overflow hidden $777.00</div>
        </body></html>"#;
        let doc = parse_html_doc(html);
        let texts: Vec<&str> = doc.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"Amount Paid"), "{texts:?}");
        assert!(texts.contains(&"$32.48"), "{texts:?}");
        assert!(texts.contains(&"Order date: Oct 15, 2026"), "{texts:?}");
        assert!(!texts.iter().any(|l| l.contains("888.00")), "{texts:?}");
        assert!(!texts.iter().any(|l| l.contains("777.00")), "{texts:?}");
        assert!(
            !texts.iter().any(|l| l.contains("hidden-whitespace")),
            "{texts:?}"
        );
    }

    #[test]
    fn pairs_columnar_metadata_grids_and_detects_webmail_iframe_shell() {
        let stripe_grid = r#"<html><body>
          <table>
            <tr><th>AMOUNT PAID</th><th>DATE PAID</th><th>PAYMENT METHOD</th></tr>
            <tr><td>$20.00</td><td>Oct 15, 2026</td><td>Visa - 4242</td></tr>
          </table>
        </body></html>"#;
        let doc = parse_html_doc(stripe_grid);
        let texts: Vec<&str> = doc.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"AMOUNT PAID: $20.00"), "{texts:?}");
        assert!(texts.contains(&"DATE PAID: Oct 15, 2026"), "{texts:?}");
        assert!(texts.contains(&"PAYMENT METHOD: Visa - 4242"), "{texts:?}");

        let qq_shell = r#"<html><head><title>QQ邮箱</title></head><body>
          <nav>收件箱 已发送 草稿箱</nav>
          <iframe id="mainFrame" src="https://mail.qq.com/cgi-bin/readmail?id=123"></iframe>
        </body></html>"#;
        let shell_doc = parse_html_doc(qq_shell);
        assert!(shell_doc.has_external_iframe);
        assert!(shell_doc.webmail_shell_iframe_only);
    }

    #[test]
    fn decodes_win1252_big5_shift_jis_and_meta_charset_html() {
        let win1252 = b"<html><head><meta charset=\"windows-1252\"></head><body><p>Amount paid: \xa314.99 / \x8012,99</p></body></html>";
        let (dec, is_utf8) = decode_html_bytes_general(win1252).unwrap();
        assert!(!is_utf8);
        assert!(dec.contains("£14.99"), "{dec}");
        assert!(dec.contains("€12,99"), "{dec}");

        // Windows-1252 WITHOUT meta charset still decodes cleanly instead of failing GB18030
        let win_no_meta = b"<html><body><p>Total: \xa319.99</p></body></html>";
        let (dec2, _) = decode_html_bytes_general(win_no_meta).unwrap();
        assert!(dec2.contains("£19.99"), "{dec2}");

        // Big5 with meta charset
        let big5_src = "<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=big5\"></head><body><p>總計：NT$300</p></body></html>";
        let (big5_bytes, _, _) = encoding_rs::BIG5.encode(big5_src);
        let (dec_big5, _) = decode_html_bytes_general(&big5_bytes).unwrap();
        assert!(dec_big5.contains("總計：NT$300"), "{dec_big5}");
    }
}
