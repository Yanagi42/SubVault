//! Pure-Rust, zero-extra-crate bounded reader for ZIP containers, Excel `.xlsx`
//! workbooks (e.g. 2024–2026 WeChat Pay default bill exports), and Chinese
//! electronic invoice (数电票) `.xml` files.
//!
//! Security & honesty guarantees:
//! - Strictly enforces entry-count, per-entry decompressed byte, and total
//!   decompressed byte budgets (prevents zip bombs even with forged headers).
//! - Detects encrypted ZIPs via general-purpose bit flag bit 0 (`0x0001`) and
//!   legacy/encrypted OLE2 Excel files (`D0 CF 11 E0`) instead of guessing.
//! - Rejects path traversal (`..`), absolute paths, and macOS/OS junk entries.

use std::collections::BTreeMap;

use miniz_oxide::inflate::decompress_to_vec_with_limit;

pub const MAX_XLSX_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_ZIP_ENTRIES: usize = 2_048;
pub const MAX_ENTRY_DECOMPRESSED: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL_DECOMPRESSED: usize = 32 * 1024 * 1024;
const MAX_XLSX_ROWS: usize = 50_000;
const MAX_XLSX_COLS: usize = 128;
const MAX_SHARED_STRINGS: usize = 250_000;

const ZIP_LOCAL_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;
const OLE2_MAGIC: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZipKind {
    NotAZip,
    InvalidZip,
    EncryptedArchive,
    XlsxWorkbook,
    Archive,
}

#[allow(dead_code)] // Wave 2B ZIP/archive workbench integration
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntryInfo {
    pub name: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub encrypted: bool,
    pub method: u16,
    pub is_dir: bool,
}

#[allow(dead_code)] // Wave 2B ZIP/archive workbench integration
#[derive(Clone, Debug)]
pub struct ZipInspection {
    pub kind: ZipKind,
    pub encrypted: bool,
    pub entry_count: usize,
    pub entries: Vec<ZipEntryInfo>,
    pub safe_bill_entries: Vec<String>,
    pub reason: Option<&'static str>,
}

#[derive(Clone, Debug)]
struct CentralEntry {
    name: String,
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: usize,
    uncompressed_size: usize,
    local_offset: usize,
    is_dir: bool,
}

pub fn has_zip_signature(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && (bytes.starts_with(b"PK\x03\x04")
            || bytes.starts_with(b"PK\x05\x06")
            || bytes.starts_with(b"PK\x07\x08"))
}

pub fn has_ole2_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(OLE2_MAGIC)
}

pub fn inspect_zip(bytes: &[u8]) -> ZipInspection {
    if !has_zip_signature(bytes) {
        return ZipInspection {
            kind: ZipKind::NotAZip,
            encrypted: false,
            entry_count: 0,
            entries: Vec::new(),
            safe_bill_entries: Vec::new(),
            reason: Some("not_a_zip"),
        };
    }

    let entries = match parse_central_directory(bytes) {
        Ok(e) => e,
        Err(reason) => {
            return ZipInspection {
                kind: ZipKind::InvalidZip,
                encrypted: false,
                entry_count: 0,
                entries: Vec::new(),
                safe_bill_entries: Vec::new(),
                reason: Some(reason),
            };
        }
    };

    let encrypted = entries.iter().any(|e| (e.flags & 0x0001) != 0 && !e.is_dir);
    let mut has_content_types = false;
    let mut has_xl_sheet_or_wb = false;
    let mut safe_bill_entries = Vec::new();
    let mut infos = Vec::with_capacity(entries.len());

    for e in &entries {
        let low = e.name.to_ascii_lowercase();
        if low == "[content_types].xml" {
            has_content_types = true;
        }
        if low == "xl/workbook.xml"
            || (low.starts_with("xl/worksheets/sheet") && low.ends_with(".xml"))
        {
            has_xl_sheet_or_wb = true;
        }
        let is_enc = (e.flags & 0x0001) != 0;
        if !e.is_dir && !is_enc && is_safe_bill_zip_entry(&e.name) {
            safe_bill_entries.push(e.name.clone());
        }
        infos.push(ZipEntryInfo {
            name: e.name.clone(),
            compressed_size: e.compressed_size as u64,
            uncompressed_size: e.uncompressed_size as u64,
            encrypted: is_enc,
            method: e.method,
            is_dir: e.is_dir,
        });
    }

    let (kind, reason) = if encrypted {
        (ZipKind::EncryptedArchive, Some("encrypted_zip"))
    } else if has_content_types && has_xl_sheet_or_wb {
        (ZipKind::XlsxWorkbook, None)
    } else {
        (ZipKind::Archive, None)
    };

    ZipInspection {
        kind,
        encrypted,
        entry_count: infos.len(),
        entries: infos,
        safe_bill_entries,
        reason,
    }
}

#[allow(dead_code)] // Wave 2B ZIP/archive workbench integration
pub fn extract_zip_entry(
    bytes: &[u8],
    entry_name: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    let entries = parse_central_directory(bytes)?;
    let target = entries
        .iter()
        .find(|e| e.name == entry_name)
        .ok_or("zip_entry_not_found")?;
    if target.is_dir {
        return Err("zip_entry_is_dir");
    }
    if (target.flags & 0x0001) != 0 {
        return Err("encrypted_zip");
    }
    if !is_safe_zip_path(&target.name) {
        return Err("zip_unsafe_path");
    }
    let cap = max_bytes.min(MAX_ENTRY_DECOMPRESSED);
    let mut budget = MAX_TOTAL_DECOMPRESSED;
    read_entry_bytes(bytes, target, cap, &mut budget)
}

pub fn is_safe_zip_path(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') || name.starts_with('/') || name.starts_with('\\') {
        return false;
    }
    if name.len() >= 2 && name.as_bytes()[1] == b':' {
        return false;
    }
    for seg in name.split(['/', '\\']) {
        if seg == ".." {
            return false;
        }
    }
    true
}

fn is_safe_bill_zip_entry(name: &str) -> bool {
    if !is_safe_zip_path(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    for seg in lower.split(['/', '\\']) {
        if seg == "__macosx" || seg.starts_with("._") || seg.starts_with("~$") {
            return false;
        }
    }
    let base = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    if matches!(base, ".ds_store" | "thumbs.db" | "desktop.ini") {
        return false;
    }
    [
        ".pdf", ".csv", ".xlsx", ".html", ".htm", ".eml", ".mhtml", ".mht", ".txt", ".xml", ".png",
        ".jpg", ".jpeg", ".webp",
    ]
    .iter()
    .any(|ext| base.ends_with(ext))
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let slice = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let max_back = bytes.len().min(22 + 65_535);
    let start = bytes.len() - max_back;
    let mut pos = bytes.len() - 22;
    loop {
        if read_u32_le(bytes, pos) == Some(ZIP_EOCD_SIG) {
            let comment_len = read_u16_le(bytes, pos + 20)? as usize;
            if pos + 22 + comment_len == bytes.len() {
                return Some(pos);
            }
        }
        if pos == start {
            break;
        }
        pos -= 1;
    }
    None
}

fn decode_zip_filename(raw: &[u8], utf8_flag: bool) -> String {
    if utf8_flag {
        return String::from_utf8_lossy(raw).into_owned();
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
    decoded.into_owned()
}

fn parse_central_directory(bytes: &[u8]) -> Result<Vec<CentralEntry>, &'static str> {
    let eocd_pos = find_eocd(bytes).ok_or("zip_eocd_missing")?;
    let total_entries = read_u16_le(bytes, eocd_pos + 10).ok_or("zip_truncated")? as usize;
    let cd_size = read_u32_le(bytes, eocd_pos + 12).ok_or("zip_truncated")? as usize;
    let cd_offset = read_u32_le(bytes, eocd_pos + 16).ok_or("zip_truncated")? as usize;

    if total_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("zip64_unsupported");
    }
    if total_entries > MAX_ZIP_ENTRIES {
        return Err("zip_too_many_entries");
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or("zip_invalid_central_dir")?;
    if cd_end > eocd_pos {
        return Err("zip_invalid_central_dir");
    }

    let mut entries = Vec::with_capacity(total_entries.min(256));
    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos + 46 > cd_end {
            return Err("zip_truncated_central_entry");
        }
        if read_u32_le(bytes, pos) != Some(ZIP_CENTRAL_SIG) {
            return Err("zip_bad_central_sig");
        }
        let flags = read_u16_le(bytes, pos + 8).ok_or("zip_truncated")?;
        let method = read_u16_le(bytes, pos + 10).ok_or("zip_truncated")?;
        let crc = read_u32_le(bytes, pos + 16).ok_or("zip_truncated")?;
        let comp_u32 = read_u32_le(bytes, pos + 20).ok_or("zip_truncated")?;
        let uncomp_u32 = read_u32_le(bytes, pos + 24).ok_or("zip_truncated")?;
        let name_len = read_u16_le(bytes, pos + 28).ok_or("zip_truncated")? as usize;
        let extra_len = read_u16_le(bytes, pos + 30).ok_or("zip_truncated")? as usize;
        let comment_len = read_u16_le(bytes, pos + 32).ok_or("zip_truncated")? as usize;
        let local_off_u32 = read_u32_le(bytes, pos + 42).ok_or("zip_truncated")?;

        if comp_u32 == 0xFFFF_FFFF || uncomp_u32 == 0xFFFF_FFFF || local_off_u32 == 0xFFFF_FFFF {
            return Err("zip64_unsupported");
        }
        let name_start = pos + 46;
        let name_end = name_start.checked_add(name_len).ok_or("zip_truncated")?;
        let next_pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or("zip_truncated")?;
        if next_pos > cd_end {
            return Err("zip_truncated_central_entry");
        }
        let name = decode_zip_filename(&bytes[name_start..name_end], (flags & 0x0800) != 0);
        let is_dir = name.ends_with('/') || name.ends_with('\\');
        entries.push(CentralEntry {
            name,
            flags,
            method,
            crc32: crc,
            compressed_size: comp_u32 as usize,
            uncompressed_size: uncomp_u32 as usize,
            local_offset: local_off_u32 as usize,
            is_dir,
        });
        pos = next_pos;
    }

    Ok(entries)
}

fn read_entry_bytes(
    bytes: &[u8],
    entry: &CentralEntry,
    max_entry_bytes: usize,
    remaining_budget: &mut usize,
) -> Result<Vec<u8>, &'static str> {
    if (entry.flags & 0x0001) != 0 {
        return Err("encrypted_zip");
    }
    let limit = max_entry_bytes.min(*remaining_budget);
    if entry.uncompressed_size > limit {
        return Err("zip_decompressed_budget_exceeded");
    }
    let loc = entry.local_offset;
    if loc + 30 > bytes.len() || read_u32_le(bytes, loc) != Some(ZIP_LOCAL_SIG) {
        return Err("zip_bad_local_header");
    }
    let local_name_len = read_u16_le(bytes, loc + 26).ok_or("zip_truncated")? as usize;
    let local_extra_len = read_u16_le(bytes, loc + 28).ok_or("zip_truncated")? as usize;
    let data_start = loc
        .checked_add(30)
        .and_then(|v| v.checked_add(local_name_len))
        .and_then(|v| v.checked_add(local_extra_len))
        .ok_or("zip_bad_local_header")?;
    let data_end = data_start
        .checked_add(entry.compressed_size)
        .ok_or("zip_bad_local_header")?;
    if data_end > bytes.len() {
        return Err("zip_truncated_entry_data");
    }
    let payload = &bytes[data_start..data_end];
    let out = match entry.method {
        0 => {
            if payload.len() > limit {
                return Err("zip_decompressed_budget_exceeded");
            }
            payload.to_vec()
        }
        8 => decompress_to_vec_with_limit(payload, limit)
            .map_err(|_| "zip_inflate_failed_or_over_budget")?,
        _ => return Err("zip_unsupported_method"),
    };
    if out.len() > *remaining_budget {
        return Err("zip_decompressed_budget_exceeded");
    }
    if entry.crc32 != 0 && crc32(&out) != entry.crc32 {
        return Err("zip_crc_mismatch");
    }
    *remaining_budget -= out.len();
    Ok(out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

// --- Pure-Rust XLSX Workbook Parser ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExcelDateKind {
    None,
    DateOnly,
    DateTime,
}

pub fn parse_xlsx_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, &'static str> {
    if has_ole2_signature(bytes) {
        return Err("encrypted_or_legacy_xls");
    }
    if !has_zip_signature(bytes) {
        return Err("invalid_xlsx");
    }
    let entries = parse_central_directory(bytes)?;
    if entries.iter().any(|e| (e.flags & 0x0001) != 0 && !e.is_dir) {
        return Err("xlsx_encrypted");
    }

    let mut budget = MAX_TOTAL_DECOMPRESSED;
    let find_ci = |target: &str| -> Option<&CentralEntry> {
        entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(target) && !e.is_dir)
    };

    // 1. Workbook metadata: date1904 flag + first sheet relationship ID
    let mut date1904 = false;
    let mut first_sheet_path: Option<String> = None;
    if let Some(wb_entry) = find_ci("xl/workbook.xml") {
        let wb_bytes = read_entry_bytes(bytes, wb_entry, MAX_ENTRY_DECOMPRESSED, &mut budget)?;
        let wb_xml = String::from_utf8_lossy(&wb_bytes);
        let (is_1904, rid) = parse_workbook_meta(&wb_xml);
        date1904 = is_1904;
        if let Some(rel_id) = rid {
            if let Some(rels_entry) = find_ci("xl/_rels/workbook.xml.rels") {
                let rels_bytes =
                    read_entry_bytes(bytes, rels_entry, MAX_ENTRY_DECOMPRESSED, &mut budget)?;
                let rels_xml = String::from_utf8_lossy(&rels_bytes);
                if let Some(target) = resolve_rel_target(&rels_xml, &rel_id) {
                    first_sheet_path = Some(normalize_xl_target(&target));
                }
            }
        }
    }

    let sheet_entry = first_sheet_path
        .as_deref()
        .and_then(find_ci)
        .or_else(|| find_ci("xl/worksheets/sheet1.xml"))
        .or_else(|| {
            entries.iter().find(|e| {
                let low = e.name.to_ascii_lowercase();
                !e.is_dir && low.starts_with("xl/worksheets/") && low.ends_with(".xml")
            })
        })
        .ok_or("xlsx_sheet_missing")?;

    // 2. Shared strings (optional — WeChat/openpyxl sometimes uses inlineStr only)
    let shared_strings = if let Some(ss_entry) = find_ci("xl/sharedStrings.xml") {
        let ss_bytes = read_entry_bytes(bytes, ss_entry, MAX_ENTRY_DECOMPRESSED, &mut budget)?;
        let ss_xml = String::from_utf8_lossy(&ss_bytes);
        parse_shared_strings(&ss_xml)
    } else {
        Vec::new()
    };

    // 3. Styles (optional — enables Excel serial date detection)
    let style_dates = if let Some(st_entry) = find_ci("xl/styles.xml") {
        let st_bytes = read_entry_bytes(bytes, st_entry, MAX_ENTRY_DECOMPRESSED, &mut budget)?;
        let st_xml = String::from_utf8_lossy(&st_bytes);
        parse_style_date_kinds(&st_xml)
    } else {
        Vec::new()
    };

    // 4. First worksheet rows
    let sheet_bytes = read_entry_bytes(bytes, sheet_entry, MAX_ENTRY_DECOMPRESSED, &mut budget)?;
    let sheet_xml = String::from_utf8_lossy(&sheet_bytes);
    let rows = parse_worksheet_xml(&sheet_xml, &shared_strings, &style_dates, date1904);
    Ok(rows)
}

fn normalize_xl_target(target: &str) -> String {
    let trimmed = target.trim().trim_start_matches('/');
    if trimmed.to_ascii_lowercase().starts_with("xl/") {
        trimmed.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("../") {
        rest.to_string()
    } else {
        format!("xl/{trimmed}")
    }
}

// --- Lightweight Bounded XML Token Scanner (zero extra crates) ---

#[derive(Debug)]
enum XmlToken<'a> {
    Start {
        local_name: &'a str,
        attrs: &'a str,
        self_closing: bool,
    },
    End {
        local_name: &'a str,
    },
    Text(&'a str),
}

struct XmlScanner<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> XmlScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }
}

impl<'a> Iterator for XmlScanner<'a> {
    type Item = XmlToken<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = self.src.as_bytes();
        while self.pos < bytes.len() {
            if bytes[self.pos] == b'<' {
                let tail = &self.src[self.pos..];
                if tail.starts_with("<!--") {
                    if let Some(end) = tail.find("-->") {
                        self.pos += end + 3;
                        continue;
                    } else {
                        self.pos = bytes.len();
                        return None;
                    }
                }
                if tail.starts_with("<![CDATA[") {
                    if let Some(end) = tail.find("]]>") {
                        let content = &tail[9..end];
                        self.pos += end + 3;
                        return Some(XmlToken::Text(content));
                    } else {
                        self.pos = bytes.len();
                        return None;
                    }
                }
                if tail.starts_with("<?") {
                    if let Some(end) = tail.find("?>") {
                        self.pos += end + 2;
                        continue;
                    } else {
                        self.pos = bytes.len();
                        return None;
                    }
                }
                if tail.starts_with("<!") {
                    if let Some(end) = tail.find('>') {
                        self.pos += end + 1;
                        continue;
                    } else {
                        self.pos = bytes.len();
                        return None;
                    }
                }
                // Find closing '>' outside quoted attribute values
                let tag_end = find_tag_close(tail)?;
                let inner = tail[1..tag_end].trim();
                self.pos += tag_end + 1;
                if inner.is_empty() {
                    continue;
                }
                if let Some(rest) = inner.strip_prefix('/') {
                    let raw_name = rest.split_whitespace().next().unwrap_or("");
                    let local_name = raw_name.rsplit_once(':').map_or(raw_name, |(_, l)| l);
                    return Some(XmlToken::End { local_name });
                }
                let (body, self_closing) = match inner.strip_suffix('/') {
                    Some(b) => (b.trim_end(), true),
                    None => (inner, false),
                };
                let split_at = body
                    .find(|c: char| c.is_ascii_whitespace())
                    .unwrap_or(body.len());
                let raw_name = &body[..split_at];
                let attrs = body[split_at..].trim();
                let local_name = raw_name.rsplit_once(':').map_or(raw_name, |(_, l)| l);
                return Some(XmlToken::Start {
                    local_name,
                    attrs,
                    self_closing,
                });
            } else {
                let start = self.pos;
                while self.pos < bytes.len() && bytes[self.pos] != b'<' {
                    self.pos += 1;
                }
                return Some(XmlToken::Text(&self.src[start..self.pos]));
            }
        }
        None
    }
}

fn find_tag_close(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 1usize;
    let mut quote: u8 = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn get_xml_attr<'a>(attrs: &'a str, wanted_local: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let raw_name = &attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        let val = if quote == b'"' || quote == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let v = &attrs[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            v
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[val_start..i]
        };
        let local = raw_name.rsplit_once(':').map_or(raw_name, |(_, l)| l);
        if local == wanted_local || raw_name == wanted_local {
            return Some(val);
        }
    }
    None
}

fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') && !input.contains("_x") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let replaced = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = replaced {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);

    // Decode OOXML `_xHHHH_` escapes (e.g. `_x000D_`, `_x000A_`)
    if !out.contains("_x") {
        return out;
    }
    let bytes = out.as_bytes();
    let mut cleaned = String::with_capacity(out.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i] == b'_'
            && bytes[i + 1] == b'x'
            && bytes[i + 6] == b'_'
            && bytes[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit)
        {
            if let Ok(code) = u32::from_str_radix(&out[i + 2..i + 6], 16) {
                if let Some(ch) = char::from_u32(code) {
                    if ch != '\r' {
                        cleaned.push(ch);
                    }
                    i += 7;
                    continue;
                }
            }
        }
        let ch = out[i..].chars().next().unwrap_or('\0');
        cleaned.push(ch);
        i += ch.len_utf8();
    }
    cleaned
}

fn parse_workbook_meta(xml: &str) -> (bool, Option<String>) {
    let mut date1904 = false;
    let mut first_visible_rid: Option<String> = None;
    let mut first_any_rid: Option<String> = None;
    for tok in XmlScanner::new(xml) {
        if let XmlToken::Start {
            local_name, attrs, ..
        } = tok
        {
            if local_name == "workbookPr" {
                if let Some(v) = get_xml_attr(attrs, "date1904") {
                    date1904 = v == "1" || v.eq_ignore_ascii_case("true");
                }
            } else if local_name == "sheet" {
                if let Some(rid) = get_xml_attr(attrs, "id") {
                    if first_any_rid.is_none() {
                        first_any_rid = Some(rid.to_string());
                    }
                    let hidden = get_xml_attr(attrs, "state").is_some_and(|st| {
                        st.eq_ignore_ascii_case("hidden") || st.eq_ignore_ascii_case("veryHidden")
                    });
                    if !hidden && first_visible_rid.is_none() {
                        first_visible_rid = Some(rid.to_string());
                    }
                }
            }
        }
    }
    (date1904, first_visible_rid.or(first_any_rid))
}

fn resolve_rel_target(rels_xml: &str, wanted_id: &str) -> Option<String> {
    for tok in XmlScanner::new(rels_xml) {
        if let XmlToken::Start {
            local_name, attrs, ..
        } = tok
        {
            if local_name == "Relationship" && get_xml_attr(attrs, "Id") == Some(wanted_id) {
                if let Some(target) = get_xml_attr(attrs, "Target") {
                    return Some(decode_xml_entities(target));
                }
            }
        }
    }
    None
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_si = false;
    let mut in_rph = false;
    let mut in_t = false;
    let mut buf = String::new();

    for tok in XmlScanner::new(xml) {
        match tok {
            XmlToken::Start {
                local_name,
                self_closing,
                ..
            } => match local_name {
                "si" => {
                    if out.len() >= MAX_SHARED_STRINGS {
                        break;
                    }
                    buf.clear();
                    if self_closing {
                        out.push(String::new());
                    } else {
                        in_si = true;
                        in_rph = false;
                        in_t = false;
                    }
                }
                "rPh" if in_si && !self_closing => {
                    in_rph = true;
                }
                "t" if in_si && !in_rph && !self_closing => {
                    in_t = true;
                }
                _ => {}
            },
            XmlToken::End { local_name } => match local_name {
                "si" if in_si => {
                    out.push(decode_xml_entities(&buf));
                    buf.clear();
                    in_si = false;
                    in_rph = false;
                    in_t = false;
                }
                "rPh" => in_rph = false,
                "t" => in_t = false,
                _ => {}
            },
            XmlToken::Text(txt) if in_si && !in_rph && in_t => {
                buf.push_str(txt);
            }
            _ => {}
        }
    }
    out
}

fn parse_style_date_kinds(xml: &str) -> Vec<ExcelDateKind> {
    let mut custom_fmts: BTreeMap<u32, String> = BTreeMap::new();
    let mut cell_xfs: Vec<u32> = Vec::new();
    let mut in_cell_xfs = false;
    let mut xf_depth = 0usize;

    for tok in XmlScanner::new(xml) {
        match tok {
            XmlToken::Start {
                local_name,
                attrs,
                self_closing,
            } => match local_name {
                "numFmt" => {
                    if let (Some(id_s), Some(code)) = (
                        get_xml_attr(attrs, "numFmtId"),
                        get_xml_attr(attrs, "formatCode"),
                    ) {
                        if let Ok(id) = id_s.parse::<u32>() {
                            custom_fmts.insert(id, decode_xml_entities(code));
                        }
                    }
                }
                "cellXfs" if !self_closing => {
                    in_cell_xfs = true;
                    xf_depth = 0;
                }
                "xf" if in_cell_xfs && xf_depth == 0 => {
                    let num_fmt_id = get_xml_attr(attrs, "numFmtId")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0);
                    cell_xfs.push(num_fmt_id);
                    if !self_closing {
                        xf_depth += 1;
                    }
                }
                _ if in_cell_xfs && !self_closing => {
                    xf_depth += 1;
                }
                _ => {}
            },
            XmlToken::End { local_name } => {
                if local_name == "cellXfs" {
                    in_cell_xfs = false;
                    xf_depth = 0;
                } else if in_cell_xfs && xf_depth > 0 {
                    xf_depth -= 1;
                }
            }
            XmlToken::Text(_) => {}
        }
    }

    cell_xfs
        .into_iter()
        .map(|id| classify_excel_num_fmt(id, custom_fmts.get(&id).map(String::as_str)))
        .collect()
}

fn classify_excel_num_fmt(num_fmt_id: u32, custom_code: Option<&str>) -> ExcelDateKind {
    if let Some(code) = custom_code {
        return classify_format_code(code);
    }
    match num_fmt_id {
        14..=17 | 27..=31 | 36 | 50..=58 => ExcelDateKind::DateOnly,
        22 | 32..=35 => ExcelDateKind::DateTime,
        _ => ExcelDateKind::None,
    }
}

fn classify_format_code(code: &str) -> ExcelDateKind {
    // Strip quoted literals `"..."`, backslash escapes `\x`, and bracketed tags `[$-804]`/`[Red]`
    let mut cleaned = String::with_capacity(code.len());
    let mut chars = code.chars().peekable();
    let mut in_quotes = false;
    let mut in_bracket = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        if in_bracket {
            if ch == ']' {
                in_bracket = false;
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            '[' => in_bracket = true,
            '\\' => {
                let _ = chars.next();
            }
            ';' => break, // only inspect first (positive) format section
            _ => cleaned.push(ch),
        }
    }
    let low = cleaned.to_ascii_lowercase();
    let has_date = low.contains("yy")
        || low.contains("dd")
        || cleaned.contains('年')
        || cleaned.contains('月')
        || cleaned.contains('日');
    if !has_date {
        return ExcelDateKind::None;
    }
    let has_time = low.contains('h') || low.contains("ss") || cleaned.contains('时');
    if has_time {
        ExcelDateKind::DateTime
    } else {
        ExcelDateKind::DateOnly
    }
}

fn parse_cell_col_index(cell_ref: &str) -> Option<usize> {
    let mut col: usize = 0;
    let mut saw_letter = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            saw_letter = true;
            let val = (b.to_ascii_uppercase() - b'A') as usize + 1;
            col = col.checked_mul(26)?.checked_add(val)?;
        } else {
            break;
        }
    }
    if saw_letter && col > 0 {
        Some(col - 1)
    } else {
        None
    }
}

fn parse_worksheet_xml(
    xml: &str,
    shared_strings: &[String],
    style_dates: &[ExcelDateKind],
    date1904: bool,
) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut in_row = false;
    let mut cur_row: Vec<String> = Vec::new();
    let mut next_col = 0usize;

    let mut in_cell = false;
    let mut cell_col = 0usize;
    let mut cell_type = String::new();
    let mut cell_style: Option<usize> = None;
    let mut in_v = false;
    let mut in_is = false;
    let mut in_t = false;
    let mut val_buf = String::new();

    for tok in XmlScanner::new(xml) {
        match tok {
            XmlToken::Start {
                local_name,
                attrs,
                self_closing,
            } => match local_name {
                "row" => {
                    if rows.len() >= MAX_XLSX_ROWS {
                        break;
                    }
                    cur_row.clear();
                    next_col = 0;
                    in_row = !self_closing;
                }
                "c" if in_row => {
                    let col = get_xml_attr(attrs, "r")
                        .and_then(parse_cell_col_index)
                        .unwrap_or(next_col);
                    next_col = col + 1;
                    cell_col = col;
                    cell_type.clear();
                    if let Some(t) = get_xml_attr(attrs, "t") {
                        cell_type.push_str(t);
                    }
                    cell_style = get_xml_attr(attrs, "s").and_then(|s| s.parse::<usize>().ok());
                    val_buf.clear();
                    in_v = false;
                    in_is = false;
                    in_t = false;
                    if !self_closing {
                        in_cell = true;
                    }
                }
                "v" if in_cell && !self_closing => in_v = true,
                "is" if in_cell && !self_closing => in_is = true,
                "t" if in_cell && in_is && !self_closing => in_t = true,
                _ => {}
            },
            XmlToken::End { local_name } => match local_name {
                "v" => in_v = false,
                "t" => in_t = false,
                "is" => in_is = false,
                "c" if in_cell => {
                    in_cell = false;
                    in_v = false;
                    in_is = false;
                    in_t = false;
                    if cell_col < MAX_XLSX_COLS {
                        let resolved = resolve_cell_value(
                            &cell_type,
                            cell_style,
                            &val_buf,
                            shared_strings,
                            style_dates,
                            date1904,
                        );
                        if cur_row.len() <= cell_col {
                            cur_row.resize(cell_col + 1, String::new());
                        }
                        cur_row[cell_col] = resolved;
                    }
                    val_buf.clear();
                }
                "row" if in_row => {
                    in_row = false;
                    while cur_row.last().is_some_and(|s| s.trim().is_empty()) {
                        cur_row.pop();
                    }
                    if !cur_row.is_empty() {
                        rows.push(std::mem::take(&mut cur_row));
                    }
                }
                _ => {}
            },
            XmlToken::Text(txt) if in_cell && (in_v || (in_is && in_t)) => {
                val_buf.push_str(txt);
            }
            _ => {}
        }
    }

    rows
}

fn resolve_cell_value(
    cell_type: &str,
    style_idx: Option<usize>,
    raw_val: &str,
    shared_strings: &[String],
    style_dates: &[ExcelDateKind],
    date1904: bool,
) -> String {
    match cell_type {
        "s" => raw_val
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|idx| shared_strings.get(idx))
            .cloned()
            .unwrap_or_default(),
        "inlineStr" | "str" | "e" => decode_xml_entities(raw_val),
        "b" => {
            if raw_val.trim() == "1" {
                "TRUE".into()
            } else {
                "FALSE".into()
            }
        }
        _ => {
            let trimmed = raw_val.trim();
            if trimmed.is_empty() {
                return String::new();
            }
            let date_kind = style_idx
                .and_then(|idx| style_dates.get(idx).copied())
                .unwrap_or(ExcelDateKind::None);
            if date_kind != ExcelDateKind::None {
                if let Ok(serial) = trimmed.parse::<f64>() {
                    if let Some(formatted) = excel_serial_to_date(serial, date_kind, date1904) {
                        return formatted;
                    }
                }
            }
            clean_excel_number_str(trimmed)
        }
    }
}

fn clean_excel_number_str(raw: &str) -> String {
    // Fix IEEE-754 float artifacts Excel occasionally writes like `19.989999999999998`
    if let Some((_, frac)) = raw.split_once('.') {
        if frac.len() >= 10 && !raw.contains(['e', 'E']) {
            if let Ok(v) = raw.parse::<f64>() {
                if v.is_finite() && v.abs() < 1e12 {
                    let rounded = format!("{v:.6}");
                    let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
                    return trimmed.to_string();
                }
            }
        }
    }
    raw.to_string()
}

fn excel_serial_to_date(serial: f64, kind: ExcelDateKind, date1904: bool) -> Option<String> {
    if !serial.is_finite() || !(1.0..=2_958_465.0).contains(&serial) {
        return None;
    }
    let whole_days = serial.floor() as i64;
    let frac = serial - (whole_days as f64);
    let mut secs = (frac * 86_400.0).round() as i64;
    let mut extra_day = 0i64;
    if secs >= 86_400 {
        secs -= 86_400;
        extra_day = 1;
    }
    let epoch_days = if date1904 {
        // 1904-01-01
        -24_107 + whole_days + extra_day
    } else if whole_days < 60 {
        // 1899-12-31 + serial (before Lotus 1-2-3 fake 1900-02-29)
        -25_568 + whole_days + extra_day
    } else {
        // 1899-12-30 + serial
        -25_569 + whole_days + extra_day
    };
    let (y, m, d) = civil_from_days(epoch_days);
    if !(1900..=2100).contains(&y) {
        return None;
    }
    if kind == ExcelDateKind::DateTime && secs > 0 {
        let h = secs / 3600;
        let min = (secs % 3600) / 60;
        let s = secs % 60;
        Some(format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02}"))
    } else {
        Some(format!("{y:04}-{m:02}-{d:02}"))
    }
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

// --- Pure-Rust Chinese 数电票 (Electronic Fapiao) XML Parser ---

#[allow(dead_code)] // Wave 2B Chinese 数电票 XML workbench integration
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FapiaoXmlExtraction {
    pub invoice_type: Option<String>,
    pub invoice_number: Option<String>,
    pub seller_name: Option<String>,
    pub buyer_name: Option<String>,
    pub item_names: Vec<String>,
    pub item_category: Option<String>,
    pub amount_text: Option<String>,
    pub currency: &'static str,
    pub issue_date: Option<String>,
    pub remark: Option<String>,
    pub is_credit_note: bool,
}

#[allow(dead_code)] // Wave 2B Chinese 数电票 XML workbench integration
pub fn parse_fapiao_xml(bytes: &[u8]) -> Option<FapiaoXmlExtraction> {
    if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let text = decode_xml_bytes(bytes)?;
    let trimmed = text.trim_start();
    if !trimmed.starts_with('<') {
        return None;
    }
    // Quick structural check: must contain Chinese e-fapiao tags
    let looks_fapiao = text.contains("EInvoice")
        || text.contains("SellerInformation")
        || text.contains("SellerName")
        || text.contains("TotalTax-includedAmount")
        || text.contains("TaxSupervisionInfo");
    if !looks_fapiao {
        return None;
    }

    let mut out = FapiaoXmlExtraction {
        currency: "CNY",
        ..Default::default()
    };
    let mut stack: Vec<String> = Vec::new();
    let mut text_buf = String::new();

    for tok in XmlScanner::new(&text) {
        match tok {
            XmlToken::Start {
                local_name,
                self_closing,
                ..
            } => {
                if !self_closing {
                    stack.push(local_name.to_string());
                    text_buf.clear();
                }
            }
            XmlToken::Text(t) => {
                if !stack.is_empty() {
                    text_buf.push_str(t);
                }
            }
            XmlToken::End { local_name } => {
                let val = decode_xml_entities(&text_buf).trim().to_string();
                text_buf.clear();
                if !val.is_empty() {
                    let in_seller = stack.iter().any(|s| s == "SellerInformation");
                    let in_buyer = stack.iter().any(|s| s == "BuyerInformation");
                    match local_name {
                        "SellerName" => out.seller_name = Some(val),
                        "BuyerName" => out.buyer_name = Some(val),
                        "Name" if in_seller && out.seller_name.is_none() => {
                            out.seller_name = Some(val);
                        }
                        "Name" if in_buyer && out.buyer_name.is_none() => {
                            out.buyer_name = Some(val);
                        }
                        "ItemName" | "GoodsName" => {
                            let (cat, clean) = split_fapiao_star_category(&val);
                            if out.item_category.is_none() {
                                out.item_category = cat;
                            }
                            if !clean.is_empty() {
                                out.item_names.push(clean);
                            }
                        }
                        "TotalTax-includedAmount" | "TotalTaxIncludedAmount" => {
                            if val.starts_with('-') || val.starts_with('\u{2212}') {
                                out.is_credit_note = true;
                            }
                            let unsigned =
                                val.trim_start_matches(['-', '+', '\u{2212}', '¥', '￥']);
                            if let Some(norm) = crate::real_extract::normalize_amount_text(unsigned)
                            {
                                out.amount_text = Some(norm);
                            }
                        }
                        "IssueTime" | "IssueDate" => {
                            if out.issue_date.is_none() {
                                out.issue_date = crate::real_extract::parse_date_token(&val);
                            }
                        }
                        "InvoiceNumber" | "EInvoiceNumber" => {
                            if out.invoice_number.is_none() {
                                out.invoice_number = Some(val);
                            }
                        }
                        "GeneralOrSpecialVATLabelName" | "EInvoiceTag" | "InvoiceType" => {
                            if val.contains("红字") || val.contains("负数") {
                                out.is_credit_note = true;
                            }
                            if out.invoice_type.is_none() {
                                out.invoice_type = Some(val);
                            }
                        }
                        "RedConfirmNo" | "OriginInvoiceNumber" | "BlueInvoiceNumber" => {
                            out.is_credit_note = true;
                        }
                        "Remark" => {
                            if val.contains("红字") || val.contains("冲红") {
                                // Only flag if remark explicitly marks it as a red invoice, not generic note
                                if val.contains("红字发票") || val.contains("对应蓝字") {
                                    out.is_credit_note = true;
                                }
                            }
                            if out.remark.is_none() {
                                out.remark = Some(val);
                            }
                        }
                        _ => {}
                    }
                }
                while let Some(top) = stack.pop() {
                    if top == local_name {
                        break;
                    }
                }
            }
        }
    }

    if out.seller_name.is_none() && out.amount_text.is_none() && out.item_names.is_empty() {
        return None;
    }
    Some(out)
}

fn split_fapiao_star_category(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('*') {
        if let Some((cat, item)) = rest.split_once('*') {
            let cat_clean = cat.trim();
            let item_clean = item.trim();
            return (
                if cat_clean.is_empty() {
                    None
                } else {
                    Some(cat_clean.to_string())
                },
                if item_clean.is_empty() {
                    trimmed.to_string()
                } else {
                    item_clean.to_string()
                },
            );
        }
    }
    (None, trimmed.to_string())
}

fn decode_xml_bytes(raw: &[u8]) -> Option<String> {
    if let Some(stripped) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(stripped) {
            return Some(s.to_string());
        }
    }
    if raw.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(raw);
        return Some(decoded.trim_start_matches('\u{feff}').to_string());
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(raw);
        return Some(decoded.trim_start_matches('\u{feff}').to_string());
    }
    if raw.contains(&0) {
        return None;
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return Some(s.to_string());
    }
    let (decoded, _, had_errors) = encoding_rs::GB18030.decode(raw);
    if had_errors {
        return None;
    }
    Some(decoded.into_owned())
}

#[cfg(test)]
pub(crate) fn build_test_zip(entries: &[(&str, &[u8], bool, bool)]) -> Vec<u8> {
    // Tuple: (name, data, deflate, mark_encrypted_flag)
    let mut zip = Vec::new();
    let mut central = Vec::new();
    for &(name, data, use_deflate, encrypted) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let (method, payload): (u16, Vec<u8>) = if use_deflate {
            (8, miniz_oxide::deflate::compress_to_vec(data, 6))
        } else {
            (0, data.to_vec())
        };
        let flags: u16 = 0x0800 | if encrypted { 0x0001 } else { 0 };
        let offset = zip.len() as u32;
        let comp_len = payload.len() as u32;
        let uncomp_len = data.len() as u32;
        let name_len = name_bytes.len() as u16;

        zip.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&flags.to_le_bytes());
        zip.extend_from_slice(&method.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&crc.to_le_bytes());
        zip.extend_from_slice(&comp_len.to_le_bytes());
        zip.extend_from_slice(&uncomp_len.to_le_bytes());
        zip.extend_from_slice(&name_len.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(name_bytes);
        zip.extend_from_slice(&payload);

        central.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&comp_len.to_le_bytes());
        central.extend_from_slice(&uncomp_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = zip.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    zip.extend_from_slice(&central);
    zip.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&count.to_le_bytes());
    zip.extend_from_slice(&count.to_le_bytes());
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_sample_wechat_xlsx() -> Vec<u8> {
        let content_types = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
        let workbook = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
        let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
        let styles = br#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="1">
    <numFmt numFmtId="164" formatCode="yyyy-mm-dd hh:mm:ss"/>
  </numFmts>
  <cellXfs count="2">
    <xf numFmtId="0"/>
    <xf numFmtId="164"/>
  </cellXfs>
</styleSheet>"#;
        let shared_strings = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="14" uniqueCount="14">
  <si><t>微信支付账单明细</t></si>
  <si><t>微信昵称：[林清]</t></si>
  <si><t>交易时间</t></si>
  <si><t>交易类型</t></si>
  <si><t>交易对方</t></si>
  <si><t>商品</t></si>
  <si><t>收/支</t></si>
  <si><t>金额(元)</t></si>
  <si><t>支付方式</t></si>
  <si><t>当前状态</t></si>
  <si><t>商户消费</t></si>
  <si><t>Apple</t></si>
  <si><t>iCloud+ 2TB 连续包月</t></si>
  <si><t>支出</t></si>
</sst>"#
            .as_bytes();
        // 45566.375 = 2024-10-01 09:00:00
        let sheet1 = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="s"><v>0</v></c></row>
    <row r="2"><c r="A2" t="s"><v>1</v></c></row>
    <row r="3">
      <c r="A3" t="s"><v>2</v></c>
      <c r="B3" t="s"><v>3</v></c>
      <c r="C3" t="s"><v>4</v></c>
      <c r="D3" t="s"><v>5</v></c>
      <c r="E3" t="s"><v>6</v></c>
      <c r="F3" t="s"><v>7</v></c>
      <c r="G3" t="s"><v>8</v></c>
      <c r="H3" t="s"><v>9</v></c>
    </row>
    <row r="4">
      <c r="A4" s="1"><v>45566.375</v></c>
      <c r="B4" t="s"><v>10</v></c>
      <c r="C4" t="s"><v>11</v></c>
      <c r="D4" t="s"><v>12</v></c>
      <c r="E4" t="s"><v>13</v></c>
      <c r="F4" t="inlineStr"><is><t>¥68.00</t></is></c>
      <c r="G4" t="inlineStr"><is><t>零钱</t></is></c>
      <c r="H4" t="inlineStr"><is><t>支付成功</t></is></c>
    </row>
    <row r="5">
      <c r="A5" s="1"><v>45570</v></c>
      <c r="C5" t="inlineStr"><is><t>Kestrel &amp; Co</t></is></c>
      <c r="D5" t="inlineStr"><is><t>Pro Plan</t></is></c>
      <c r="E5" t="s"><v>13</v></c>
      <c r="F5"><v>19.989999999999998</v></c>
    </row>
  </sheetData>
</worksheet>"#
            .as_bytes();
        build_test_zip(&[
            ("[Content_Types].xml", content_types, true, false),
            ("xl/workbook.xml", workbook, true, false),
            ("xl/_rels/workbook.xml.rels", rels, true, false),
            ("xl/styles.xml", styles, true, false),
            ("xl/sharedStrings.xml", shared_strings, true, false),
            ("xl/worksheets/sheet1.xml", sheet1, true, false),
        ])
    }

    #[test]
    fn inspects_xlsx_encrypted_zip_and_bill_archive() {
        let xlsx = build_sample_wechat_xlsx();
        let insp = inspect_zip(&xlsx);
        assert_eq!(insp.kind, ZipKind::XlsxWorkbook);
        assert!(!insp.encrypted);

        let enc_zip = build_test_zip(&[("alipay_2025.csv", b"encrypted-payload", true, true)]);
        let enc_insp = inspect_zip(&enc_zip);
        assert_eq!(enc_insp.kind, ZipKind::EncryptedArchive);
        assert!(enc_insp.encrypted);
        assert_eq!(enc_insp.reason, Some("encrypted_zip"));
        assert!(enc_insp.safe_bill_entries.is_empty());

        let bill_zip = build_test_zip(&[
            ("invoice.pdf", b"%PDF-1.4\n...", false, false),
            ("__MACOSX/._invoice.pdf", b"junk", false, false),
            ("../escape.csv", b"evil", false, false),
            ("bills/alipay.csv", b"a,b,c\n", true, false),
        ]);
        let arch = inspect_zip(&bill_zip);
        assert_eq!(arch.kind, ZipKind::Archive);
        assert_eq!(
            arch.safe_bill_entries,
            vec!["invoice.pdf", "bills/alipay.csv"]
        );
        let extracted = extract_zip_entry(&bill_zip, "bills/alipay.csv", 4096).unwrap();
        assert_eq!(extracted, b"a,b,c\n");
        assert_eq!(
            extract_zip_entry(&bill_zip, "../escape.csv", 4096),
            Err("zip_unsafe_path")
        );
    }

    #[test]
    fn parses_wechat_xlsx_shared_strings_inline_strings_sparse_cells_and_excel_dates() {
        let xlsx = build_sample_wechat_xlsx();
        let rows = parse_xlsx_rows(&xlsx).unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0][0], "微信支付账单明细");
        assert_eq!(rows[1][0], "微信昵称：[林清]");
        assert_eq!(rows[2][3], "商品");
        assert_eq!(rows[3][0], "2024-10-01 09:00:00");
        assert_eq!(rows[3][3], "iCloud+ 2TB 连续包月");
        assert_eq!(rows[3][5], "¥68.00");
        // Sparse cell B5 omitted -> empty string at col 1, C5 at col 2, XML entity decoded, IEEE float cleaned
        assert_eq!(rows[4][0], "2024-10-05");
        assert_eq!(rows[4][1], "");
        assert_eq!(rows[4][2], "Kestrel & Co");
        assert_eq!(rows[4][5], "19.99");
    }

    #[test]
    fn parses_chinese_shudianpiao_xml_and_refuses_red_invoice() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<EInvoice>
  <Header><EInvoiceTag>电子发票（普通发票）</EInvoiceTag></Header>
  <EInvoiceData>
    <SellerInformation><SellerName>星澜云计算有限公司</SellerName></SellerInformation>
    <BuyerInformation><BuyerName>个人用户</BuyerName></BuyerInformation>
    <BasicInformation>
      <TotalTax-includedAmount>199.00</TotalTax-includedAmount>
      <IssueTime>2026-03-18 14:22:00</IssueTime>
    </BasicInformation>
    <IssuItemInformation>
      <ItemName>*信息技术服务*GPU 算力月卡</ItemName>
    </IssuItemInformation>
  </EInvoiceData>
  <TaxSupervisionInfo><InvoiceNumber>26312000000999888777</InvoiceNumber></TaxSupervisionInfo>
</EInvoice>"#
            .as_bytes();
        let parsed = parse_fapiao_xml(xml).unwrap();
        assert!(!parsed.is_credit_note);
        assert_eq!(parsed.seller_name.as_deref(), Some("星澜云计算有限公司"));
        assert_eq!(parsed.buyer_name.as_deref(), Some("个人用户"));
        assert_eq!(parsed.item_category.as_deref(), Some("信息技术服务"));
        assert_eq!(parsed.item_names, vec!["GPU 算力月卡"]);
        assert_eq!(parsed.amount_text.as_deref(), Some("199.00"));
        assert_eq!(parsed.issue_date.as_deref(), Some("2026-03-18"));
        assert_eq!(
            parsed.invoice_number.as_deref(),
            Some("26312000000999888777")
        );

        let red_xml = r#"<EInvoice>
  <SellerInformation><SellerName>星澜云计算有限公司</SellerName></SellerInformation>
  <BasicInformation>
    <TotalTax-includedAmount>-199.00</TotalTax-includedAmount>
    <IssueTime>2026-03-19</IssueTime>
  </BasicInformation>
  <RedConfirmNo>91000000001</RedConfirmNo>
</EInvoice>"#
            .as_bytes();
        let red = parse_fapiao_xml(red_xml).unwrap();
        assert!(red.is_credit_note);
        assert_eq!(red.amount_text.as_deref(), Some("199.00"));
    }
}
