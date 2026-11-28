//! Deterministic, bounded-memory static text extractor for PDF content streams.
//!
//! Preserves original PDF bytes untouched elsewhere; this module only reads
//! already-accepted PDF bytes and emits source-stated candidates with exact
//! 1-based `pdf_page`, stream object number, and extracted-stream byte offsets.
//! No OCR, no JavaScript, no external links, and no password guessing.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::body;

pub const EXTRACTOR: &str = "subvault-pdf";
pub const EXTRACTOR_VERSION: &str = "1";
pub const NORMALIZATION: &str = "pdf-static-text-1";
pub const JOIN: &str = "pdf-page-lines-1";
pub const RULES_VERSION: &str = "stated-pdf-lines-1";
pub const OFFSET_UNIT: &str = "utf8_bytes_in_extracted_pdf_page_stream";
pub const MAX_PDF_BYTES: u64 = 8 * 1024 * 1024;
const MAX_STREAM_DECOMPRESSED: usize = 1024 * 1024;
const MAX_TOTAL_DECOMPRESSED: usize = 4 * 1024 * 1024;
const MAX_PAGES: usize = 256;
const MAX_LINE_BYTES: usize = 1024;
const MAX_RELAXED_LINE_BYTES: usize = 4096;
const MAX_CANDIDATES: usize = 64;
const MAX_XOBJECT_DEPTH: usize = 8;
const MAX_XOBJECT_INVOCATIONS: usize = 512;
const MAX_GS_DEPTH: usize = 128;
const MAX_REF_DEPTH: usize = 8;
const MAX_CMAP_MAPPINGS: usize = 65_536;
const MAX_OBJSTM_OBJECTS: usize = 65_536;
const MAX_CID_WIDTH_ENTRIES: usize = 65_536;
const IDENTITY_MAT: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

#[derive(Clone, Debug)]
pub struct PdfCandidate {
    pub kind: String,
    pub usable: bool,
    pub excerpt: String,
    pub value: Map<String, Value>,
    pub locator: Value,
}

#[derive(Clone, Debug)]
pub struct PdfExtraction {
    pub status: &'static str, // "matched" | "no_match" | "conflict" | "unsupported"
    pub reason: Option<&'static str>,
    pub page_count: usize,
    pub candidates: Vec<PdfCandidate>,
    pub adopt_amount_idx: Option<usize>,
    pub adopt_period_idx: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfExtractionMeta {
    pub page_count: usize,
    pub extracted_chars: usize,
    pub has_image_xobjects: bool,
    pub unmapped_glyph_runs: usize,
    pub decrypted_empty_password: bool,
    pub skipped_bad_xobjects: usize,
    pub diagnostic_reason: Option<&'static str>,
    pub ocr_used: bool,
    pub ocr_language: Option<String>,
    pub ocr_text: Option<String>,
}

#[derive(Clone, Debug)]
struct PdfObject<'a> {
    num: u32,
    gen_num: u16,
    file_offset: usize,
    in_objstm: bool,
    dict: Cow<'a, [u8]>,
    stream: Option<Cow<'a, [u8]>>,
    indirect_len_ref: Option<(u32, usize)>,
}

#[derive(Clone, Debug)]
struct PdfLine {
    page: usize,
    line_no: usize,
    stream_object: u32,
    text: String,
    byte_start: usize,
    byte_end: usize,
}

#[derive(Default)]
struct DecodeBudget {
    total: usize,
}

impl DecodeBudget {
    fn account(&mut self, len: usize) -> Result<(), &'static str> {
        self.total = self.total.saturating_add(len);
        if self.total > MAX_TOTAL_DECOMPRESSED {
            return Err("decompressed_budget_exceeded");
        }
        Ok(())
    }
}

struct PageSpec {
    content_streams: Vec<u32>,
    resources_chain: Vec<u32>,
    rotate: i32,
}

struct ExtractedPage {
    page_num: usize,
    stream_object: u32,
    flat_lines: Vec<String>,
    layout_lines: Vec<String>,
}

pub fn has_valid_pdf_envelope(bytes: &[u8]) -> bool {
    let mut slice = bytes;
    if let Some(rest) = slice.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        slice = rest;
    }
    while let Some(&b) = slice.first() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            slice = &slice[1..];
        } else {
            break;
        }
    }
    slice.starts_with(b"%PDF-") && find_subslice(bytes, b"%%EOF").is_some()
}

pub fn extract_pages_for_redaction(
    bytes: &[u8],
) -> Result<Vec<(usize, Vec<String>)>, &'static str> {
    let (pages, _meta) = extract_all_pages(bytes, true).map_err(|(reason, _)| reason)?;
    Ok(pages
        .into_iter()
        .map(|page| (page.page_num, page.layout_lines))
        .collect())
}

/// Extracts layout-aware page lines alongside diagnostic telemetry (scanned image-only
/// detection, unmapped CID/Identity-H font count, empty-password decryption flag).
#[allow(dead_code)]
pub fn extract_pages_with_meta(
    bytes: &[u8],
) -> Result<(PdfPageLines, PdfExtractionMeta), &'static str> {
    let (pages, meta) = extract_all_pages(bytes, true).map_err(|(reason, _)| reason)?;
    let plain = pages
        .into_iter()
        .map(|page| (page.page_num, page.layout_lines))
        .collect();
    Ok((plain, meta))
}

pub fn extract(bytes: &[u8]) -> PdfExtraction {
    let (pages, _meta) = match extract_all_pages(bytes, false) {
        Ok(pair) => pair,
        Err((reason, page_count)) => return unsupported(reason, page_count),
    };
    classify_extracted_pages(&pages)
}

pub type PdfPageLines = Vec<(usize, Vec<String>)>;

/// Parses and decompresses a PDF once, returning both the strict Format 5 extraction
/// and the layout-aware page lines (with relaxed line-length capping) for Format 6.
#[allow(dead_code)]
pub(crate) fn extract_strict_and_pages(
    bytes: &[u8],
) -> (PdfExtraction, Result<PdfPageLines, &'static str>) {
    let (strict, res) = extract_strict_and_pages_with_meta(bytes);
    (strict, res.map(|(pages, _)| pages))
}

/// Parses and decompresses a PDF once for Format 6, returning both strict Format 5
/// extraction and layout-aware page lines plus diagnostic metadata.
pub(crate) fn extract_strict_and_pages_with_meta(
    bytes: &[u8],
) -> (
    PdfExtraction,
    Result<(PdfPageLines, PdfExtractionMeta), &'static str>,
) {
    match extract_all_pages(bytes, true) {
        Err((reason, page_count)) => (unsupported(reason, page_count), Err(reason)),
        Ok((pages, meta)) => {
            let strict = if pages
                .iter()
                .any(|p| p.flat_lines.iter().any(|l| l.len() > MAX_LINE_BYTES))
            {
                unsupported("line_over_budget", pages.len())
            } else {
                classify_extracted_pages(&pages)
            };
            let plain_pages = pages
                .into_iter()
                .map(|page| (page.page_num, page.layout_lines))
                .collect();
            (strict, Ok((plain_pages, meta)))
        }
    }
}

fn classify_extracted_pages(pages: &[ExtractedPage]) -> PdfExtraction {
    let page_count = pages.len();
    let mut lines = Vec::new();

    for page in pages {
        let mut page_stream_offset = 0usize;
        for (idx, text) in page.flat_lines.iter().enumerate() {
            let byte_start = page_stream_offset;
            let byte_end = byte_start + text.len();
            page_stream_offset = byte_end + 1;
            lines.push(PdfLine {
                page: page.page_num,
                line_no: idx + 1,
                stream_object: page.stream_object,
                text: text.clone(),
                byte_start,
                byte_end,
            });
        }
    }

    classify_lines(&lines, page_count)
}

fn cap_lines(
    raw_lines: Vec<String>,
    truncate_long_lines: bool,
    page_count: usize,
) -> Result<Vec<String>, (&'static str, usize)> {
    let mut out = Vec::new();
    for raw_line in raw_lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !truncate_long_lines && trimmed.len() > MAX_LINE_BYTES {
            return Err(("line_over_budget", page_count));
        }
        if trimmed.len() > MAX_RELAXED_LINE_BYTES {
            let mut end = MAX_RELAXED_LINE_BYTES;
            while end > 0 && !trimmed.is_char_boundary(end) {
                end -= 1;
            }
            out.push(trimmed[..end].trim_end().to_string());
        } else {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn extract_all_pages(
    bytes: &[u8],
    truncate_long_lines: bool,
) -> Result<(Vec<ExtractedPage>, PdfExtractionMeta), (&'static str, usize)> {
    if !has_valid_pdf_envelope(bytes) {
        return Err(("invalid_pdf_header", 0));
    }

    let (mut objects, objstm_nums) = parse_objects(bytes);
    resolve_indirect_stream_lengths(bytes, &mut objects);

    let trailer_meta = parse_trailer_meta(bytes, &objects);
    let crypt = if trailer_meta.has_encrypt || has_encrypt_marker(bytes, &objects) {
        match try_init_empty_password_crypt(&objects, &trailer_meta) {
            Some(c) => Some(c),
            None => return Err(("encrypted_pdf", 0)),
        }
    } else {
        None
    };

    let mut meta = PdfExtractionMeta {
        decrypted_empty_password: crypt.is_some(),
        ..PdfExtractionMeta::default()
    };

    let mut budget = DecodeBudget::default();
    if let Err(reason) =
        unpack_object_streams(&mut objects, &objstm_nums, crypt.as_ref(), &mut budget)
    {
        return Err((reason, 0));
    }
    resolve_indirect_stream_lengths(bytes, &mut objects);

    let pages = collect_pages(&objects, trailer_meta.root_ref);
    let page_count = pages.len();
    meta.page_count = page_count;
    if page_count > MAX_PAGES {
        return Err(("too_many_pages", page_count));
    }

    let mut font_cache: BTreeMap<u32, FontInfo> = BTreeMap::new();
    let mut xobj_cache: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut out = Vec::with_capacity(page_count);

    for (page_idx, page) in pages.iter().enumerate() {
        let mut combined_stream = Vec::new();
        for &stream_num in &page.content_streams {
            let Some(obj) = objects.get(&stream_num) else {
                continue;
            };
            let Some(raw_stream) = obj.stream.as_deref() else {
                continue;
            };
            let decoded = match decode_object_stream(
                &objects,
                obj,
                raw_stream,
                crypt.as_ref(),
                &mut budget,
            ) {
                Ok(buf) => buf,
                Err(reason) => return Err((reason, page_count)),
            };
            if !combined_stream.is_empty() && !decoded.is_empty() {
                combined_stream.push(b'\n');
            }
            combined_stream.extend_from_slice(&decoded);
        }

        let mut page_res = PageResources::default();
        for &node_num in &page.resources_chain {
            if let Some(node_obj) = objects.get(&node_num) {
                if let Some(res_val) = dict_lookup(&node_obj.dict, b"/Resources") {
                    if let Err(reason) = load_resources_from_slice(
                        &objects,
                        res_val,
                        crypt.as_ref(),
                        &mut font_cache,
                        &mut budget,
                        &mut page_res,
                    ) {
                        return Err((reason, page_count));
                    }
                }
            }
        }

        let extracted_page = match extract_page_lines(
            &objects,
            &combined_stream,
            &page_res,
            page.rotate,
            crypt.as_ref(),
            &mut font_cache,
            &mut xobj_cache,
            &mut budget,
        ) {
            Ok(res) => res,
            Err(reason) => return Err((reason, page_count)),
        };

        meta.has_image_xobjects |= extracted_page.has_image_xobjects;
        meta.unmapped_glyph_runs = meta
            .unmapped_glyph_runs
            .saturating_add(extracted_page.unmapped_glyph_runs);
        meta.skipped_bad_xobjects = meta
            .skipped_bad_xobjects
            .saturating_add(extracted_page.skipped_bad_xobjects);

        let flat_lines = cap_lines(extracted_page.flat_lines, truncate_long_lines, page_count)?;
        let layout_lines = if truncate_long_lines {
            cap_lines(extracted_page.layout_lines, true, page_count)?
        } else {
            flat_lines.clone()
        };

        out.push(ExtractedPage {
            page_num: page_idx + 1,
            stream_object: page.content_streams.first().copied().unwrap_or(0),
            flat_lines,
            layout_lines,
        });
    }

    if truncate_long_lines && out.len() >= 2 {
        strip_repeated_multipage_headers_footers(&mut out);
    }

    for page in &out {
        for line in &page.layout_lines {
            meta.extracted_chars = meta
                .extracted_chars
                .saturating_add(line.chars().filter(|c| !c.is_whitespace()).count());
        }
    }
    if meta.extracted_chars == 0 {
        if meta.unmapped_glyph_runs > 0 {
            meta.diagnostic_reason = Some("unmapped_font_encoding");
        } else if meta.has_image_xobjects {
            meta.diagnostic_reason = Some("scanned_pdf_no_text");
        } else {
            meta.diagnostic_reason = Some("no_extractable_text");
        }
    }

    Ok((out, meta))
}

fn unsupported(reason: &'static str, page_count: usize) -> PdfExtraction {
    PdfExtraction {
        status: "unsupported",
        reason: Some(reason),
        page_count,
        candidates: Vec::new(),
        adopt_amount_idx: None,
        adopt_period_idx: None,
    }
}

#[derive(Default)]
struct TrailerMeta {
    root_ref: Option<u32>,
    encrypt_ref: Option<u32>,
    encrypt_inline: Option<Vec<u8>>,
    id0: Vec<u8>,
    has_encrypt: bool,
}

fn parse_trailer_meta(bytes: &[u8], objects: &BTreeMap<u32, PdfObject<'_>>) -> TrailerMeta {
    let mut candidates: Vec<(usize, &[u8])> = Vec::new();

    // Collect every `trailer << ... >>` dictionary with its byte offset
    let mut scan = 0usize;
    while let Some(pos) = find_subslice(&bytes[scan..], b"trailer") {
        let abs = scan + pos;
        let before_ok = abs == 0 || is_pdf_delimiter(bytes[abs - 1]);
        let after = abs + b"trailer".len();
        if before_ok && after_keyword_ok(bytes, after) {
            let dict_pos = skip_pdf_ws_and_comments(bytes, after);
            if dict_pos < bytes.len() && bytes[dict_pos..].starts_with(b"<<") {
                if let Some((start, end)) = find_dict_bounds(bytes, dict_pos) {
                    candidates.push((abs, &bytes[start..end]));
                }
            }
        }
        scan = after;
    }

    // Also collect every `/Type /XRef` stream dictionary with its byte offset
    for obj in objects.values() {
        if is_dict_type(&obj.dict, b"/XRef") {
            candidates.push((obj.file_offset, &obj.dict));
        }
    }

    // Sort newest (highest byte offset) first so incremental updates win
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut meta = TrailerMeta::default();
    for (_off, dict) in candidates {
        if meta.root_ref.is_none() {
            meta.root_ref = first_indirect_ref_after(dict, b"/Root");
        }
        if !meta.has_encrypt {
            if let Some(enc_val) = dict_lookup(dict, b"/Encrypt") {
                let trimmed = trim_pdf_ws(enc_val);
                if trimmed != b"null" && !trimmed.is_empty() {
                    meta.has_encrypt = true;
                    if let Some((num, _)) = parse_indirect_ref(trimmed) {
                        meta.encrypt_ref = Some(num);
                    } else if trimmed.starts_with(b"<<") {
                        meta.encrypt_inline = Some(trimmed.to_vec());
                    }
                }
            }
        }
        if meta.id0.is_empty() {
            if let Some(id_val) = dict_lookup(dict, b"/ID") {
                let resolved = resolve_ref_slice(objects, id_val);
                if let Some(first) = parse_array_elements(resolved).first() {
                    if let Some(raw) = parse_pdf_string_value(trim_pdf_ws(first)) {
                        meta.id0 = raw;
                    }
                }
            }
        }
    }
    meta
}

fn has_encrypt_marker(bytes: &[u8], objects: &BTreeMap<u32, PdfObject<'_>>) -> bool {
    if let Some(pos) = rfind_subslice(bytes, b"trailer") {
        let tail = &bytes[pos + b"trailer".len()..];
        let dict_pos = skip_pdf_ws_and_comments(tail, 0);
        if dict_pos < tail.len() && tail[dict_pos..].starts_with(b"<<") {
            if let Some((start, end)) = find_dict_bounds(tail, dict_pos) {
                if dict_lookup(&tail[start..end], b"/Encrypt").is_some() {
                    return true;
                }
            }
        }
        if has_name_token(&bytes[pos..], b"/Encrypt") {
            return true;
        }
    }
    objects
        .values()
        .any(|obj| dict_lookup(&obj.dict, b"/Encrypt").is_some())
}

// --- Pure-Rust ISO 32000 Empty-Password Standard PDF Decryption ---

const PDF_PADDING: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamCipherKind {
    None,
    Rc4,
    Aes128Cbc,
    Aes256Cbc,
}

#[derive(Clone, Debug)]
struct PdfCrypt {
    file_key: Vec<u8>,
    stream_cipher: StreamCipherKind,
    encrypt_metadata: bool,
    per_object_key: bool,
}

impl PdfCrypt {
    fn decrypt_stream(
        &self,
        obj_num: u32,
        gen_num: u16,
        obj_dict: &[u8],
        raw: &[u8],
    ) -> Result<Vec<u8>, &'static str> {
        if self.stream_cipher == StreamCipherKind::None || raw.is_empty() {
            return Ok(raw.to_vec());
        }
        if !self.encrypt_metadata && is_dict_type(obj_dict, b"/Metadata") {
            return Ok(raw.to_vec());
        }
        if is_dict_type(obj_dict, b"/XRef") {
            return Ok(raw.to_vec());
        }
        if has_identity_crypt_filter(obj_dict) {
            return Ok(raw.to_vec());
        }
        match self.stream_cipher {
            StreamCipherKind::None => Ok(raw.to_vec()),
            StreamCipherKind::Rc4 => {
                let key = self.derive_obj_key(obj_num, gen_num, false);
                Ok(rc4_apply(&key, raw))
            }
            StreamCipherKind::Aes128Cbc => {
                let key = self.derive_obj_key(obj_num, gen_num, true);
                if key.len() != 16 {
                    return Err("encrypted_pdf");
                }
                let mut k16 = [0u8; 16];
                k16.copy_from_slice(&key);
                aes_128_cbc_decrypt_pkcs7(&k16, raw).ok_or("encrypted_pdf")
            }
            StreamCipherKind::Aes256Cbc => {
                if self.file_key.len() != 32 {
                    return Err("encrypted_pdf");
                }
                let mut k32 = [0u8; 32];
                k32.copy_from_slice(&self.file_key);
                aes_256_cbc_decrypt_pkcs7(&k32, raw).ok_or("encrypted_pdf")
            }
        }
    }

    fn derive_obj_key(&self, obj_num: u32, gen_num: u16, is_aes: bool) -> Vec<u8> {
        if !self.per_object_key {
            return self.file_key.clone();
        }
        let mut buf = Vec::with_capacity(self.file_key.len() + 9);
        buf.extend_from_slice(&self.file_key);
        let obj_le = obj_num.to_le_bytes();
        let gen_le = gen_num.to_le_bytes();
        buf.extend_from_slice(&obj_le[..3]);
        buf.extend_from_slice(&gen_le[..2]);
        if is_aes {
            buf.extend_from_slice(b"sAlT");
        }
        let digest = md5_digest(&buf);
        let out_len = (self.file_key.len() + 5).min(16);
        digest[..out_len].to_vec()
    }
}

fn has_identity_crypt_filter(dict: &[u8]) -> bool {
    let Some(filter_val) = dict_lookup(dict, b"/Filter") else {
        return false;
    };
    let is_crypt = parse_name_token(filter_val) == Some(b"/Crypt")
        || parse_array_elements(filter_val)
            .first()
            .and_then(|e| parse_name_token(e))
            == Some(b"/Crypt");
    if !is_crypt {
        return false;
    }
    let Some(parms) = dict_lookup(dict, b"/DecodeParms") else {
        return true;
    };
    let p_dict = if trim_pdf_ws(parms).starts_with(b"[") {
        parse_array_elements(parms).first().copied().unwrap_or(b"")
    } else {
        parms
    };
    match dict_lookup(p_dict, b"/Name").and_then(parse_name_token) {
        None | Some(b"/Identity") => true,
        Some(_) => false,
    }
}

fn parse_pdf_string_value(slice: &[u8]) -> Option<Vec<u8>> {
    let trimmed = trim_pdf_ws(slice);
    if trimmed.starts_with(b"(") {
        let (raw, _) = parse_pdf_literal_string(trimmed, 0);
        Some(raw)
    } else if trimmed.starts_with(b"<") && !trimmed.starts_with(b"<<") {
        let (raw, _) = parse_pdf_hex_string(trimmed, 0);
        Some(raw)
    } else {
        None
    }
}

fn parse_pdf_bool(slice: &[u8]) -> Option<bool> {
    match trim_pdf_ws(slice) {
        b"true" => Some(true),
        b"false" => Some(false),
        _ => None,
    }
}

fn try_init_empty_password_crypt(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    trailer: &TrailerMeta,
) -> Option<PdfCrypt> {
    let enc_dict: &[u8] = if let Some(ref inline) = trailer.encrypt_inline {
        inline.as_slice()
    } else {
        let num = trailer.encrypt_ref?;
        &objects.get(&num)?.dict
    };

    if !dict_has_name(enc_dict, b"/Filter", b"/Standard") {
        return None;
    }

    let v = dict_lookup(enc_dict, b"/V")
        .and_then(|s| parse_i64(resolve_ref_slice(objects, s)))
        .unwrap_or(0);
    let r = dict_lookup(enc_dict, b"/R")
        .and_then(|s| parse_i64(resolve_ref_slice(objects, s)))
        .unwrap_or(0);
    let encrypt_metadata = dict_lookup(enc_dict, b"/EncryptMetadata")
        .and_then(|s| parse_pdf_bool(resolve_ref_slice(objects, s)))
        .unwrap_or(true);
    let u_bytes = dict_lookup(enc_dict, b"/U")
        .and_then(|s| parse_pdf_string_value(resolve_ref_slice(objects, s)))?;

    // Determine stream cipher & key length
    let mut key_len_bytes: usize = match v {
        1 => 5,
        2 | 3 => {
            let bits = dict_lookup(enc_dict, b"/Length")
                .and_then(|s| resolve_usize(objects, s))
                .unwrap_or(40);
            (bits / 8).clamp(5, 16)
        }
        4 => {
            let bits = dict_lookup(enc_dict, b"/Length")
                .and_then(|s| resolve_usize(objects, s))
                .unwrap_or(128);
            (bits / 8).clamp(5, 16)
        }
        5 => 32,
        _ => return None,
    };

    let stream_cipher = match v {
        1 | 2 => StreamCipherKind::Rc4,
        4 | 5 => {
            let stmf = dict_lookup(enc_dict, b"/StmF")
                .and_then(|s| parse_name_token(resolve_ref_slice(objects, s)))
                .unwrap_or(b"/Identity");
            if stmf == b"/Identity" {
                StreamCipherKind::None
            } else {
                let cf_dict = dict_lookup(enc_dict, b"/CF")
                    .map(|s| resolve_ref_slice(objects, s))
                    .unwrap_or(b"");
                let entry_dict = dict_lookup(cf_dict, stmf)
                    .map(|s| resolve_ref_slice(objects, s))
                    .unwrap_or(b"");
                if let Some(cf_len) =
                    dict_lookup(entry_dict, b"/Length").and_then(|s| resolve_usize(objects, s))
                {
                    let bytes_len = if cf_len >= 40 { cf_len / 8 } else { cf_len };
                    if (5..=32).contains(&bytes_len) {
                        key_len_bytes = bytes_len;
                    }
                }
                match dict_lookup(entry_dict, b"/CFM")
                    .and_then(|s| parse_name_token(resolve_ref_slice(objects, s)))
                {
                    Some(b"/None") => StreamCipherKind::None,
                    Some(b"/V2") => StreamCipherKind::Rc4,
                    Some(b"/AESV2") => StreamCipherKind::Aes128Cbc,
                    Some(b"/AESV3") => StreamCipherKind::Aes256Cbc,
                    _ if v == 5 => StreamCipherKind::Aes256Cbc,
                    _ => return None,
                }
            }
        }
        _ => return None,
    };

    if v == 5 && (r == 5 || r == 6) {
        if u_bytes.len() < 48 {
            return None;
        }
        let ue_bytes = dict_lookup(enc_dict, b"/UE")
            .and_then(|s| parse_pdf_string_value(resolve_ref_slice(objects, s)))?;
        if ue_bytes.len() < 32 {
            return None;
        }
        let u_hash = &u_bytes[0..32];
        let u_val_salt = &u_bytes[32..40];
        let u_key_salt = &u_bytes[40..48];

        let (check, inter_key) = if r == 5 {
            let mut h1 = Sha256::new();
            h1.update(u_val_salt);
            let mut h2 = Sha256::new();
            h2.update(u_key_salt);
            let mut c = [0u8; 32];
            c.copy_from_slice(&h1.finalize());
            let mut ik = [0u8; 32];
            ik.copy_from_slice(&h2.finalize());
            (c, ik)
        } else {
            (
                pdf_alg_2b(b"", u_val_salt, b""),
                pdf_alg_2b(b"", u_key_salt, b""),
            )
        };
        if check.as_slice() != u_hash {
            return None;
        }
        let file_key = aes_256_cbc_decrypt_nopad(&inter_key, &[0u8; 16], &ue_bytes[0..32])?;
        return Some(PdfCrypt {
            file_key,
            stream_cipher,
            encrypt_metadata,
            per_object_key: false,
        });
    }

    if !matches!(r, 2..=4) {
        return None;
    }
    let o_bytes = dict_lookup(enc_dict, b"/O")
        .and_then(|s| parse_pdf_string_value(resolve_ref_slice(objects, s)))?;
    let p_val =
        dict_lookup(enc_dict, b"/P").and_then(|s| parse_i64(resolve_ref_slice(objects, s)))?;
    if o_bytes.len() < 32 || u_bytes.len() < 32 {
        return None;
    }
    let p_i32 = p_val as i32;

    // ISO 32000-1 Algorithm 2 with empty user password (padded to PDF_PADDING)
    let mut seed = Vec::with_capacity(72 + trailer.id0.len());
    seed.extend_from_slice(&PDF_PADDING);
    seed.extend_from_slice(&o_bytes[..32]);
    seed.extend_from_slice(&p_i32.to_le_bytes());
    seed.extend_from_slice(&trailer.id0);
    if r >= 4 && !encrypt_metadata {
        seed.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    }
    let mut digest = md5_digest(&seed);
    let key_len = key_len_bytes.clamp(5, 16);
    if r >= 3 {
        for _ in 0..50 {
            digest = md5_digest(&digest[..key_len]);
        }
    }
    let file_key = digest[..key_len].to_vec();

    // ISO 32000-1 Algorithm 6: verify empty user password against /U
    let verified = if r == 2 {
        let computed = rc4_apply(&file_key, &PDF_PADDING);
        computed.as_slice() == &u_bytes[..32]
    } else {
        let mut h_in = Vec::with_capacity(32 + trailer.id0.len());
        h_in.extend_from_slice(&PDF_PADDING);
        h_in.extend_from_slice(&trailer.id0);
        let h = md5_digest(&h_in);
        let mut val = rc4_apply(&file_key, &h);
        for round in 1u8..=19 {
            let rk: Vec<u8> = file_key.iter().map(|&b| b ^ round).collect();
            val = rc4_apply(&rk, &val);
        }
        val.as_slice() == &u_bytes[..16]
    };
    if !verified {
        return None;
    }

    Some(PdfCrypt {
        file_key,
        stream_cipher,
        encrypt_metadata,
        per_object_key: true,
    })
}

fn pdf_alg_2b(password: &[u8], salt: &[u8], u_opt: &[u8]) -> [u8; 32] {
    let mut init = Sha256::new();
    init.update(password);
    init.update(salt);
    init.update(u_opt);
    let mut k: Vec<u8> = init.finalize().to_vec();

    let mut round = 0usize;
    loop {
        let unit_len = password.len() + k.len() + u_opt.len();
        let mut k1 = Vec::with_capacity(unit_len * 64);
        for _ in 0..64 {
            k1.extend_from_slice(password);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(u_opt);
        }
        let mut aes_key = [0u8; 16];
        let mut aes_iv = [0u8; 16];
        aes_key.copy_from_slice(&k[..16]);
        aes_iv.copy_from_slice(&k[16..32]);
        let e = aes_128_cbc_encrypt_nopad(&aes_key, &aes_iv, &k1);
        let mut first16 = [0u8; 16];
        first16.copy_from_slice(&e[..16]);
        let rem = u128::from_be_bytes(first16) % 3;
        k = match rem {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };
        round += 1;
        let last_byte = usize::from(*e.last().unwrap_or(&0));
        if (round >= 64 && last_byte <= round - 32) || round >= 256 {
            break;
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&k[..32]);
    out
}

fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (idx, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            m[idx] = u32::from_le_bytes(*word);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(tmp.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

fn rc4_apply(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    let mut s = [0u8; 256];
    for (i, slot) in s.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, usize::from(j));
    }
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0u8;
    j = 0;
    for &b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[usize::from(i)]);
        s.swap(usize::from(i), usize::from(j));
        let k = s[usize::from(s[usize::from(i)].wrapping_add(s[usize::from(j)]))];
        out.push(b ^ k);
    }
    out
}

const AES_SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const AES_INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

fn aes_key_expand(key: &[u8]) -> Vec<[u8; 16]> {
    const RCON: [u8; 11] = [
        0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36,
    ];
    let nk = key.len() / 4;
    let nr = nk + 6;
    let total_words = 4 * (nr + 1);
    let mut w = vec![[0u8; 4]; total_words];
    for (slot, chunk) in w.iter_mut().take(nk).zip(key.as_chunks::<4>().0) {
        *slot = *chunk;
    }
    for i in nk..total_words {
        let mut temp = w[i - 1];
        if i % nk == 0 {
            temp = [
                AES_SBOX[usize::from(temp[1])] ^ RCON[i / nk],
                AES_SBOX[usize::from(temp[2])],
                AES_SBOX[usize::from(temp[3])],
                AES_SBOX[usize::from(temp[0])],
            ];
        } else if nk > 6 && i % nk == 4 {
            for b in &mut temp {
                *b = AES_SBOX[usize::from(*b)];
            }
        }
        let prev = w[i - nk];
        for ((dst, &p), &t) in w[i].iter_mut().zip(prev.iter()).zip(temp.iter()) {
            *dst = p ^ t;
        }
    }
    let mut rk = Vec::with_capacity(nr + 1);
    for r in 0..=nr {
        let mut block = [0u8; 16];
        for (dst, src) in block
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&w[4 * r..4 * r + 4])
        {
            *dst = *src;
        }
        rk.push(block);
    }
    rk
}

fn aes_add_round_key(state: &mut [u8; 16], rk: &[u8; 16]) {
    for (s, &k) in state.iter_mut().zip(rk.iter()) {
        *s ^= k;
    }
}

fn aes_encrypt_block(rk: &[[u8; 16]], block: &[u8; 16]) -> [u8; 16] {
    let nr = rk.len() - 1;
    let mut s = *block;
    aes_add_round_key(&mut s, &rk[0]);
    for (round, round_key) in rk.iter().enumerate().take(nr + 1).skip(1) {
        for b in &mut s {
            *b = AES_SBOX[usize::from(*b)];
        }
        // ShiftRows (column-major state)
        let t = s;
        s[1] = t[5];
        s[5] = t[9];
        s[9] = t[13];
        s[13] = t[1];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[15];
        s[7] = t[3];
        s[11] = t[7];
        s[15] = t[11];
        if round < nr {
            for c in 0..4 {
                let i = 4 * c;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gf_mul(a0, 2) ^ gf_mul(a1, 3) ^ a2 ^ a3;
                s[i + 1] = a0 ^ gf_mul(a1, 2) ^ gf_mul(a2, 3) ^ a3;
                s[i + 2] = a0 ^ a1 ^ gf_mul(a2, 2) ^ gf_mul(a3, 3);
                s[i + 3] = gf_mul(a0, 3) ^ a1 ^ a2 ^ gf_mul(a3, 2);
            }
        }
        aes_add_round_key(&mut s, round_key);
    }
    s
}

fn aes_decrypt_block(rk: &[[u8; 16]], block: &[u8; 16]) -> [u8; 16] {
    let nr = rk.len() - 1;
    let mut s = *block;
    aes_add_round_key(&mut s, &rk[nr]);
    for (round, round_key) in rk.iter().enumerate().take(nr).rev() {
        // InvShiftRows
        let t = s;
        s[1] = t[13];
        s[5] = t[1];
        s[9] = t[5];
        s[13] = t[9];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[7];
        s[7] = t[11];
        s[11] = t[15];
        s[15] = t[3];
        for b in &mut s {
            *b = AES_INV_SBOX[usize::from(*b)];
        }
        aes_add_round_key(&mut s, round_key);
        if round > 0 {
            for c in 0..4 {
                let i = 4 * c;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
                s[i + 1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
                s[i + 2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
                s[i + 3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
            }
        }
    }
    s
}

fn aes_128_cbc_encrypt_nopad(key: &[u8; 16], iv: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let rk = aes_key_expand(key);
    let mut prev = *iv;
    let mut out = Vec::with_capacity(plaintext.len());
    for chunk in plaintext.as_chunks::<16>().0 {
        let mut blk = [0u8; 16];
        for ((dst, &c), &p) in blk.iter_mut().zip(chunk.iter()).zip(prev.iter()) {
            *dst = c ^ p;
        }
        let ct = aes_encrypt_block(&rk, &blk);
        out.extend_from_slice(&ct);
        prev = ct;
    }
    out
}

fn aes_cbc_decrypt_nopad(key: &[u8], iv: &[u8; 16], ciphertext: &[u8]) -> Option<Vec<u8>> {
    if !ciphertext.len().is_multiple_of(16) {
        return None;
    }
    let rk = aes_key_expand(key);
    let mut prev = *iv;
    let mut out = Vec::with_capacity(ciphertext.len());
    for chunk in ciphertext.as_chunks::<16>().0 {
        let mut pt = aes_decrypt_block(&rk, chunk);
        for (dst, &p) in pt.iter_mut().zip(prev.iter()) {
            *dst ^= p;
        }
        out.extend_from_slice(&pt);
        prev = *chunk;
    }
    Some(out)
}

fn aes_256_cbc_decrypt_nopad(key: &[u8; 32], iv: &[u8; 16], ciphertext: &[u8]) -> Option<Vec<u8>> {
    aes_cbc_decrypt_nopad(key, iv, ciphertext)
}

fn strip_pkcs7_padding(mut data: Vec<u8>) -> Option<Vec<u8>> {
    let pad = usize::from(*data.last()?);
    if !(1..=16).contains(&pad) || pad > data.len() {
        return None;
    }
    let split = data.len() - pad;
    if data[split..].iter().any(|&b| usize::from(b) != pad) {
        return None;
    }
    data.truncate(split);
    Some(data)
}

fn aes_128_cbc_decrypt_pkcs7(key: &[u8; 16], iv_and_ct: &[u8]) -> Option<Vec<u8>> {
    if iv_and_ct.len() < 32 || !iv_and_ct.len().is_multiple_of(16) {
        return None;
    }
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&iv_and_ct[..16]);
    let pt = aes_cbc_decrypt_nopad(key, &iv, &iv_and_ct[16..])?;
    strip_pkcs7_padding(pt)
}

fn aes_256_cbc_decrypt_pkcs7(key: &[u8; 32], iv_and_ct: &[u8]) -> Option<Vec<u8>> {
    if iv_and_ct.len() < 32 || !iv_and_ct.len().is_multiple_of(16) {
        return None;
    }
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&iv_and_ct[..16]);
    let pt = aes_cbc_decrypt_nopad(key, &iv, &iv_and_ct[16..])?;
    strip_pkcs7_padding(pt)
}

fn has_name_token(haystack: &[u8], token: &[u8]) -> bool {
    let mut start = 0;
    while let Some(pos) = find_subslice(&haystack[start..], token) {
        let abs = start + pos;
        let after = abs + token.len();
        if after >= haystack.len() || is_pdf_delimiter(haystack[after]) {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0)
}

fn is_pdf_delimiter(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b'\x0c'
            | 0
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

fn after_keyword_ok(bytes: &[u8], after: usize) -> bool {
    after >= bytes.len() || is_pdf_delimiter(bytes[after])
}

fn trim_pdf_ws(mut slice: &[u8]) -> &[u8] {
    while let Some(&first) = slice.first() {
        if is_pdf_ws(first) {
            slice = &slice[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = slice.last() {
        if is_pdf_ws(last) {
            slice = &slice[..slice.len() - 1];
        } else {
            break;
        }
    }
    slice
}

fn skip_pdf_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
    let n = bytes.len();
    while i < n {
        if is_pdf_ws(bytes[i]) {
            i += 1;
        } else if bytes[i] == b'%' {
            while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

fn skip_pdf_literal_string(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    let mut depth = 1usize;
    let n = bytes.len();
    while i < n && depth > 0 {
        let b = bytes[i];
        if b == b'\\' {
            i = (i + 2).min(n);
            continue;
        }
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
        }
        i += 1;
    }
    i
}

fn skip_pdf_hex_string(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'>' {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn find_dict_bounds(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    if !bytes.get(start..)?.starts_with(b"<<") {
        return None;
    }
    let mut i = start;
    let mut depth = 0usize;
    let n = bytes.len();
    while i < n {
        if bytes[i..].starts_with(b"<<") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b">>") {
            depth = depth.saturating_sub(1);
            i += 2;
            if depth == 0 {
                return Some((start, i));
            }
        } else if bytes[i] == b'(' {
            i = skip_pdf_literal_string(bytes, i);
        } else if bytes[i] == b'<' {
            i = skip_pdf_hex_string(bytes, i);
        } else if bytes[i] == b'%' {
            while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    None
}

fn find_array_bounds(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start).copied() != Some(b'[') {
        return None;
    }
    let mut i = start;
    let mut depth = 0usize;
    let n = bytes.len();
    while i < n {
        match bytes[i] {
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'(' => i = skip_pdf_literal_string(bytes, i),
            b'<' if bytes[i..].starts_with(b"<<") => i += 2,
            b'<' => i = skip_pdf_hex_string(bytes, i),
            b'%' => {
                while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    None
}

fn skip_single_value_token(bytes: &[u8], p: usize) -> usize {
    if p >= bytes.len() {
        return p;
    }
    if bytes[p..].starts_with(b"<<") {
        find_dict_bounds(bytes, p).map_or(bytes.len(), |(_, end)| end)
    } else if bytes[p] == b'[' {
        find_array_bounds(bytes, p).unwrap_or(bytes.len())
    } else if bytes[p] == b'(' {
        skip_pdf_literal_string(bytes, p)
    } else if bytes[p] == b'<' {
        skip_pdf_hex_string(bytes, p)
    } else if bytes[p] == b'/' {
        let mut q = p + 1;
        while q < bytes.len() && !is_pdf_delimiter(bytes[q]) {
            q += 1;
        }
        q
    } else {
        let mut q = p;
        while q < bytes.len() && !is_pdf_delimiter(bytes[q]) {
            q += 1;
        }
        if q == p {
            p + 1
        } else {
            q
        }
    }
}

fn dict_entries(dict: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut entries = Vec::new();
    let start = skip_pdf_ws_and_comments(dict, 0);
    if !dict.get(start..).is_some_and(|s| s.starts_with(b"<<")) {
        return entries;
    }
    let mut p = start + 2;
    let n = dict.len();

    while p < n {
        p = skip_pdf_ws_and_comments(dict, p);
        if p >= n || dict[p..].starts_with(b">>") {
            break;
        }
        if dict[p] != b'/' {
            p = skip_single_value_token(dict, p);
            continue;
        }

        let key_start = p;
        p += 1;
        while p < n && !is_pdf_delimiter(dict[p]) {
            p += 1;
        }
        let key = &dict[key_start..p];

        p = skip_pdf_ws_and_comments(dict, p);
        if p >= n || dict[p..].starts_with(b">>") {
            break;
        }
        let val_start = p;
        let val_end = if dict[p..].starts_with(b"<<") {
            let end = find_dict_bounds(dict, p).map_or(n, |(_, e)| e);
            p = end;
            end
        } else if dict[p] == b'[' {
            let end = find_array_bounds(dict, p).unwrap_or(n);
            p = end;
            end
        } else if dict[p] == b'(' {
            let end = skip_pdf_literal_string(dict, p);
            p = end;
            end
        } else if dict[p] == b'<' {
            let end = skip_pdf_hex_string(dict, p);
            p = end;
            end
        } else if dict[p] == b'/' {
            let mut q = p + 1;
            while q < n && !is_pdf_delimiter(dict[q]) {
                q += 1;
            }
            p = q;
            q
        } else {
            let mut q = p;
            let mut last_end = p;
            loop {
                q = skip_pdf_ws_and_comments(dict, q);
                if q >= n
                    || dict[q..].starts_with(b">>")
                    || matches!(dict[q], b'/' | b'[' | b']' | b'(' | b'<')
                {
                    break;
                }
                let tok_start = q;
                while q < n && !is_pdf_delimiter(dict[q]) {
                    q += 1;
                }
                if q == tok_start {
                    q += 1;
                }
                last_end = q;
            }
            p = q;
            last_end
        };

        entries.push((key, &dict[val_start..val_end]));
    }

    entries
}

fn dict_lookup<'a>(dict: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    dict_entries(dict)
        .into_iter()
        .find_map(|(k, v)| (k == key).then_some(v))
}

fn parse_objects(bytes: &[u8]) -> (BTreeMap<u32, PdfObject<'_>>, Vec<u32>) {
    let mut map = BTreeMap::new();
    let mut objstm_nums = Vec::new();
    let mut i = 0usize;
    let n = bytes.len();

    while i < n {
        if bytes[i].is_ascii_digit() && (i == 0 || is_pdf_delimiter(bytes[i - 1])) {
            if let Some((num, gen_num, body_start)) = parse_obj_header(bytes, i) {
                let obj_offset = i;
                let p = skip_pdf_ws_and_comments(bytes, body_start);
                if p < n && bytes[p..].starts_with(b"<<") {
                    if let Some((d_start, d_end)) = find_dict_bounds(bytes, p) {
                        let dict_slice = &bytes[d_start..d_end];
                        let after_dict = skip_pdf_ws_and_comments(bytes, d_end);
                        if bytes[after_dict..].starts_with(b"stream") {
                            let mut s_after = after_dict + 6;
                            while s_after < n && matches!(bytes[s_after], b' ' | b'\t') {
                                s_after += 1;
                            }
                            let stream_start = if bytes[s_after..].starts_with(b"\r\n") {
                                Some(s_after + 2)
                            } else if s_after < n && matches!(bytes[s_after], b'\n' | b'\r') {
                                Some(s_after + 1)
                            } else {
                                None
                            };
                            if let Some(s_start) = stream_start {
                                if let Some((stream_slice, indirect_len, next_i)) =
                                    extract_stream_slice(bytes, dict_slice, s_start)
                                {
                                    map.insert(
                                        num,
                                        PdfObject {
                                            num,
                                            gen_num,
                                            file_offset: obj_offset,
                                            in_objstm: false,
                                            dict: Cow::Borrowed(dict_slice),
                                            stream: Some(Cow::Borrowed(stream_slice)),
                                            indirect_len_ref: indirect_len
                                                .map(|ref_num| (ref_num, s_start)),
                                        },
                                    );
                                    if is_dict_type(dict_slice, b"/ObjStm") {
                                        objstm_nums.push(num);
                                    }
                                    i = next_i;
                                    continue;
                                }
                            }
                        }

                        if let Some(end_rel) = find_endobj(&bytes[d_end..]) {
                            map.insert(
                                num,
                                PdfObject {
                                    num,
                                    gen_num,
                                    file_offset: obj_offset,
                                    in_objstm: false,
                                    dict: Cow::Borrowed(dict_slice),
                                    stream: None,
                                    indirect_len_ref: None,
                                },
                            );
                            i = d_end + end_rel + 6;
                            continue;
                        }
                    }
                }

                if let Some(end_rel) = find_endobj_safe(&bytes[body_start..]) {
                    let body = trim_pdf_ws(&bytes[body_start..body_start + end_rel]);
                    map.insert(
                        num,
                        PdfObject {
                            num,
                            gen_num,
                            file_offset: obj_offset,
                            in_objstm: false,
                            dict: Cow::Borrowed(body),
                            stream: None,
                            indirect_len_ref: None,
                        },
                    );
                    i = body_start + end_rel + 6;
                    continue;
                }
            }
        }
        i += 1;
    }

    (map, objstm_nums)
}

fn resolve_indirect_stream_lengths<'a>(
    bytes: &'a [u8],
    objects: &mut BTreeMap<u32, PdfObject<'a>>,
) {
    let mut updates: Vec<(u32, usize, usize)> = Vec::new();
    for obj in objects.values() {
        if let Some((len_ref, s_start)) = obj.indirect_len_ref {
            if let Some(len_obj) = objects.get(&len_ref) {
                if let Some(len) = parse_nonneg_usize(&len_obj.dict) {
                    if let Some(s_end) = s_start.checked_add(len) {
                        if s_end <= bytes.len() {
                            let mut es = s_end;
                            while es < bytes.len()
                                && matches!(bytes[es], b' ' | b'\t' | b'\r' | b'\n')
                            {
                                es += 1;
                            }
                            if bytes[es..].starts_with(b"endstream")
                                && after_keyword_ok(bytes, es + 9)
                            {
                                updates.push((obj.num, s_start, s_end));
                            }
                        }
                    }
                }
            }
        }
    }
    for (num, s_start, s_end) in updates {
        if let Some(obj) = objects.get_mut(&num) {
            obj.stream = Some(Cow::Borrowed(&bytes[s_start..s_end]));
        }
    }
}

fn extract_stream_slice<'a>(
    bytes: &'a [u8],
    dict_slice: &[u8],
    s_start: usize,
) -> Option<(&'a [u8], Option<u32>, usize)> {
    let n = bytes.len();
    let mut indirect_len_ref = None;
    if let Some(len_val) = dict_lookup(dict_slice, b"/Length") {
        let trimmed = trim_pdf_ws(len_val);
        if let Some(len) = parse_nonneg_usize(trimmed) {
            if let Some(s_end) = s_start.checked_add(len) {
                if s_end <= n {
                    let mut es = s_end;
                    while es < n && matches!(bytes[es], b' ' | b'\t' | b'\r' | b'\n') {
                        es += 1;
                    }
                    if bytes[es..].starts_with(b"endstream") && after_keyword_ok(bytes, es + 9) {
                        let after_es = es + 9;
                        let next_i = find_endobj(&bytes[after_es..])
                            .map_or(after_es, |rel| after_es + rel + 6);
                        return Some((&bytes[s_start..s_end], None, next_i));
                    }
                }
            }
        } else if let Some((ref_num, _)) = parse_indirect_ref(trimmed) {
            indirect_len_ref = Some(ref_num);
        }
    }

    let (raw_len, after_endobj) = find_endstream_and_endobj(&bytes[s_start..])?;
    let mut raw = &bytes[s_start..s_start + raw_len];
    if raw.ends_with(b"\r\n") {
        raw = &raw[..raw.len() - 2];
    } else if raw.ends_with(b"\n") || raw.ends_with(b"\r") {
        raw = &raw[..raw.len() - 1];
    }
    Some((raw, indirect_len_ref, s_start + after_endobj))
}

fn find_endstream_and_endobj(slice: &[u8]) -> Option<(usize, usize)> {
    let mut start = 0usize;
    let mut first_es: Option<usize> = None;

    while let Some(pos) = find_subslice(&slice[start..], b"endstream") {
        let abs = start + pos;
        let before_ok = abs == 0 || is_pdf_delimiter(slice[abs - 1]);
        let after = abs + 9;
        if before_ok && after_keyword_ok(slice, after) {
            if first_es.is_none() {
                first_es = Some(abs);
            }
            let ws_end = skip_pdf_ws_and_comments(slice, after);
            if slice[ws_end..].starts_with(b"endobj") && after_keyword_ok(slice, ws_end + 6) {
                return Some((abs, ws_end + 6));
            }
        }
        start = abs + 1;
    }

    if let Some(es) = first_es {
        let next_i = find_endobj(&slice[es + 9..]).map_or(es + 9, |rel| es + 9 + rel + 6);
        return Some((es, next_i));
    }
    None
}

fn parse_obj_header(bytes: &[u8], start: usize) -> Option<(u32, u16, usize)> {
    let mut p = start;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    if p == start {
        return None;
    }
    let num: u32 = std::str::from_utf8(&bytes[start..p]).ok()?.parse().ok()?;
    let sp1 = p;
    while p < bytes.len() && is_pdf_ws(bytes[p]) {
        p += 1;
    }
    if p == sp1 {
        return None;
    }
    let gen_start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    if p == gen_start {
        return None;
    }
    let gen_num: u16 = std::str::from_utf8(&bytes[gen_start..p])
        .ok()?
        .parse()
        .ok()?;
    let sp2 = p;
    while p < bytes.len() && is_pdf_ws(bytes[p]) {
        p += 1;
    }
    if p == sp2 || !bytes[p..].starts_with(b"obj") {
        return None;
    }
    let after = p + 3;
    if after < bytes.len() && !is_pdf_delimiter(bytes[after]) {
        return None;
    }
    Some((num, gen_num, after))
}

fn find_endobj(slice: &[u8]) -> Option<usize> {
    let mut start = 0;
    while let Some(pos) = find_subslice(&slice[start..], b"endobj") {
        let abs = start + pos;
        let before_ok = abs == 0 || is_pdf_delimiter(slice[abs - 1]);
        let after = abs + 6;
        if before_ok && after_keyword_ok(slice, after) {
            return Some(abs);
        }
        start = abs + 1;
    }
    None
}

fn find_endobj_safe(slice: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    let n = slice.len();
    while i < n {
        if slice[i] == b'(' {
            i = skip_pdf_literal_string(slice, i);
        } else if slice[i] == b'<' {
            if slice[i..].starts_with(b"<<") {
                i = find_dict_bounds(slice, i).map_or(i + 2, |(_, end)| end);
            } else {
                i = skip_pdf_hex_string(slice, i);
            }
        } else if slice[i] == b'[' {
            i = find_array_bounds(slice, i).unwrap_or(i + 1);
        } else if slice[i] == b'%' {
            while i < n && slice[i] != b'\n' && slice[i] != b'\r' {
                i += 1;
            }
        } else if slice[i..].starts_with(b"endobj")
            && (i == 0 || is_pdf_delimiter(slice[i - 1]))
            && after_keyword_ok(slice, i + 6)
        {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

fn unpack_object_streams(
    objects: &mut BTreeMap<u32, PdfObject<'_>>,
    objstm_nums: &[u32],
    crypt: Option<&PdfCrypt>,
    budget: &mut DecodeBudget,
) -> Result<(), &'static str> {
    if objstm_nums.is_empty() {
        return Ok(());
    }

    // Deduplicate and process newest (highest file_offset) ObjStms first
    let mut unique_stms: Vec<(usize, u32)> = objstm_nums
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|num| objects.get(&num).map(|o| (o.file_offset, num)))
        .collect();
    unique_stms.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut extracted: Vec<(u32, usize, Vec<u8>)> = Vec::new();
    let mut copied_budget = 0usize;

    for (stm_offset, stm_num) in unique_stms {
        let Some(obj) = objects.get(&stm_num) else {
            continue;
        };
        let Some(raw) = obj.stream.as_deref() else {
            continue;
        };
        let Some(n_objs) = dict_lookup(&obj.dict, b"/N").and_then(|v| resolve_usize(objects, v))
        else {
            continue;
        };
        let Some(first) = dict_lookup(&obj.dict, b"/First").and_then(|v| resolve_usize(objects, v))
        else {
            continue;
        };
        if n_objs == 0 || n_objs > MAX_OBJSTM_OBJECTS {
            continue;
        }

        let decoded = decode_object_stream(objects, obj, raw, crypt, budget)?;
        if first > decoded.len() {
            continue;
        }
        let pairs = parse_objstm_header(&decoded[..first], n_objs);
        if pairs.is_empty() {
            continue;
        }

        // Security fix (P0-4): enforce unique, strictly-ordered offsets so a crafted
        // ObjStm with duplicate offsets cannot amplify 1 MiB into tens of GiB.
        let mut valid_entries: Vec<(usize, u32)> = Vec::with_capacity(pairs.len());
        let mut seen_offsets: BTreeSet<usize> = BTreeSet::new();
        for (obj_num, rel_off) in pairs {
            let Some(abs_off) = first.checked_add(rel_off) else {
                continue;
            };
            if abs_off >= decoded.len() {
                continue;
            }
            if !seen_offsets.insert(abs_off) {
                return Err("malformed_objstm");
            }
            valid_entries.push((abs_off, obj_num));
        }
        valid_entries.sort_unstable_by_key(|&(off, _)| off);

        for (idx, &(start, obj_num)) in valid_entries.iter().enumerate() {
            let end = if idx + 1 < valid_entries.len() {
                valid_entries[idx + 1].0
            } else {
                decoded.len()
            };
            let slice = trim_pdf_ws(&decoded[start..end]);
            if !slice.is_empty() {
                copied_budget = copied_budget.saturating_add(slice.len());
                if copied_budget > MAX_TOTAL_DECOMPRESSED {
                    return Err("decompressed_budget_exceeded");
                }
                extracted.push((obj_num, stm_offset, slice.to_vec()));
            }
        }
    }

    for (num, stm_offset, data) in extracted {
        let should_insert = match objects.get(&num) {
            None => true,
            Some(existing) => stm_offset > existing.file_offset,
        };
        if should_insert {
            objects.insert(
                num,
                PdfObject {
                    num,
                    gen_num: 0,
                    file_offset: stm_offset,
                    in_objstm: true,
                    dict: Cow::Owned(data),
                    stream: None,
                    indirect_len_ref: None,
                },
            );
        }
    }
    Ok(())
}

fn parse_objstm_header(header: &[u8], expected_count: usize) -> Vec<(u32, usize)> {
    let mut pairs = Vec::with_capacity(expected_count.min(1024));
    let mut p = 0usize;
    let n = header.len();

    for _ in 0..expected_count {
        p = skip_pdf_ws_and_comments(header, p);
        let obj_start = p;
        while p < n && header[p].is_ascii_digit() {
            p += 1;
        }
        if p == obj_start {
            break;
        }
        let Ok(obj_num) = std::str::from_utf8(&header[obj_start..p])
            .unwrap_or("")
            .parse::<u32>()
        else {
            break;
        };

        p = skip_pdf_ws_and_comments(header, p);
        let off_start = p;
        while p < n && header[p].is_ascii_digit() {
            p += 1;
        }
        if p == off_start {
            break;
        }
        let Ok(rel_off) = std::str::from_utf8(&header[off_start..p])
            .unwrap_or("")
            .parse::<usize>()
        else {
            break;
        };
        pairs.push((obj_num, rel_off));
    }

    pairs
}

fn resolve_ref_slice<'a, 'b>(
    objects: &'a BTreeMap<u32, PdfObject<'b>>,
    mut slice: &'a [u8],
) -> &'a [u8] {
    for _ in 0..MAX_REF_DEPTH {
        let trimmed = trim_pdf_ws(slice);
        if let Some((num, consumed)) = parse_indirect_ref(trimmed) {
            if trim_pdf_ws(&trimmed[consumed..]).is_empty() {
                if let Some(obj) = objects.get(&num) {
                    slice = &obj.dict;
                    continue;
                }
            }
        }
        return trimmed;
    }
    trim_pdf_ws(slice)
}

fn parse_nonneg_usize(slice: &[u8]) -> Option<usize> {
    let s = std::str::from_utf8(trim_pdf_ws(slice)).ok()?;
    s.parse::<usize>().ok()
}

fn parse_i64(slice: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(trim_pdf_ws(slice)).ok()?;
    s.parse::<i64>().ok()
}

fn resolve_usize(objects: &BTreeMap<u32, PdfObject<'_>>, slice: &[u8]) -> Option<usize> {
    parse_nonneg_usize(resolve_ref_slice(objects, slice))
}

fn parse_name_token(slice: &[u8]) -> Option<&[u8]> {
    let p = skip_pdf_ws_and_comments(slice, 0);
    if p >= slice.len() || slice[p] != b'/' {
        return None;
    }
    let mut end = p + 1;
    while end < slice.len() && !is_pdf_delimiter(slice[end]) {
        end += 1;
    }
    Some(&slice[p..end])
}

fn decode_pdf_name(raw_name: &[u8]) -> Option<String> {
    let name = raw_name.strip_prefix(b"/")?;
    let mut out = String::with_capacity(name.len());
    let mut i = 0usize;
    while i < name.len() {
        if name[i] == b'#' && i + 2 < name.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(name[i + 1]), hex_nibble(name[i + 2])) {
                out.push(char::from((hi << 4) | lo));
                i += 3;
                continue;
            }
        }
        out.push(char::from(name[i]));
        i += 1;
    }
    Some(out)
}

fn is_dict_type(dict: &[u8], expected: &[u8]) -> bool {
    dict_has_name(dict, b"/Type", expected)
}

fn dict_has_name(dict: &[u8], key: &[u8], expected: &[u8]) -> bool {
    dict_lookup(dict, key)
        .and_then(parse_name_token)
        .is_some_and(|name| name == expected)
}

fn parse_array_elements(slice: &[u8]) -> Vec<&[u8]> {
    let mut items = Vec::new();
    let start = skip_pdf_ws_and_comments(slice, 0);
    if slice.get(start).copied() != Some(b'[') {
        return items;
    }
    let mut p = start + 1;
    let n = slice.len();

    while p < n {
        p = skip_pdf_ws_and_comments(slice, p);
        if p >= n || slice[p] == b']' {
            break;
        }
        let elem_start = p;
        if slice[p..].starts_with(b"<<") {
            p = find_dict_bounds(slice, p).map_or(n, |(_, e)| e);
        } else if slice[p] == b'[' {
            p = find_array_bounds(slice, p).unwrap_or(n);
        } else if slice[p] == b'(' {
            p = skip_pdf_literal_string(slice, p);
        } else if slice[p] == b'<' {
            p = skip_pdf_hex_string(slice, p);
        } else if slice[p] == b'/' {
            p += 1;
            while p < n && !is_pdf_delimiter(slice[p]) {
                p += 1;
            }
        } else if let Some((_, consumed)) = parse_indirect_ref(&slice[p..]) {
            p += consumed;
        } else {
            while p < n && !is_pdf_delimiter(slice[p]) {
                p += 1;
            }
            if p == elem_start {
                p += 1;
                continue;
            }
        }
        items.push(&slice[elem_start..p]);
    }
    items
}

fn normalize_rotate(raw: i64) -> i32 {
    match raw.rem_euclid(360) {
        90 => 90,
        180 => 180,
        270 => 270,
        _ => 0,
    }
}

fn page_rotate_from_chain(objects: &BTreeMap<u32, PdfObject<'_>>, chain: &[u32]) -> i32 {
    let mut rotate = 0i32;
    for &node_num in chain {
        if let Some(obj) = objects.get(&node_num) {
            if let Some(val) = dict_lookup(&obj.dict, b"/Rotate") {
                if let Some(deg) = parse_i64(resolve_ref_slice(objects, val)) {
                    rotate = normalize_rotate(deg);
                }
            }
        }
    }
    rotate
}

fn collect_pages(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    trailer_root: Option<u32>,
) -> Vec<PageSpec> {
    let mut ordered = Vec::new();
    let mut visited = BTreeSet::new();

    let catalog = trailer_root
        .and_then(|num| objects.get(&num))
        .filter(|o| is_dict_type(&o.dict, b"/Catalog") || dict_lookup(&o.dict, b"/Pages").is_some())
        .or_else(|| {
            objects
                .values()
                .filter(|o| is_dict_type(&o.dict, b"/Catalog"))
                .max_by_key(|o| o.file_offset)
        });

    if let Some(catalog) = catalog {
        if let Some(pages_ref) = first_indirect_ref_after(&catalog.dict, b"/Pages") {
            walk_page_tree(objects, pages_ref, &[], &mut visited, &mut ordered);
        }
    }

    if ordered.is_empty() {
        for obj in objects.values() {
            if is_dict_type(&obj.dict, b"/Page") {
                let mut chain = Vec::new();
                let mut seen = BTreeSet::new();
                let mut cur = obj.num;
                while seen.insert(cur) && chain.len() < MAX_REF_DEPTH {
                    chain.push(cur);
                    let Some(cur_obj) = objects.get(&cur) else {
                        break;
                    };
                    let Some(parent) = first_indirect_ref_after(&cur_obj.dict, b"/Parent") else {
                        break;
                    };
                    cur = parent;
                }
                chain.reverse();
                let rotate = page_rotate_from_chain(objects, &chain);
                ordered.push(PageSpec {
                    content_streams: content_refs(objects, &obj.dict),
                    resources_chain: chain,
                    rotate,
                });
            }
        }
    }

    ordered
}

fn walk_page_tree(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    node_num: u32,
    ancestors: &[u32],
    visited: &mut BTreeSet<u32>,
    out: &mut Vec<PageSpec>,
) {
    if !visited.insert(node_num) || out.len() > MAX_PAGES || ancestors.len() >= MAX_REF_DEPTH {
        return;
    }
    let Some(obj) = objects.get(&node_num) else {
        return;
    };
    let mut chain = ancestors.to_vec();
    chain.push(node_num);

    if is_dict_type(&obj.dict, b"/Page") {
        let rotate = page_rotate_from_chain(objects, &chain);
        out.push(PageSpec {
            content_streams: content_refs(objects, &obj.dict),
            resources_chain: chain,
            rotate,
        });
        return;
    }
    for kid in indirect_refs_array_after(objects, &obj.dict, b"/Kids") {
        walk_page_tree(objects, kid, &chain, visited, out);
    }
}

fn first_indirect_ref_after(dict: &[u8], key: &[u8]) -> Option<u32> {
    let val = dict_lookup(dict, key)?;
    parse_indirect_ref(trim_pdf_ws(val)).map(|(num, _)| num)
}

fn content_refs(objects: &BTreeMap<u32, PdfObject<'_>>, dict: &[u8]) -> Vec<u32> {
    let Some(val) = dict_lookup(dict, b"/Contents") else {
        return Vec::new();
    };
    let trimmed = trim_pdf_ws(val);
    if trimmed.starts_with(b"[") {
        return parse_ref_list(trimmed);
    }
    if let Some((num, _)) = parse_indirect_ref(trimmed) {
        if let Some(obj) = objects.get(&num) {
            if obj.stream.is_none() && trim_pdf_ws(&obj.dict).starts_with(b"[") {
                return parse_ref_list(&obj.dict);
            }
        }
        return vec![num];
    }
    Vec::new()
}

fn indirect_refs_array_after(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    dict: &[u8],
    key: &[u8],
) -> Vec<u32> {
    let Some(val) = dict_lookup(dict, key) else {
        return Vec::new();
    };
    let resolved = resolve_ref_slice(objects, val);
    if resolved.starts_with(b"[") {
        parse_ref_list(resolved)
    } else {
        Vec::new()
    }
}

fn parse_ref_list(slice: &[u8]) -> Vec<u32> {
    parse_array_elements(slice)
        .into_iter()
        .filter_map(|elem| parse_indirect_ref(trim_pdf_ws(elem)).map(|(num, _)| num))
        .collect()
}

fn parse_indirect_ref(slice: &[u8]) -> Option<(u32, usize)> {
    let mut p = 0usize;
    while p < slice.len() && slice[p].is_ascii_digit() {
        p += 1;
    }
    if p == 0 {
        return None;
    }
    let num: u32 = std::str::from_utf8(&slice[..p]).ok()?.parse().ok()?;
    let sp1 = p;
    while p < slice.len() && is_pdf_ws(slice[p]) {
        p += 1;
    }
    if p == sp1 {
        return None;
    }
    let g_start = p;
    while p < slice.len() && slice[p].is_ascii_digit() {
        p += 1;
    }
    if p == g_start {
        return None;
    }
    let sp2 = p;
    while p < slice.len() && is_pdf_ws(slice[p]) {
        p += 1;
    }
    if p == sp2 || p >= slice.len() || slice[p] != b'R' {
        return None;
    }
    let after = p + 1;
    if after < slice.len() && !is_pdf_delimiter(slice[after]) {
        return None;
    }
    Some((num, after))
}

// --- Stream Decompression & Predictors ---

fn decode_object_stream(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    obj: &PdfObject<'_>,
    raw: &[u8],
    crypt: Option<&PdfCrypt>,
    budget: &mut DecodeBudget,
) -> Result<Vec<u8>, &'static str> {
    let decrypted: Cow<'_, [u8]> = if let Some(c) = crypt {
        if obj.in_objstm {
            Cow::Borrowed(raw)
        } else {
            Cow::Owned(c.decrypt_stream(obj.num, obj.gen_num, &obj.dict, raw)?)
        }
    } else {
        Cow::Borrowed(raw)
    };
    decode_stream(objects, &obj.dict, &decrypted, budget)
}

fn inflate_flate_resilient(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(raw, MAX_STREAM_DECOMPRESSED) {
        Ok(buf) => return Ok(buf),
        Err(err) if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
            return Err("stream_over_budget");
        }
        Err(_) => {}
    }

    let mut trimmed = raw;
    while let Some(&first) = trimmed.first() {
        if matches!(first, b' ' | b'\t' | b'\r' | b'\n') {
            trimmed = &trimmed[1..];
        } else {
            break;
        }
    }
    if trimmed.len() != raw.len() && !trimmed.is_empty() {
        match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
            trimmed,
            MAX_STREAM_DECOMPRESSED,
        ) {
            Ok(buf) => return Ok(buf),
            Err(err) if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                return Err("stream_over_budget");
            }
            Err(_) => {}
        }
    }

    // Fallback for real-world PDFs with valid 2-byte zlib header but missing/corrupt Adler-32 trailer
    if trimmed.len() >= 3 {
        let cmf = trimmed[0];
        let flg = trimmed[1];
        let check = (u16::from(cmf) << 8) | u16::from(flg);
        if (cmf & 0x0F) == 8 && check.is_multiple_of(31) {
            let hdr_len = if (flg & 0x20) != 0 { 6 } else { 2 };
            if hdr_len < trimmed.len() {
                match miniz_oxide::inflate::decompress_to_vec_with_limit(
                    &trimmed[hdr_len..],
                    MAX_STREAM_DECOMPRESSED,
                ) {
                    Ok(buf) => return Ok(buf),
                    Err(err) if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                        return Err("stream_over_budget");
                    }
                    Err(_) => {}
                }
            }
        }
    }

    // Final fallback: raw RFC 1951 deflate stream without zlib wrapper
    match miniz_oxide::inflate::decompress_to_vec_with_limit(trimmed, MAX_STREAM_DECOMPRESSED) {
        Ok(buf) => Ok(buf),
        Err(err) if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
            Err("stream_over_budget")
        }
        Err(_) => Err("flate_decode_failed"),
    }
}

fn decode_lzw(raw: &[u8], early_change: usize) -> Result<Vec<u8>, &'static str> {
    let mut bit_buf: u64 = 0;
    let mut bit_count: u32 = 0;
    let mut pos = 0usize;

    let read_code =
        |bits: u32, pos: &mut usize, bit_buf: &mut u64, bit_count: &mut u32| -> Option<u16> {
            while *bit_count < bits {
                if *pos >= raw.len() {
                    return None;
                }
                *bit_buf = (*bit_buf << 8) | u64::from(raw[*pos]);
                *bit_count += 8;
                *pos += 1;
            }
            *bit_count -= bits;
            let mask = (1u64 << bits) - 1;
            Some(((*bit_buf >> *bit_count) & mask) as u16)
        };

    let mut table: Vec<Vec<u8>> = Vec::with_capacity(4096);
    let init_table = |t: &mut Vec<Vec<u8>>| {
        t.clear();
        for b in 0u8..=255 {
            t.push(vec![b]);
        }
        t.push(Vec::new()); // 256: Clear
        t.push(Vec::new()); // 257: EOD
    };
    init_table(&mut table);

    let mut code_size: u32 = 9;
    let mut prev: Option<Vec<u8>> = None;
    let mut out = Vec::new();

    while let Some(code) = read_code(code_size, &mut pos, &mut bit_buf, &mut bit_count) {
        if code == 256 {
            init_table(&mut table);
            code_size = 9;
            prev = None;
            continue;
        }
        if code == 257 {
            break;
        }
        let code_idx = usize::from(code);
        let entry = if code_idx < table.len() {
            table[code_idx].clone()
        } else if code_idx == table.len() {
            let Some(ref p) = prev else {
                return Err("stream_decode_failed");
            };
            let mut next = p.clone();
            if let Some(&first) = p.first() {
                next.push(first);
            }
            next
        } else {
            return Err("stream_decode_failed");
        };

        if out.len().saturating_add(entry.len()) > MAX_STREAM_DECOMPRESSED {
            return Err("stream_over_budget");
        }
        out.extend_from_slice(&entry);

        if let Some(ref p) = prev {
            if table.len() < 4096 {
                let mut new_entry = p.clone();
                if let Some(&first) = entry.first() {
                    new_entry.push(first);
                }
                table.push(new_entry);
                if code_size < 12 && table.len() + early_change == (1usize << code_size) {
                    code_size += 1;
                }
            }
        }
        prev = Some(entry);
    }

    Ok(out)
}

fn decode_run_length(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < raw.len() {
        let len = raw[i];
        i += 1;
        if len == 128 {
            break;
        } else if len < 128 {
            let count = usize::from(len) + 1;
            if i + count > raw.len() {
                return Err("stream_decode_failed");
            }
            if out.len().saturating_add(count) > MAX_STREAM_DECOMPRESSED {
                return Err("stream_over_budget");
            }
            out.extend_from_slice(&raw[i..i + count]);
            i += count;
        } else {
            let count = 257usize - usize::from(len);
            if i >= raw.len() {
                return Err("stream_decode_failed");
            }
            let val = raw[i];
            i += 1;
            if out.len().saturating_add(count) > MAX_STREAM_DECOMPRESSED {
                return Err("stream_over_budget");
            }
            out.resize(out.len() + count, val);
        }
    }
    Ok(out)
}

fn decode_stream(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    dict: &[u8],
    raw: &[u8],
    budget: &mut DecodeBudget,
) -> Result<Vec<u8>, &'static str> {
    let Some(filter_val) = dict_lookup(dict, b"/Filter") else {
        if raw.len() > MAX_STREAM_DECOMPRESSED {
            return Err("stream_over_budget");
        }
        budget.account(raw.len())?;
        return Ok(raw.to_vec());
    };

    let resolved_filter = resolve_ref_slice(objects, filter_val);
    let filter_names: Vec<&[u8]> = if resolved_filter.starts_with(b"[") {
        parse_array_elements(resolved_filter)
            .into_iter()
            .filter_map(parse_name_token)
            .collect()
    } else if let Some(name) = parse_name_token(resolved_filter) {
        vec![name]
    } else {
        Vec::new()
    };

    if filter_names.is_empty() {
        return Err("unsupported_pdf_filter");
    }

    let parms_list: Vec<Option<&[u8]>> = match dict_lookup(dict, b"/DecodeParms") {
        Some(parms_val) => {
            let resolved_parms = resolve_ref_slice(objects, parms_val);
            if resolved_parms.starts_with(b"[") {
                parse_array_elements(resolved_parms)
                    .into_iter()
                    .map(|elem| {
                        let d = resolve_ref_slice(objects, elem);
                        d.starts_with(b"<<").then_some(d)
                    })
                    .collect()
            } else if resolved_parms.starts_with(b"<<") {
                vec![Some(resolved_parms); filter_names.len()]
            } else {
                vec![None; filter_names.len()]
            }
        }
        None => vec![None; filter_names.len()],
    };

    let mut current: Cow<'_, [u8]> = Cow::Borrowed(raw);
    for (idx, &filter) in filter_names.iter().enumerate() {
        let parms = parms_list.get(idx).copied().flatten();
        let next = match filter {
            b"/FlateDecode" | b"/Fl" => {
                let mut inflated = inflate_flate_resilient(&current)?;
                if let Some(p_dict) = parms {
                    inflated = apply_predictor(objects, p_dict, &inflated)?;
                }
                inflated
            }
            b"/LZWDecode" | b"/LZW" => {
                let early_change = parms
                    .and_then(|p| dict_lookup(p, b"/EarlyChange"))
                    .and_then(|v| parse_i64(resolve_ref_slice(objects, v)))
                    .map_or(1usize, |v| if v == 0 { 0 } else { 1 });
                let mut decoded = decode_lzw(&current, early_change)?;
                if let Some(p_dict) = parms {
                    decoded = apply_predictor(objects, p_dict, &decoded)?;
                }
                decoded
            }
            b"/RunLengthDecode" | b"/RL" => decode_run_length(&current)?,
            b"/ASCIIHexDecode" | b"/AHx" => decode_ascii_hex(&current)?,
            b"/ASCII85Decode" | b"/A85" => decode_ascii85(&current)?,
            b"/Crypt" => {
                let is_identity = match parms
                    .and_then(|p| dict_lookup(p, b"/Name"))
                    .and_then(parse_name_token)
                {
                    None | Some(b"/Identity") => true,
                    Some(_) => false,
                };
                if !is_identity {
                    return Err("unsupported_pdf_filter");
                }
                current.to_vec()
            }
            _ => return Err("unsupported_pdf_filter"),
        };
        current = Cow::Owned(next);
    }

    let out = current.into_owned();
    budget.account(out.len())?;
    Ok(out)
}

fn apply_predictor(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    parms_dict: &[u8],
    data: &[u8],
) -> Result<Vec<u8>, &'static str> {
    let predictor = dict_lookup(parms_dict, b"/Predictor")
        .and_then(|v| parse_i64(resolve_ref_slice(objects, v)))
        .unwrap_or(1);
    if predictor <= 1 {
        return Ok(data.to_vec());
    }

    let columns = dict_lookup(parms_dict, b"/Columns")
        .and_then(|v| resolve_usize(objects, v))
        .unwrap_or(1);
    let colors = dict_lookup(parms_dict, b"/Colors")
        .and_then(|v| resolve_usize(objects, v))
        .unwrap_or(1);
    let bpc = dict_lookup(parms_dict, b"/BitsPerComponent")
        .and_then(|v| resolve_usize(objects, v))
        .unwrap_or(8);

    if columns == 0 || colors == 0 || colors > 64 || !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
        return Err("flate_decode_failed");
    }

    if predictor == 2 {
        if bpc != 8 {
            return Err("flate_decode_failed");
        }
        let row_bytes = colors.checked_mul(columns).ok_or("flate_decode_failed")?;
        if row_bytes == 0 || !data.len().is_multiple_of(row_bytes) {
            return Err("flate_decode_failed");
        }
        let mut out = data.to_vec();
        for row in out.chunks_exact_mut(row_bytes) {
            for i in colors..row_bytes {
                row[i] = row[i].wrapping_add(row[i - colors]);
            }
        }
        return Ok(out);
    }

    if !(10..=15).contains(&predictor) {
        return Err("flate_decode_failed");
    }

    let bits_per_pixel = colors.checked_mul(bpc).ok_or("flate_decode_failed")?;
    let bpp = bits_per_pixel.div_ceil(8).max(1);
    let bits_per_row = bits_per_pixel
        .checked_mul(columns)
        .ok_or("flate_decode_failed")?;
    let row_bytes = bits_per_row.div_ceil(8);
    if row_bytes == 0 || row_bytes > MAX_STREAM_DECOMPRESSED {
        return Err("stream_over_budget");
    }
    let stride = row_bytes.checked_add(1).ok_or("flate_decode_failed")?;
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if !data.len().is_multiple_of(stride) {
        return Err("flate_decode_failed");
    }

    let rows = data.len() / stride;
    let mut out = Vec::with_capacity(rows * row_bytes);
    let mut prev = vec![0u8; row_bytes];
    let mut cur = vec![0u8; row_bytes];

    for chunk in data.chunks_exact(stride) {
        let tag = chunk[0];
        let src = &chunk[1..];
        match tag {
            0 => cur.copy_from_slice(src),
            1 => {
                for (i, &s) in src.iter().enumerate() {
                    let left = if i >= bpp { cur[i - bpp] } else { 0 };
                    cur[i] = s.wrapping_add(left);
                }
            }
            2 => {
                for ((c, &s), &p) in cur.iter_mut().zip(src).zip(&prev) {
                    *c = s.wrapping_add(p);
                }
            }
            3 => {
                for (i, &s) in src.iter().enumerate() {
                    let left = if i >= bpp { u16::from(cur[i - bpp]) } else { 0 };
                    let up = u16::from(prev[i]);
                    cur[i] = s.wrapping_add((((left + up) >> 1) & 0xff) as u8);
                }
            }
            4 => {
                for (i, &s) in src.iter().enumerate() {
                    let a = if i >= bpp { cur[i - bpp] } else { 0 };
                    let b = prev[i];
                    let c = if i >= bpp { prev[i - bpp] } else { 0 };
                    cur[i] = s.wrapping_add(paeth_predictor(a, b, c));
                }
            }
            _ => return Err("flate_decode_failed"),
        }
        out.extend_from_slice(&cur);
        std::mem::swap(&mut prev, &mut cur);
    }

    Ok(out)
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a_i = i32::from(a);
    let b_i = i32::from(b);
    let c_i = i32::from(c);
    let p = a_i + b_i - c_i;
    let pa = (p - a_i).abs();
    let pb = (p - b_i).abs();
    let pc = (p - c_i).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn decode_ascii_hex(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut nibbles = Vec::new();
    for &b in raw {
        if b == b'>' {
            break;
        }
        if is_pdf_ws(b) {
            continue;
        }
        let v = hex_nibble(b).ok_or("stream_decode_failed")?;
        nibbles.push(v);
        if nibbles.len().div_ceil(2) > MAX_STREAM_DECOMPRESSED {
            return Err("stream_over_budget");
        }
    }
    let mut out = Vec::with_capacity(nibbles.len().div_ceil(2));
    for chunk in nibbles.chunks(2) {
        let hi = chunk[0];
        let lo = chunk.get(1).copied().unwrap_or(0);
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn decode_ascii85(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut slice = trim_pdf_ws(raw);
    if let Some(rest) = slice.strip_prefix(b"<~") {
        slice = rest;
    }

    let mut out = Vec::new();
    let mut group = [0u32; 5];
    let mut count = 0usize;
    let mut i = 0usize;

    while i < slice.len() {
        let b = slice[i];
        if is_pdf_ws(b) {
            i += 1;
            continue;
        }
        if b == b'~' {
            if slice.get(i + 1) == Some(&b'>') {
                break;
            }
            return Err("stream_decode_failed");
        }
        if b == b'z' {
            if count != 0 {
                return Err("stream_decode_failed");
            }
            if out.len() + 4 > MAX_STREAM_DECOMPRESSED {
                return Err("stream_over_budget");
            }
            out.extend_from_slice(&[0u8; 4]);
            i += 1;
            continue;
        }
        if !(b'!'..=b'u').contains(&b) {
            return Err("stream_decode_failed");
        }
        group[count] = u32::from(b - b'!');
        count += 1;
        if count == 5 {
            let val: u64 = u64::from(group[0]) * 52_200_625
                + u64::from(group[1]) * 614_125
                + u64::from(group[2]) * 7_225
                + u64::from(group[3]) * 85
                + u64::from(group[4]);
            let val_u32 = u32::try_from(val).map_err(|_| "stream_decode_failed")?;
            if out.len() + 4 > MAX_STREAM_DECOMPRESSED {
                return Err("stream_over_budget");
            }
            out.extend_from_slice(&val_u32.to_be_bytes());
            count = 0;
        }
        i += 1;
    }

    if count == 1 {
        return Err("stream_decode_failed");
    }
    if count > 1 {
        for slot in &mut group[count..5] {
            *slot = 84;
        }
        let val: u64 = u64::from(group[0]) * 52_200_625
            + u64::from(group[1]) * 614_125
            + u64::from(group[2]) * 7_225
            + u64::from(group[3]) * 85
            + u64::from(group[4]);
        let val_u32 = u32::try_from(val).map_err(|_| "stream_decode_failed")?;
        let bytes = val_u32.to_be_bytes();
        let emit = count - 1;
        if out.len() + emit > MAX_STREAM_DECOMPRESSED {
            return Err("stream_over_budget");
        }
        out.extend_from_slice(&bytes[..emit]);
    }

    Ok(out)
}

// --- Font Resources, ToUnicode CMaps & Encodings ---

#[derive(Default)]
struct PageResources {
    fonts: BTreeMap<String, FontSlot>,
    xobjects: BTreeMap<String, u32>,
}

impl PageResources {
    fn resolve_font<'a>(
        &'a self,
        name: Option<&str>,
        cache: &'a BTreeMap<u32, FontInfo>,
    ) -> Option<&'a FontInfo> {
        let slot = self.fonts.get(name?)?;
        match slot {
            FontSlot::Cached(num) => cache.get(num),
            FontSlot::Inline(info) => Some(info.as_ref()),
        }
    }
}

#[derive(Clone, Debug)]
enum FontSlot {
    Cached(u32),
    Inline(Box<FontInfo>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseEncoding {
    Default,
    WinAnsi,
    MacRoman,
    Standard,
    Identity,
    Utf16Be,
    Gb18030,
    Big5,
    ShiftJis,
    EucKr,
}

#[derive(Clone, Debug)]
struct FontInfo {
    to_unicode: Option<ToUnicodeCmap>,
    base_encoding: BaseEncoding,
    differences: BTreeMap<u8, String>,
    is_type0: bool,
    simple_widths: Option<(u8, Vec<f64>)>,
    cid_default_width: Option<f64>,
    cid_widths: BTreeMap<u16, f64>,
    cid_width_ranges: Vec<(u16, u16, f64)>,
}

#[derive(Clone, Debug, Default)]
struct ToUnicodeCmap {
    map_1: BTreeMap<u8, String>,
    map_2: BTreeMap<u16, String>,
    ranges_1: Vec<(u8, u8, Vec<u16>)>,
    ranges_2: Vec<(u16, u16, Vec<u16>)>,
    cs_1: Vec<(u8, u8)>,
    cs_2: Vec<(u16, u16)>,
}

impl ToUnicodeCmap {
    fn lookup_1(&self, code: u8) -> Option<String> {
        if let Some(s) = self.map_1.get(&code) {
            return Some(s.clone());
        }
        let pos = self.ranges_1.partition_point(|&(lo, _, _)| lo <= code);
        if pos > 0 {
            let (lo, hi, ref base_units) = self.ranges_1[pos - 1];
            if lo <= code && code <= hi {
                return Some(increment_utf16_units(base_units, u16::from(code - lo)));
            }
        }
        None
    }

    fn lookup_2(&self, code: u16) -> Option<String> {
        if let Some(s) = self.map_2.get(&code) {
            return Some(s.clone());
        }
        let pos = self.ranges_2.partition_point(|&(lo, _, _)| lo <= code);
        if pos > 0 {
            let (lo, hi, ref base_units) = self.ranges_2[pos - 1];
            if lo <= code && code <= hi {
                return Some(increment_utf16_units(base_units, code - lo));
            }
        }
        None
    }

    fn in_cs_1(&self, b: u8) -> bool {
        self.cs_1.iter().any(|&(lo, hi)| lo <= b && b <= hi)
    }

    fn in_cs_2_high_byte(&self, b: u8) -> bool {
        self.cs_2
            .iter()
            .any(|&(lo, hi)| (lo >> 8) as u8 <= b && b <= (hi >> 8) as u8)
    }

    fn has_1byte(&self) -> bool {
        !self.map_1.is_empty() || !self.ranges_1.is_empty() || !self.cs_1.is_empty()
    }

    fn has_2byte(&self) -> bool {
        !self.map_2.is_empty() || !self.ranges_2.is_empty() || !self.cs_2.is_empty()
    }

    fn decode(&self, raw: &[u8], fallback: Option<&FontInfo>) -> (String, usize) {
        let has_1 = self.has_1byte();
        let has_2 = self.has_2byte();
        let mut out = String::new();
        let mut unmapped = 0usize;

        if has_2 && !has_1 {
            for chunk in raw.as_chunks::<2>().0 {
                let code = u16::from_be_bytes(*chunk);
                if let Some(s) = self.lookup_2(code) {
                    out.push_str(&s);
                } else {
                    unmapped += 1;
                }
            }
            return (out, unmapped);
        }

        if has_1 && !has_2 {
            for &b in raw {
                if let Some(s) = self.lookup_1(b) {
                    out.push_str(&s);
                } else if let Some(font) = fallback {
                    if font.base_encoding == BaseEncoding::Identity {
                        unmapped += 1;
                    } else {
                        out.push_str(&font.decode_single_byte(b));
                    }
                } else {
                    unmapped += 1;
                }
            }
            return (out, unmapped);
        }

        let mut i = 0usize;
        while i < raw.len() {
            // Only force 1-byte decode when codespace 1 is disjoint from 2-byte high bytes
            if !self.cs_1.is_empty() && self.in_cs_1(raw[i]) && !self.in_cs_2_high_byte(raw[i]) {
                if let Some(s) = self.lookup_1(raw[i]) {
                    out.push_str(&s);
                } else if let Some(font) = fallback {
                    if font.base_encoding != BaseEncoding::Identity {
                        out.push_str(&font.decode_single_byte(raw[i]));
                    } else {
                        unmapped += 1;
                    }
                } else {
                    unmapped += 1;
                }
                i += 1;
                continue;
            }
            if i + 1 < raw.len() {
                let code2 = u16::from_be_bytes([raw[i], raw[i + 1]]);
                if let Some(s) = self.lookup_2(code2) {
                    out.push_str(&s);
                    i += 2;
                    continue;
                }
            }
            if let Some(s) = self.lookup_1(raw[i]) {
                out.push_str(&s);
            } else if let Some(font) = fallback {
                if font.base_encoding != BaseEncoding::Identity {
                    out.push_str(&font.decode_single_byte(raw[i]));
                } else {
                    unmapped += 1;
                }
            } else {
                unmapped += 1;
            }
            i += 1;
        }
        (out, unmapped)
    }
}

fn increment_utf16_units(base_units: &[u16], delta: u16) -> String {
    if base_units.is_empty() {
        return String::new();
    }
    if delta == 0 {
        return String::from_utf16_lossy(base_units);
    }
    // Decode UTF-16BE to Unicode scalars so surrogate pairs increment cleanly without wrapping
    let mut chars: Vec<char> = char::decode_utf16(base_units.iter().copied())
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect();
    if let Some(last) = chars.last_mut() {
        let next_cp = u32::from(*last).saturating_add(u32::from(delta));
        *last = char::from_u32(next_cp).unwrap_or('\u{FFFD}');
    }
    chars.into_iter().collect()
}

fn parse_utf16be_units(bytes: &[u8]) -> Vec<u16> {
    if bytes.len() == 1 {
        return vec![u16::from(bytes[0])];
    }
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes(*c))
        .collect()
}

fn load_resources_from_slice(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    res_val: &[u8],
    crypt: Option<&PdfCrypt>,
    font_cache: &mut BTreeMap<u32, FontInfo>,
    budget: &mut DecodeBudget,
    out: &mut PageResources,
) -> Result<(), &'static str> {
    let res_dict = resolve_ref_slice(objects, res_val);
    if let Some(font_val) = dict_lookup(res_dict, b"/Font") {
        let font_dict = resolve_ref_slice(objects, font_val);
        for (k, v) in dict_entries(font_dict) {
            if let Some(name) = decode_pdf_name(k) {
                if let Some((font_obj_num, _)) = parse_indirect_ref(trim_pdf_ws(v)) {
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        font_cache.entry(font_obj_num)
                    {
                        if let Some(font_obj) = objects.get(&font_obj_num) {
                            let resolved_font = resolve_ref_slice(objects, &font_obj.dict);
                            let info = parse_font_info(objects, resolved_font, crypt, budget)?;
                            entry.insert(info);
                        }
                    }
                    if font_cache.contains_key(&font_obj_num) {
                        out.fonts.insert(name, FontSlot::Cached(font_obj_num));
                    }
                } else if trim_pdf_ws(v).starts_with(b"<<") {
                    let info = parse_font_info(objects, v, crypt, budget)?;
                    out.fonts.insert(name, FontSlot::Inline(Box::new(info)));
                }
            }
        }
    }

    if let Some(xobj_val) = dict_lookup(res_dict, b"/XObject") {
        let xobj_dict = resolve_ref_slice(objects, xobj_val);
        for (k, v) in dict_entries(xobj_dict) {
            if let Some(name) = decode_pdf_name(k) {
                if let Some((xobj_num, _)) = parse_indirect_ref(trim_pdf_ws(v)) {
                    out.xobjects.insert(name, xobj_num);
                }
            }
        }
    }
    Ok(())
}

fn classify_encoding_name(name: &[u8], is_type0: bool) -> BaseEncoding {
    match name {
        b"/WinAnsiEncoding" => BaseEncoding::WinAnsi,
        b"/MacRomanEncoding" => BaseEncoding::MacRoman,
        b"/StandardEncoding" => BaseEncoding::Standard,
        b"/Identity-H" | b"/Identity-V" => BaseEncoding::Identity,
        _ => {
            let s = std::str::from_utf8(name).unwrap_or("");
            if s.contains("UCS2") || s.contains("UTF16") {
                BaseEncoding::Utf16Be
            } else if s.starts_with("/GBK")
                || s.starts_with("/GB-")
                || s.starts_with("/GBpc")
                || s.starts_with("/GBKp")
            {
                BaseEncoding::Gb18030
            } else if s.starts_with("/ETen") || s.starts_with("/B5") || s.starts_with("/HKscs") {
                BaseEncoding::Big5
            } else if s.contains("RKSJ") || s.contains("SJIS") {
                BaseEncoding::ShiftJis
            } else if s.starts_with("/KSC") {
                BaseEncoding::EucKr
            } else if is_type0 {
                BaseEncoding::Identity
            } else {
                BaseEncoding::WinAnsi
            }
        }
    }
}

fn parse_f64_slice(slice: &[u8]) -> Option<f64> {
    let v = std::str::from_utf8(trim_pdf_ws(slice))
        .ok()?
        .parse::<f64>()
        .ok()?;
    v.is_finite().then_some(v)
}

fn parse_simple_widths(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    font_dict: &[u8],
) -> Option<(u8, Vec<f64>)> {
    let first_char = dict_lookup(font_dict, b"/FirstChar")
        .and_then(|v| resolve_usize(objects, v))
        .and_then(|n| u8::try_from(n).ok())?;
    let widths_val = dict_lookup(font_dict, b"/Widths")?;
    let resolved = resolve_ref_slice(objects, widths_val);
    let elems = parse_array_elements(resolved);
    if elems.is_empty() || elems.len() > 256 {
        return None;
    }
    let mut widths = Vec::with_capacity(elems.len());
    for elem in elems {
        widths.push(parse_f64_slice(elem).unwrap_or(500.0).clamp(0.0, 2000.0) / 1000.0);
    }
    Some((first_char, widths))
}

type CidWidthsSpec = (Option<f64>, BTreeMap<u16, f64>, Vec<(u16, u16, f64)>);

fn parse_cid_widths(objects: &BTreeMap<u32, PdfObject<'_>>, font_dict: &[u8]) -> CidWidthsSpec {
    let mut default_w = None;
    let mut map = BTreeMap::new();
    let mut ranges = Vec::new();

    let Some(desc_val) = dict_lookup(font_dict, b"/DescendantFonts") else {
        return (default_w, map, ranges);
    };
    let desc_arr = resolve_ref_slice(objects, desc_val);
    let elems = parse_array_elements(desc_arr);
    let Some(&first_desc) = elems.first() else {
        return (default_w, map, ranges);
    };
    let cid_dict = resolve_ref_slice(objects, first_desc);
    if !cid_dict.starts_with(b"<<") {
        return (default_w, map, ranges);
    }

    default_w = Some(
        dict_lookup(cid_dict, b"/DW")
            .and_then(|v| parse_f64_slice(resolve_ref_slice(objects, v)))
            .unwrap_or(1000.0)
            .clamp(0.0, 2000.0)
            / 1000.0,
    );

    if let Some(w_val) = dict_lookup(cid_dict, b"/W") {
        let w_arr = resolve_ref_slice(objects, w_val);
        let tokens = parse_array_elements(w_arr);
        let mut i = 0usize;
        let mut total_entries = 0usize;
        while i + 1 < tokens.len() && total_entries < MAX_CID_WIDTH_ENTRIES {
            let Some(c_first) = parse_nonneg_usize(tokens[i]).and_then(|v| u16::try_from(v).ok())
            else {
                i += 1;
                continue;
            };
            let next_tok = trim_pdf_ws(tokens[i + 1]);
            if next_tok.starts_with(b"[") {
                let w_list = parse_array_elements(next_tok);
                for (off, w_elem) in w_list.iter().enumerate() {
                    if total_entries >= MAX_CID_WIDTH_ENTRIES {
                        break;
                    }
                    if let (Some(cid), Some(w)) = (
                        u16::try_from(usize::from(c_first) + off).ok(),
                        parse_f64_slice(w_elem),
                    ) {
                        map.insert(cid, w.clamp(0.0, 2000.0) / 1000.0);
                        total_entries += 1;
                    }
                }
                i += 2;
            } else if i + 2 < tokens.len() {
                if let (Some(c_last), Some(w)) = (
                    parse_nonneg_usize(next_tok).and_then(|v| u16::try_from(v).ok()),
                    parse_f64_slice(tokens[i + 2]),
                ) {
                    if c_first <= c_last {
                        ranges.push((c_first, c_last, w.clamp(0.0, 2000.0) / 1000.0));
                        total_entries += 1;
                    }
                }
                i += 3;
            } else {
                break;
            }
        }
        ranges.sort_unstable_by_key(|&(lo, _, _)| lo);
    }

    (default_w, map, ranges)
}

fn parse_font_info(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    font_dict: &[u8],
    crypt: Option<&PdfCrypt>,
    budget: &mut DecodeBudget,
) -> Result<FontInfo, &'static str> {
    let mut to_unicode = None;
    if let Some(tu_val) = dict_lookup(font_dict, b"/ToUnicode") {
        if let Some((tu_num, _)) = parse_indirect_ref(trim_pdf_ws(tu_val)) {
            if let Some(tu_obj) = objects.get(&tu_num) {
                if let Some(raw) = tu_obj.stream.as_deref() {
                    match decode_object_stream(objects, tu_obj, raw, crypt, budget) {
                        Ok(cmap_bytes) => {
                            to_unicode = Some(parse_cmap(&cmap_bytes));
                        }
                        Err(reason @ ("decompressed_budget_exceeded" | "stream_over_budget")) => {
                            return Err(reason);
                        }
                        Err(_) => {}
                    }
                }
            }
        }
    }

    let is_type0 = dict_has_name(font_dict, b"/Subtype", b"/Type0");
    let mut base_encoding = if is_type0 {
        BaseEncoding::Identity
    } else {
        BaseEncoding::Default
    };
    let mut differences = BTreeMap::new();

    if let Some(enc_val) = dict_lookup(font_dict, b"/Encoding") {
        let enc_slice = resolve_ref_slice(objects, enc_val);
        if let Some(name) = parse_name_token(enc_slice) {
            base_encoding = classify_encoding_name(name, is_type0);
        } else if enc_slice.starts_with(b"<<") {
            base_encoding =
                match dict_lookup(enc_slice, b"/BaseEncoding").and_then(parse_name_token) {
                    Some(b"/MacRomanEncoding") => BaseEncoding::MacRoman,
                    Some(b"/StandardEncoding") => BaseEncoding::Standard,
                    _ => BaseEncoding::WinAnsi,
                };
            if let Some(diff_val) = dict_lookup(enc_slice, b"/Differences") {
                let diff_slice = resolve_ref_slice(objects, diff_val);
                parse_encoding_differences(diff_slice, &mut differences);
            }
        }
    }

    let simple_widths = if is_type0 {
        None
    } else {
        parse_simple_widths(objects, font_dict)
    };
    let (cid_default_width, cid_widths, cid_width_ranges) = if is_type0 {
        parse_cid_widths(objects, font_dict)
    } else {
        (None, BTreeMap::new(), Vec::new())
    };

    Ok(FontInfo {
        to_unicode,
        base_encoding,
        differences,
        is_type0,
        simple_widths,
        cid_default_width,
        cid_widths,
        cid_width_ranges,
    })
}

fn parse_encoding_differences(slice: &[u8], out: &mut BTreeMap<u8, String>) {
    let mut cur_code = 0u32;
    for elem in parse_array_elements(slice) {
        let trimmed = trim_pdf_ws(elem);
        if let Some(name_raw) = parse_name_token(trimmed) {
            if let Some(glyph_name) = decode_pdf_name(name_raw) {
                if let Ok(code_u8) = u8::try_from(cur_code) {
                    if let Some(mapped) = glyph_name_to_str(&glyph_name) {
                        out.insert(code_u8, mapped);
                    }
                }
                cur_code = cur_code.saturating_add(1);
            }
        } else if let Some(code) = parse_nonneg_usize(trimmed) {
            cur_code = u32::try_from(code).unwrap_or(u32::MAX);
        }
    }
}

enum CmapToken<'a> {
    Hex(Vec<u8>),
    LBracket,
    RBracket,
    Word(&'a str),
}

fn tokenize_cmap(bytes: &[u8]) -> Vec<CmapToken<'_>> {
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let n = bytes.len();

    while i < n {
        let b = bytes[i];
        if is_pdf_ws(b) {
            i += 1;
        } else if b == b'%' {
            while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else if b == b'<' {
            if bytes[i..].starts_with(b"<<") {
                i += 2;
            } else {
                let (hex_bytes, next) = parse_pdf_hex_string(bytes, i);
                tokens.push(CmapToken::Hex(hex_bytes));
                i = next;
            }
        } else if b == b'>' {
            i += 1;
        } else if b == b'[' {
            tokens.push(CmapToken::LBracket);
            i += 1;
        } else if b == b']' {
            tokens.push(CmapToken::RBracket);
            i += 1;
        } else if b == b'(' {
            i = skip_pdf_literal_string(bytes, i);
        } else {
            let start = i;
            while i < n && !is_pdf_delimiter(bytes[i]) {
                i += 1;
            }
            if i == start {
                i += 1;
                continue;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..i]) {
                tokens.push(CmapToken::Word(word));
            }
        }
    }
    tokens
}

fn parse_cmap(bytes: &[u8]) -> ToUnicodeCmap {
    #[derive(Clone, Copy)]
    enum Section {
        None,
        Codespace,
        BfChar,
        BfRange,
    }

    let tokens = tokenize_cmap(bytes);
    let mut cmap = ToUnicodeCmap::default();
    let mut section = Section::None;
    let mut i = 0usize;
    let mut total_inserted = 0usize;

    while i < tokens.len() {
        if let CmapToken::Word(w) = tokens[i] {
            match w {
                "begincodespacerange" => {
                    section = Section::Codespace;
                    i += 1;
                    continue;
                }
                "endcodespacerange" | "endbfchar" | "endbfrange" => {
                    section = Section::None;
                    i += 1;
                    continue;
                }
                "beginbfchar" => {
                    section = Section::BfChar;
                    i += 1;
                    continue;
                }
                "beginbfrange" => {
                    section = Section::BfRange;
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }

        match section {
            Section::None => i += 1,
            Section::Codespace => {
                if let (Some(CmapToken::Hex(lo)), Some(CmapToken::Hex(hi))) =
                    (tokens.get(i), tokens.get(i + 1))
                {
                    if lo.len() == 1 && hi.len() == 1 {
                        cmap.cs_1.push((lo[0], hi[0]));
                    } else if lo.len() == 2 && hi.len() == 2 {
                        cmap.cs_2.push((
                            u16::from_be_bytes([lo[0], lo[1]]),
                            u16::from_be_bytes([hi[0], hi[1]]),
                        ));
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Section::BfChar => {
                if let (Some(CmapToken::Hex(src)), Some(CmapToken::Hex(dst))) =
                    (tokens.get(i), tokens.get(i + 1))
                {
                    if total_inserted < MAX_CMAP_MAPPINGS {
                        let units = parse_utf16be_units(dst);
                        let mapped = String::from_utf16_lossy(&units);
                        if src.len() == 1 {
                            cmap.map_1.insert(src[0], mapped);
                            total_inserted += 1;
                        } else if src.len() == 2 {
                            cmap.map_2
                                .insert(u16::from_be_bytes([src[0], src[1]]), mapped);
                            total_inserted += 1;
                        }
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            Section::BfRange => {
                if let (Some(CmapToken::Hex(lo)), Some(CmapToken::Hex(hi))) =
                    (tokens.get(i), tokens.get(i + 1))
                {
                    match tokens.get(i + 2) {
                        Some(CmapToken::Hex(dst)) => {
                            let units = parse_utf16be_units(dst);
                            if lo.len() == 1 && hi.len() == 1 && lo[0] <= hi[0] {
                                cmap.ranges_1.push((lo[0], hi[0], units));
                            } else if lo.len() == 2 && hi.len() == 2 {
                                let s = u16::from_be_bytes([lo[0], lo[1]]);
                                let e = u16::from_be_bytes([hi[0], hi[1]]);
                                if s <= e {
                                    cmap.ranges_2.push((s, e, units));
                                }
                            }
                            i += 3;
                        }
                        Some(CmapToken::LBracket) => {
                            let mut j = i + 3;
                            let mut offset = 0u32;
                            while j < tokens.len() {
                                match &tokens[j] {
                                    CmapToken::RBracket => {
                                        j += 1;
                                        break;
                                    }
                                    CmapToken::Hex(dst) => {
                                        if total_inserted < MAX_CMAP_MAPPINGS {
                                            let mapped =
                                                String::from_utf16_lossy(&parse_utf16be_units(dst));
                                            if lo.len() == 1 && hi.len() == 1 {
                                                let code = u32::from(lo[0]) + offset;
                                                if code <= u32::from(hi[0]) {
                                                    if let Ok(c8) = u8::try_from(code) {
                                                        cmap.map_1.insert(c8, mapped);
                                                        total_inserted += 1;
                                                    }
                                                }
                                            } else if lo.len() == 2 && hi.len() == 2 {
                                                let start =
                                                    u32::from(u16::from_be_bytes([lo[0], lo[1]]));
                                                let end =
                                                    u32::from(u16::from_be_bytes([hi[0], hi[1]]));
                                                let code = start + offset;
                                                if code <= end {
                                                    if let Ok(c16) = u16::try_from(code) {
                                                        cmap.map_2.insert(c16, mapped);
                                                        total_inserted += 1;
                                                    }
                                                }
                                            }
                                        }
                                        offset = offset.saturating_add(1);
                                        j += 1;
                                    }
                                    _ => j += 1,
                                }
                            }
                            i = j;
                        }
                        _ => i += 1,
                    }
                } else {
                    i += 1;
                }
            }
        }
    }

    cmap.ranges_1.sort_unstable_by_key(|&(lo, _, _)| lo);
    cmap.ranges_2.sort_unstable_by_key(|&(lo, _, _)| lo);
    cmap
}

impl FontInfo {
    fn cid_width(&self, cid: u16) -> Option<f64> {
        if let Some(&w) = self.cid_widths.get(&cid) {
            return Some(w);
        }
        let pos = self
            .cid_width_ranges
            .partition_point(|&(lo, _, _)| lo <= cid);
        if pos > 0 {
            let (lo, hi, w) = self.cid_width_ranges[pos - 1];
            if lo <= cid && cid <= hi {
                return Some(w);
            }
        }
        self.cid_default_width
    }

    fn measure_raw_em(&self, raw: &[u8], decoded: &str) -> (f64, bool) {
        if self.is_type0
            && (self.cid_default_width.is_some()
                || !self.cid_widths.is_empty()
                || !self.cid_width_ranges.is_empty())
        {
            let use_1byte = self
                .to_unicode
                .as_ref()
                .is_some_and(|cm| cm.has_1byte() && !cm.has_2byte());
            let mut sum = 0.0;
            if use_1byte {
                for &b in raw {
                    sum += self.cid_width(u16::from(b)).unwrap_or(1.0);
                }
            } else {
                for chunk in raw.as_chunks::<2>().0 {
                    let cid = u16::from_be_bytes(*chunk);
                    sum += self.cid_width(cid).unwrap_or(1.0);
                }
            }
            return (sum, true);
        }

        if let Some((first_char, ref widths)) = self.simple_widths {
            let mut sum = 0.0;
            for &b in raw {
                if b >= first_char {
                    let idx = usize::from(b - first_char);
                    if let Some(&w) = widths.get(idx) {
                        sum += w;
                        continue;
                    }
                }
                sum += approx_char_em(char::from(b));
            }
            return (sum, true);
        }

        let sum = decoded.chars().map(approx_char_em).sum();
        (sum, false)
    }

    fn decode_single_byte(&self, b: u8) -> String {
        if let Some(mapped) = self.differences.get(&b) {
            return mapped.clone();
        }
        let ch = match self.base_encoding {
            BaseEncoding::MacRoman => macroman_char(b),
            BaseEncoding::Standard => standard_encoding_char(b),
            BaseEncoding::Default
            | BaseEncoding::WinAnsi
            | BaseEncoding::Identity
            | BaseEncoding::Utf16Be
            | BaseEncoding::Gb18030
            | BaseEncoding::Big5
            | BaseEncoding::ShiftJis
            | BaseEncoding::EucKr => win1252_char(b),
        };
        ch.to_string()
    }

    fn decode_bytes(&self, raw: &[u8]) -> (String, usize) {
        if let Some(cmap) = &self.to_unicode {
            return cmap.decode(raw, Some(self));
        }
        if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
            let units: Vec<u16> = raw[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            return (String::from_utf16_lossy(&units), 0);
        }
        match self.base_encoding {
            BaseEncoding::Utf16Be => {
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                return (String::from_utf16_lossy(&units), 0);
            }
            BaseEncoding::Gb18030 => {
                let (s, _, _) = encoding_rs::GB18030.decode(raw);
                return (s.into_owned(), 0);
            }
            BaseEncoding::Big5 => {
                let (s, _, _) = encoding_rs::BIG5.decode(raw);
                return (s.into_owned(), 0);
            }
            BaseEncoding::ShiftJis => {
                let (s, _, _) = encoding_rs::SHIFT_JIS.decode(raw);
                return (s.into_owned(), 0);
            }
            BaseEncoding::EucKr => {
                let (s, _, _) = encoding_rs::EUC_KR.decode(raw);
                return (s.into_owned(), 0);
            }
            BaseEncoding::Identity => {
                // Never decode unmapped CID/Identity-H glyph IDs as Win-1252 mojibake
                let count = if raw.is_empty() {
                    0
                } else {
                    (raw.len() / 2).max(1)
                };
                return (String::new(), count);
            }
            BaseEncoding::Default
            | BaseEncoding::WinAnsi
            | BaseEncoding::MacRoman
            | BaseEncoding::Standard => {}
        }
        if raw.is_ascii() && self.differences.is_empty() {
            return (std::str::from_utf8(raw).unwrap_or("").to_string(), 0);
        }
        if self.base_encoding == BaseEncoding::Default && self.differences.is_empty() {
            if let Ok(utf8) = std::str::from_utf8(raw) {
                return (utf8.to_string(), 0);
            }
        }
        let mut out = String::with_capacity(raw.len());
        for &b in raw {
            out.push_str(&self.decode_single_byte(b));
        }
        (out, 0)
    }
}

fn decode_text_with_font(raw: &[u8], font: Option<&FontInfo>) -> (String, usize) {
    if let Some(info) = font {
        return info.decode_bytes(raw);
    }
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return (String::from_utf16_lossy(&units), 0);
    }
    if let Ok(utf8) = std::str::from_utf8(raw) {
        return (utf8.to_string(), 0);
    }
    (raw.iter().map(|&b| win1252_char(b)).collect(), 0)
}

fn win1252_char(b: u8) -> char {
    const TABLE_80_9F: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}',
        '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    if (0x80..=0x9F).contains(&b) {
        TABLE_80_9F[usize::from(b - 0x80)]
    } else {
        char::from(b)
    }
}

fn macroman_char(b: u8) -> char {
    const TABLE_80_FF: [char; 128] = [
        'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è', 'ê', 'ë',
        'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü', '†', '°', '¢', '£',
        '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø', '∞', '±', '≤', '≥', '¥', 'µ',
        '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø', '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«',
        '»', '…', '\u{00A0}', 'À', 'Ã', 'Õ', 'Œ', 'œ', '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ',
        'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ', '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í',
        'Î', 'Ï', 'Ì', 'Ó', 'Ô', '\u{F8FF}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚',
        '¸', '˝', '˛', 'ˇ',
    ];
    if b < 0x80 {
        char::from(b)
    } else {
        TABLE_80_FF[usize::from(b - 0x80)]
    }
}

fn standard_encoding_char(b: u8) -> char {
    match b {
        0x27 => '’',
        0x60 => '‘',
        0xA1 => '¡',
        0xA2 => '¢',
        0xA3 => '£',
        0xA4 => '⁄',
        0xA5 => '¥',
        0xA6 => 'ƒ',
        0xA7 => '§',
        0xA8 => '¤',
        0xA9 => '\'',
        0xAA => '“',
        0xAB => '«',
        0xAC => '‹',
        0xAD => '›',
        0xAE => 'ﬁ',
        0xAF => 'ﬂ',
        0xB1 => '–',
        0xB2 => '†',
        0xB3 => '‡',
        0xB4 => '·',
        0xB6 => '¶',
        0xB7 => '•',
        0xB8 => '‚',
        0xB9 => '„',
        0xBA => '”',
        0xBB => '»',
        0xBC => '…',
        0xBD => '‰',
        0xBF => '¿',
        0xD0 => '—',
        0xE1 => 'Æ',
        0xE3 => 'ª',
        0xE8 => 'Ł',
        0xE9 => 'Ø',
        0xEA => 'Œ',
        0xEB => 'º',
        0xF1 => 'æ',
        0xF5 => 'ı',
        0xF8 => 'ł',
        0xF9 => 'ø',
        0xFA => 'œ',
        0xFB => 'ß',
        _ => win1252_char(b),
    }
}

fn glyph_name_to_str(name: &str) -> Option<String> {
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() {
        return Some(name.to_string());
    }
    let static_hit = match name {
        "space" | "nonbreakingspace" | "nbspace" => Some(" "),
        "exclam" => Some("!"),
        "quotedbl" => Some("\""),
        "numbersign" => Some("#"),
        "dollar" => Some("$"),
        "percent" => Some("%"),
        "ampersand" => Some("&"),
        "quotesingle" => Some("'"),
        "parenleft" => Some("("),
        "parenright" => Some(")"),
        "asterisk" => Some("*"),
        "plus" => Some("+"),
        "comma" => Some(","),
        "hyphen" | "minus" => Some("-"),
        "period" => Some("."),
        "slash" => Some("/"),
        "zero" => Some("0"),
        "one" => Some("1"),
        "two" => Some("2"),
        "three" => Some("3"),
        "four" => Some("4"),
        "five" => Some("5"),
        "six" => Some("6"),
        "seven" => Some("7"),
        "eight" => Some("8"),
        "nine" => Some("9"),
        "colon" => Some(":"),
        "semicolon" => Some(";"),
        "less" => Some("<"),
        "equal" => Some("="),
        "greater" => Some(">"),
        "question" => Some("?"),
        "at" => Some("@"),
        "bracketleft" => Some("["),
        "backslash" => Some("\\"),
        "bracketright" => Some("]"),
        "asciicircum" => Some("^"),
        "underscore" => Some("_"),
        "grave" => Some("`"),
        "braceleft" => Some("{"),
        "bar" => Some("|"),
        "braceright" => Some("}"),
        "asciitilde" => Some("~"),
        "Euro" | "euro" => Some("€"),
        "sterling" => Some("£"),
        "liraTurkish" | "turkishlira" => Some("₺"),
        "yen" => Some("¥"),
        "cent" => Some("¢"),
        "currency" => Some("¤"),
        "endash" => Some("–"),
        "emdash" => Some("—"),
        "bullet" => Some("•"),
        "quoteleft" => Some("‘"),
        "quoteright" => Some("’"),
        "quotedblleft" => Some("“"),
        "quotedblright" => Some("”"),
        "quotesinglbase" => Some("‚"),
        "quotedblbase" => Some("„"),
        "guilsinglleft" => Some("‹"),
        "guilsinglright" => Some("›"),
        "guillemotleft" => Some("«"),
        "guillemotright" => Some("»"),
        "ellipsis" => Some("…"),
        "trademark" => Some("™"),
        "copyright" => Some("©"),
        "registered" => Some("®"),
        "degree" => Some("°"),
        "plusminus" => Some("±"),
        "multiply" => Some("×"),
        "divide" => Some("÷"),
        "section" => Some("§"),
        "paragraph" => Some("¶"),
        "dagger" => Some("†"),
        "daggerdbl" => Some("‡"),
        "perthousand" => Some("‰"),
        "periodcentered" => Some("·"),
        "fi" => Some("fi"),
        "fl" => Some("fl"),
        "ff" => Some("ff"),
        "ffi" => Some("ffi"),
        "ffl" => Some("ffl"),
        "germandbls" => Some("ß"),
        "Agrave" => Some("À"),
        "Aacute" => Some("Á"),
        "Acircumflex" => Some("Â"),
        "Atilde" => Some("Ã"),
        "Adieresis" => Some("Ä"),
        "Aring" => Some("Å"),
        "AE" => Some("Æ"),
        "Ccedilla" => Some("Ç"),
        "Egrave" => Some("È"),
        "Eacute" => Some("É"),
        "Ecircumflex" => Some("Ê"),
        "Edieresis" => Some("Ë"),
        "Igrave" => Some("Ì"),
        "Iacute" => Some("Í"),
        "Icircumflex" => Some("Î"),
        "Idieresis" => Some("Ï"),
        "Ntilde" => Some("Ñ"),
        "Ograve" => Some("Ò"),
        "Oacute" => Some("Ó"),
        "Ocircumflex" => Some("Ô"),
        "Otilde" => Some("Õ"),
        "Odieresis" => Some("Ö"),
        "Oslash" => Some("Ø"),
        "Ugrave" => Some("Ù"),
        "Uacute" => Some("Ú"),
        "Ucircumflex" => Some("Û"),
        "Udieresis" => Some("Ü"),
        "agrave" => Some("à"),
        "aacute" => Some("á"),
        "acircumflex" => Some("â"),
        "atilde" => Some("ã"),
        "adieresis" => Some("ä"),
        "aring" => Some("å"),
        "ae" => Some("æ"),
        "ccedilla" => Some("ç"),
        "egrave" => Some("è"),
        "eacute" => Some("é"),
        "ecircumflex" => Some("ê"),
        "edieresis" => Some("ë"),
        "igrave" => Some("ì"),
        "iacute" => Some("í"),
        "icircumflex" => Some("î"),
        "idieresis" => Some("ï"),
        "ntilde" => Some("ñ"),
        "ograve" => Some("ò"),
        "oacute" => Some("ó"),
        "ocircumflex" => Some("ô"),
        "otilde" => Some("õ"),
        "odieresis" => Some("ö"),
        "oslash" => Some("ø"),
        "ugrave" => Some("ù"),
        "uacute" => Some("ú"),
        "ucircumflex" => Some("û"),
        "udieresis" => Some("ü"),
        "ydieresis" => Some("ÿ"),
        _ => None,
    };
    if let Some(s) = static_hit {
        return Some(s.to_string());
    }
    // Strip OpenType variant suffix (e.g. `zero.tnum`, `dollar.osf`, `A.sc`) per AGL spec
    if let Some((base, _)) = name.split_once('.') {
        if !base.is_empty() && base != name {
            if let Some(s) = glyph_name_to_str(base) {
                return Some(s);
            }
        }
    }
    if let Some(hex) = name.strip_prefix("uni") {
        if hex.len() >= 4
            && hex.len().is_multiple_of(4)
            && hex.len() <= 32
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let mut units = Vec::with_capacity(hex.len() / 4);
            let mut ok = true;
            for i in (0..hex.len()).step_by(4) {
                if let Ok(u) = u16::from_str_radix(&hex[i..i + 4], 16) {
                    units.push(u);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && !units.is_empty() {
                return Some(String::from_utf16_lossy(&units));
            }
        }
    }
    if let Some(hex) = name.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) {
            if let Ok(cp) = u32::from_str_radix(hex, 16) {
                if let Some(ch) = char::from_u32(cp) {
                    return Some(ch.to_string());
                }
            }
        }
    }
    None
}

// --- PDF Content Stream Tokenizer & Layout Execution ---

#[derive(Debug)]
enum Token {
    Str(Vec<u8>),
    Name(String),
    Array(Vec<ArrayItem>),
    Num(f64),
    Op(String),
}

#[derive(Debug)]
enum ArrayItem {
    Str(Vec<u8>),
    Num(f64),
}

#[derive(Clone, Debug)]
struct GraphicsState {
    ctm: [f64; 6],
    font_name: Option<String>,
    font_size: f64,
    leading: f64,
    horiz_scale: f64,
    char_space: f64,
    word_space: f64,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: IDENTITY_MAT,
            font_name: None,
            font_size: 0.0,
            leading: 0.0,
            horiz_scale: 100.0,
            char_space: 0.0,
            word_space: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
struct PositionedSpan {
    x: f64,
    y: f64,
    end_x: f64,
    font_size: f64,
    used_real_widths: bool,
    seq: usize,
    text: String,
}

struct PageExtractResult {
    flat_lines: Vec<String>,
    layout_lines: Vec<String>,
    has_image_xobjects: bool,
    unmapped_glyph_runs: usize,
    skipped_bad_xobjects: usize,
}

struct ExecContext<'a, 'b> {
    objects: &'a BTreeMap<u32, PdfObject<'b>>,
    crypt: Option<&'a PdfCrypt>,
    font_cache: &'a mut BTreeMap<u32, FontInfo>,
    xobj_cache: &'a mut BTreeMap<u32, Vec<u8>>,
    budget: &'a mut DecodeBudget,
    page_rotate: i32,
    active_xobjects: Vec<u32>,
    xobject_invocations: usize,
    positioned_spans: Vec<PositionedSpan>,
    unpositioned_lines: Vec<String>,
    unpositioned_buf: String,
    has_image_xobjects: bool,
    unmapped_glyph_runs: usize,
    skipped_bad_xobjects: usize,
    next_seq: usize,
}

#[allow(clippy::too_many_arguments)]
fn extract_page_lines(
    objects: &BTreeMap<u32, PdfObject<'_>>,
    stream: &[u8],
    page_res: &PageResources,
    page_rotate: i32,
    crypt: Option<&PdfCrypt>,
    font_cache: &mut BTreeMap<u32, FontInfo>,
    xobj_cache: &mut BTreeMap<u32, Vec<u8>>,
    budget: &mut DecodeBudget,
) -> Result<PageExtractResult, &'static str> {
    if stream.is_empty() {
        return Ok(PageExtractResult {
            flat_lines: Vec::new(),
            layout_lines: Vec::new(),
            has_image_xobjects: false,
            unmapped_glyph_runs: 0,
            skipped_bad_xobjects: 0,
        });
    }
    let mut ctx = ExecContext {
        objects,
        crypt,
        font_cache,
        xobj_cache,
        budget,
        page_rotate,
        active_xobjects: Vec::new(),
        xobject_invocations: 0,
        positioned_spans: Vec::new(),
        unpositioned_lines: Vec::new(),
        unpositioned_buf: String::new(),
        has_image_xobjects: false,
        unmapped_glyph_runs: 0,
        skipped_bad_xobjects: 0,
        next_seq: 0,
    };
    execute_content_stream(stream, page_res, GraphicsState::default(), 0, &mut ctx)?;

    let (mut flat_lines, mut layout_lines) = cluster_positioned_spans(ctx.positioned_spans);
    flat_lines.extend(ctx.unpositioned_lines.iter().cloned());
    layout_lines.extend(ctx.unpositioned_lines);
    Ok(PageExtractResult {
        flat_lines,
        layout_lines,
        has_image_xobjects: ctx.has_image_xobjects,
        unmapped_glyph_runs: ctx.unmapped_glyph_runs,
        skipped_bad_xobjects: ctx.skipped_bad_xobjects,
    })
}

fn execute_content_stream(
    stream: &[u8],
    res: &PageResources,
    mut gs: GraphicsState,
    depth: usize,
    ctx: &mut ExecContext<'_, '_>,
) -> Result<(), &'static str> {
    let tokens = tokenize_content_stream(stream);
    let mut gs_stack: Vec<GraphicsState> = Vec::new();
    let mut operands: Vec<Token> = Vec::new();
    let mut in_text = false;
    let mut tm = IDENTITY_MAT;
    let mut tlm = IDENTITY_MAT;
    let mut has_bt_pos = false;

    for tok in tokens {
        match tok {
            Token::Op(op) => {
                match op.as_str() {
                    "BI_SKIP" => {
                        ctx.has_image_xobjects = true;
                    }
                    "q" => {
                        if gs_stack.len() < MAX_GS_DEPTH {
                            gs_stack.push(gs.clone());
                        }
                    }
                    "Q" => {
                        if let Some(prev) = gs_stack.pop() {
                            gs = prev;
                        }
                    }
                    "cm" => {
                        if operands.len() >= 6 {
                            let base = operands.len() - 6;
                            if let (
                                Token::Num(a),
                                Token::Num(b),
                                Token::Num(c),
                                Token::Num(d),
                                Token::Num(e),
                                Token::Num(f),
                            ) = (
                                &operands[base],
                                &operands[base + 1],
                                &operands[base + 2],
                                &operands[base + 3],
                                &operands[base + 4],
                                &operands[base + 5],
                            ) {
                                gs.ctm = mat_mul([*a, *b, *c, *d, *e, *f], gs.ctm);
                            }
                        }
                    }
                    "Tf" => {
                        if operands.len() >= 2 {
                            let base = operands.len() - 2;
                            if let (Token::Name(name), Token::Num(size)) =
                                (&operands[base], &operands[base + 1])
                            {
                                gs.font_name = Some(name.clone());
                                gs.font_size = *size;
                            }
                        }
                    }
                    "TL" => {
                        if let Some(Token::Num(leading)) = operands.last() {
                            gs.leading = *leading;
                        }
                    }
                    "Tc" => {
                        if let Some(Token::Num(cs)) = operands.last() {
                            gs.char_space = *cs;
                        }
                    }
                    "Tw" => {
                        if let Some(Token::Num(ws)) = operands.last() {
                            gs.word_space = *ws;
                        }
                    }
                    "Tz" => {
                        if let Some(Token::Num(scale)) = operands.last() {
                            gs.horiz_scale = *scale;
                        }
                    }
                    "BT" => {
                        flush_unpositioned(ctx);
                        in_text = true;
                        tm = IDENTITY_MAT;
                        tlm = IDENTITY_MAT;
                        has_bt_pos = false;
                    }
                    "ET" => {
                        flush_unpositioned(ctx);
                        in_text = false;
                    }
                    "Td" if in_text => {
                        if operands.len() >= 2 {
                            let base = operands.len() - 2;
                            if let (Token::Num(tx), Token::Num(ty)) =
                                (&operands[base], &operands[base + 1])
                            {
                                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, *tx, *ty], tlm);
                                tm = tlm;
                                has_bt_pos = true;
                            }
                        }
                    }
                    "TD" if in_text => {
                        if operands.len() >= 2 {
                            let base = operands.len() - 2;
                            if let (Token::Num(tx), Token::Num(ty)) =
                                (&operands[base], &operands[base + 1])
                            {
                                gs.leading = -*ty;
                                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, *tx, *ty], tlm);
                                tm = tlm;
                                has_bt_pos = true;
                            }
                        }
                    }
                    "Tm" if in_text => {
                        if operands.len() >= 6 {
                            let base = operands.len() - 6;
                            if let (
                                Token::Num(a),
                                Token::Num(b),
                                Token::Num(c),
                                Token::Num(d),
                                Token::Num(e),
                                Token::Num(f),
                            ) = (
                                &operands[base],
                                &operands[base + 1],
                                &operands[base + 2],
                                &operands[base + 3],
                                &operands[base + 4],
                                &operands[base + 5],
                            ) {
                                tlm = [*a, *b, *c, *d, *e, *f];
                                tm = tlm;
                                has_bt_pos = true;
                            }
                        }
                    }
                    "T*" if in_text => {
                        advance_next_line(&gs, has_bt_pos, &mut tlm, &mut tm, ctx);
                    }
                    "Tj" if in_text => {
                        if let Some(Token::Str(raw)) = operands.last() {
                            let font = res.resolve_font(gs.font_name.as_deref(), ctx.font_cache);
                            let (text, unmapped) = decode_text_with_font(raw, font);
                            ctx.unmapped_glyph_runs =
                                ctx.unmapped_glyph_runs.saturating_add(unmapped);
                            let (raw_em, real_w) = measure_text_em(raw, &text, font);
                            record_text_run(
                                &text, raw_em, 0.0, real_w, &gs, has_bt_pos, &mut tm, ctx,
                            );
                        }
                    }
                    "'" if in_text => {
                        advance_next_line(&gs, has_bt_pos, &mut tlm, &mut tm, ctx);
                        if let Some(Token::Str(raw)) = operands.last() {
                            let font = res.resolve_font(gs.font_name.as_deref(), ctx.font_cache);
                            let (text, unmapped) = decode_text_with_font(raw, font);
                            ctx.unmapped_glyph_runs =
                                ctx.unmapped_glyph_runs.saturating_add(unmapped);
                            let (raw_em, real_w) = measure_text_em(raw, &text, font);
                            record_text_run(
                                &text, raw_em, 0.0, real_w, &gs, has_bt_pos, &mut tm, ctx,
                            );
                        }
                    }
                    "\"" if in_text => {
                        if operands.len() >= 3 {
                            let base = operands.len() - 3;
                            if let (Token::Num(aw), Token::Num(ac), Token::Str(raw)) =
                                (&operands[base], &operands[base + 1], &operands[base + 2])
                            {
                                gs.word_space = *aw;
                                gs.char_space = *ac;
                                advance_next_line(&gs, has_bt_pos, &mut tlm, &mut tm, ctx);
                                let font =
                                    res.resolve_font(gs.font_name.as_deref(), ctx.font_cache);
                                let (text, unmapped) = decode_text_with_font(raw, font);
                                ctx.unmapped_glyph_runs =
                                    ctx.unmapped_glyph_runs.saturating_add(unmapped);
                                let (raw_em, real_w) = measure_text_em(raw, &text, font);
                                record_text_run(
                                    &text, raw_em, 0.0, real_w, &gs, has_bt_pos, &mut tm, ctx,
                                );
                            }
                        }
                    }
                    "TJ" if in_text => {
                        if let Some(Token::Array(items)) = operands.last() {
                            let mut seg_buf = String::new();
                            let mut seg_raw_em = 0.0;
                            let mut seg_kern_em = 0.0;
                            let mut seg_real_w = false;
                            let mut pending_offset: Option<f64> = None;

                            for item in items {
                                match item {
                                    ArrayItem::Str(raw) => {
                                        let (piece, unmapped, piece_em, real_w) = {
                                            let font = res.resolve_font(
                                                gs.font_name.as_deref(),
                                                ctx.font_cache,
                                            );
                                            let (piece, unmapped) =
                                                decode_text_with_font(raw, font);
                                            let (piece_em, real_w) =
                                                measure_text_em(raw, &piece, font);
                                            (piece, unmapped, piece_em, real_w)
                                        };
                                        ctx.unmapped_glyph_runs =
                                            ctx.unmapped_glyph_runs.saturating_add(unmapped);
                                        seg_real_w |= real_w;
                                        if let Some(off) = pending_offset.take() {
                                            let both_cjk = seg_buf
                                                .chars()
                                                .next_back()
                                                .is_some_and(is_cjk_ideograph)
                                                && piece
                                                    .chars()
                                                    .next()
                                                    .is_some_and(is_cjk_ideograph);
                                            let space_thresh =
                                                if both_cjk { -600.0 } else { -180.0 };
                                            if off < space_thresh
                                                && !seg_buf.is_empty()
                                                && !seg_buf.ends_with(' ')
                                                && !piece.starts_with(' ')
                                            {
                                                seg_buf.push(' ');
                                            }
                                        }
                                        seg_raw_em += piece_em;
                                        seg_buf.push_str(&piece);
                                    }
                                    ArrayItem::Num(offset) => {
                                        if has_bt_pos && (*offset <= -1000.0 || *offset > 200.0) {
                                            if !seg_buf.is_empty() {
                                                record_text_run(
                                                    &seg_buf,
                                                    seg_raw_em,
                                                    seg_kern_em,
                                                    seg_real_w,
                                                    &gs,
                                                    has_bt_pos,
                                                    &mut tm,
                                                    ctx,
                                                );
                                                seg_buf.clear();
                                                seg_raw_em = 0.0;
                                                seg_kern_em = 0.0;
                                            } else if seg_kern_em.abs() > 1e-6 {
                                                advance_tm_horizontal(seg_kern_em, &gs, &mut tm);
                                                seg_kern_em = 0.0;
                                            }
                                            advance_tm_horizontal(-*offset / 1000.0, &gs, &mut tm);
                                            pending_offset = None;
                                        } else {
                                            seg_kern_em += -*offset / 1000.0;
                                            if *offset < -180.0 {
                                                pending_offset = Some(
                                                    pending_offset
                                                        .map_or(*offset, |p| p.min(*offset)),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            if !seg_buf.is_empty() {
                                record_text_run(
                                    &seg_buf,
                                    seg_raw_em,
                                    seg_kern_em,
                                    seg_real_w,
                                    &gs,
                                    has_bt_pos,
                                    &mut tm,
                                    ctx,
                                );
                            } else if seg_kern_em.abs() > 1e-6 && has_bt_pos {
                                advance_tm_horizontal(seg_kern_em, &gs, &mut tm);
                            }
                        }
                    }
                    "Do" => {
                        if let Some(Token::Name(xobj_name)) = operands.last() {
                            if let Some(&xobj_num) = res.xobjects.get(xobj_name) {
                                flush_unpositioned(ctx);
                                invoke_form_xobject(xobj_num, res, &gs, depth, ctx)?;
                            }
                        }
                    }
                    _ => {}
                }
                operands.clear();
            }
            other => {
                if operands.len() < 16 {
                    operands.push(other);
                }
            }
        }
    }

    flush_unpositioned(ctx);
    Ok(())
}

fn invoke_form_xobject(
    xobj_num: u32,
    parent_res: &PageResources,
    gs: &GraphicsState,
    depth: usize,
    ctx: &mut ExecContext<'_, '_>,
) -> Result<(), &'static str> {
    if depth >= MAX_XOBJECT_DEPTH
        || ctx.xobject_invocations >= MAX_XOBJECT_INVOCATIONS
        || ctx.active_xobjects.contains(&xobj_num)
    {
        return Ok(());
    }
    let Some(xobj) = ctx.objects.get(&xobj_num) else {
        return Ok(());
    };
    if dict_has_name(&xobj.dict, b"/Subtype", b"/Image") {
        ctx.has_image_xobjects = true;
        return Ok(());
    }
    if !dict_has_name(&xobj.dict, b"/Subtype", b"/Form") {
        return Ok(());
    }
    let Some(raw) = xobj.stream.as_deref() else {
        return Ok(());
    };

    ctx.xobject_invocations += 1;
    let decoded = if let Some(cached) = ctx.xobj_cache.get(&xobj_num) {
        cached.clone()
    } else {
        match decode_object_stream(ctx.objects, xobj, raw, ctx.crypt, ctx.budget) {
            Ok(buf) => {
                ctx.xobj_cache.insert(xobj_num, buf.clone());
                buf
            }
            Err(reason @ ("decompressed_budget_exceeded" | "stream_over_budget")) => {
                return Err(reason);
            }
            Err(_) => {
                // Non-budget error in a decorative Form XObject (logo/seal) must not abort the page
                ctx.skipped_bad_xobjects = ctx.skipped_bad_xobjects.saturating_add(1);
                return Ok(());
            }
        }
    };
    if decoded.is_empty() {
        return Ok(());
    }

    let form_matrix = dict_lookup(&xobj.dict, b"/Matrix")
        .map(|m| parse_matrix(ctx.objects, m))
        .unwrap_or(IDENTITY_MAT);
    let mut child_gs = gs.clone();
    child_gs.ctm = mat_mul(form_matrix, gs.ctm);

    let mut owned_res = None;
    if let Some(res_val) = dict_lookup(&xobj.dict, b"/Resources") {
        let mut child_res = PageResources {
            fonts: parent_res.fonts.clone(),
            xobjects: parent_res.xobjects.clone(),
        };
        load_resources_from_slice(
            ctx.objects,
            res_val,
            ctx.crypt,
            ctx.font_cache,
            ctx.budget,
            &mut child_res,
        )?;
        owned_res = Some(child_res);
    }
    let active_res = owned_res.as_ref().unwrap_or(parent_res);

    ctx.active_xobjects.push(xobj_num);
    let res_exec = execute_content_stream(&decoded, active_res, child_gs, depth + 1, ctx);
    ctx.active_xobjects.pop();
    res_exec
}

fn parse_matrix(objects: &BTreeMap<u32, PdfObject<'_>>, slice: &[u8]) -> [f64; 6] {
    let resolved = resolve_ref_slice(objects, slice);
    let elems = parse_array_elements(resolved);
    if elems.len() != 6 {
        return IDENTITY_MAT;
    }
    let mut m = IDENTITY_MAT;
    for (idx, elem) in elems.iter().enumerate() {
        let Ok(v) = std::str::from_utf8(trim_pdf_ws(elem))
            .unwrap_or("")
            .parse::<f64>()
        else {
            return IDENTITY_MAT;
        };
        if !v.is_finite() {
            return IDENTITY_MAT;
        }
        m[idx] = v;
    }
    m
}

fn mat_mul(m1: [f64; 6], m2: [f64; 6]) -> [f64; 6] {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn page_rotate_matrix(rotate: i32) -> [f64; 6] {
    match rotate {
        90 => [0.0, -1.0, 1.0, 0.0, 0.0, 0.0],
        180 => [-1.0, 0.0, 0.0, -1.0, 0.0, 0.0],
        270 => [0.0, 1.0, -1.0, 0.0, 0.0, 0.0],
        _ => IDENTITY_MAT,
    }
}

fn default_line_step(font_size: f64) -> f64 {
    let abs = font_size.abs();
    if abs > 1e-6 {
        abs * 1.2
    } else {
        12.0
    }
}

fn advance_next_line(
    gs: &GraphicsState,
    has_bt_pos: bool,
    tlm: &mut [f64; 6],
    tm: &mut [f64; 6],
    ctx: &mut ExecContext<'_, '_>,
) {
    if gs.leading.abs() > 1e-6 {
        *tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], *tlm);
        *tm = *tlm;
    } else if has_bt_pos {
        let step = default_line_step(gs.font_size);
        *tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -step], *tlm);
        *tm = *tlm;
    } else {
        flush_unpositioned(ctx);
    }
}

fn flush_unpositioned(ctx: &mut ExecContext<'_, '_>) {
    let trimmed = ctx.unpositioned_buf.trim();
    if !trimmed.is_empty() {
        ctx.unpositioned_lines.push(trimmed.to_string());
    }
    ctx.unpositioned_buf.clear();
}

fn is_cjk_ideograph(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}

fn approx_char_em(c: char) -> f64 {
    match c {
        ' ' => 0.28,
        'i' | 'l' | 'I' | 'j' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.28,
        'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '/' | '\\' => 0.34,
        'm' | 'w' => 0.78,
        'M' | 'W' | '@' | '%' => 0.90,
        'J' => 0.36,
        'C' | 'D' | 'G' | 'H' | 'N' | 'O' | 'Q' | 'R' | 'U' => 0.74,
        '¥' => 0.65,
        '￥' => 1.0,
        c if c.is_ascii_uppercase() => 0.67,
        c if c.is_ascii_digit() => 0.56,
        c if u32::from(c) >= 0x2E80 => 1.0,
        _ => 0.54,
    }
}

fn measure_text_em(raw: &[u8], decoded: &str, font: Option<&FontInfo>) -> (f64, bool) {
    if let Some(info) = font {
        return info.measure_raw_em(raw, decoded);
    }
    (decoded.chars().map(approx_char_em).sum(), false)
}

fn advance_tm_horizontal(delta_em: f64, gs: &GraphicsState, tm: &mut [f64; 6]) {
    let fs = if gs.font_size.abs() > 1e-6 {
        gs.font_size.abs()
    } else {
        10.0
    };
    let h_scale = if gs.horiz_scale.abs() > 1e-6 {
        gs.horiz_scale.abs() / 100.0
    } else {
        1.0
    };
    let local_w = delta_em * fs * h_scale;
    tm[4] += local_w * tm[0];
    tm[5] += local_w * tm[1];
}

#[allow(clippy::too_many_arguments)]
fn record_text_run(
    text: &str,
    raw_em: f64,
    kern_em: f64,
    used_real_widths: bool,
    gs: &GraphicsState,
    has_bt_pos: bool,
    tm: &mut [f64; 6],
    ctx: &mut ExecContext<'_, '_>,
) {
    if text.is_empty() {
        return;
    }
    let is_positioned = has_bt_pos || gs.ctm != IDENTITY_MAT;
    if !is_positioned {
        ctx.unpositioned_buf.push_str(text);
        return;
    }

    let rot_m = page_rotate_matrix(ctx.page_rotate);
    let trm_start_raw = mat_mul(*tm, gs.ctm);
    let trm_start = if ctx.page_rotate != 0 {
        mat_mul(trm_start_raw, rot_m)
    } else {
        trm_start_raw
    };

    let fs = if gs.font_size.abs() > 1e-6 {
        gs.font_size.abs()
    } else {
        10.0
    };
    let h_scale = if gs.horiz_scale.abs() > 1e-6 {
        gs.horiz_scale.abs() / 100.0
    } else {
        1.0
    };

    let char_count = text.chars().count() as f64;
    let space_count = text.chars().filter(|&c| c == ' ').count() as f64;
    let local_w =
        ((raw_em + kern_em) * fs + char_count * gs.char_space + space_count * gs.word_space)
            * h_scale;

    tm[4] += local_w * tm[0];
    tm[5] += local_w * tm[1];
    let trm_end_raw = mat_mul(*tm, gs.ctm);
    let trm_end = if ctx.page_rotate != 0 {
        mat_mul(trm_end_raw, rot_m)
    } else {
        trm_end_raw
    };

    // Filter out diagonal/vertical watermarks & 90-degree rotated margin stamps (>~17 degrees)
    if trm_start[1].abs() > trm_start[0].abs() * 0.30 {
        return;
    }

    let x = trm_start[4];
    let y = trm_start[5];
    let end_x = trm_end[4];
    let page_scale = trm_start[0].hypot(trm_start[1]);
    let page_font_size = fs * h_scale * if page_scale > 1e-6 { page_scale } else { 1.0 };

    if !x.is_finite() || !y.is_finite() || !end_x.is_finite() || !page_font_size.is_finite() {
        return;
    }
    if text.trim().is_empty() {
        return;
    }

    let seq = ctx.next_seq;
    ctx.next_seq += 1;
    ctx.positioned_spans.push(PositionedSpan {
        x,
        y,
        end_x: end_x.max(x),
        font_size: page_font_size,
        used_real_widths,
        seq,
        text: text.to_string(),
    });
}

#[derive(Clone, Debug)]
struct LayoutCell {
    x0: f64,
    x1: f64,
    text: String,
}

#[derive(Clone, Debug)]
struct LayoutRow {
    y: f64,
    cells: Vec<LayoutCell>,
}

fn collapse_cjk_label_spaces(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for i in 0..chars.len() {
        if chars[i] == ' ' {
            let prev_cjk = i > 0 && is_cjk_ideograph(chars[i - 1]);
            let next_cjk = i + 1 < chars.len() && is_cjk_ideograph(chars[i + 1]);
            if prev_cjk && next_cjk {
                continue;
            }
        }
        out.push(chars[i]);
    }
    out
}

fn is_two_col_section_header(text: &str) -> bool {
    let trimmed = text.trim().trim_end_matches([':', '：']);
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "bill to"
            | "billed to"
            | "ship to"
            | "sold to"
            | "invoice to"
            | "customer"
            | "customer details"
            | "from"
            | "seller"
            | "buyer"
            | "vendor"
            | "supplier"
            | "billed from"
    ) {
        return true;
    }
    let zh = collapse_cjk_label_spaces(trimmed);
    matches!(
        zh.as_str(),
        "购买方"
            | "购买方信息"
            | "购方"
            | "购方信息"
            | "销售方"
            | "销售方信息"
            | "销方"
            | "销方信息"
            | "备注"
            | "密码区"
    ) || zh.starts_with("购买方")
        || zh.starts_with("销售方")
}

fn is_table_header_cell(text: &str) -> bool {
    let t = text.trim().trim_end_matches([':', '：']);
    let low = t.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "description"
            | "item"
            | "items"
            | "product"
            | "products"
            | "service"
            | "services"
            | "plan"
            | "subscription"
    ) {
        return true;
    }
    let zh = collapse_cjk_label_spaces(t);
    matches!(
        zh.as_str(),
        "项目名称"
            | "商品名称"
            | "服务名称"
            | "货物或应税劳务、服务名称"
            | "货物或应税劳务"
            | "项"
            | "项目"
            | "商品"
    )
}

fn is_price_col_header_cell(text: &str) -> bool {
    let t = text.trim().trim_end_matches([':', '：']);
    let low = t.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "qty"
            | "quantity"
            | "unit price"
            | "price"
            | "amount"
            | "total"
            | "subtotal"
            | "tax"
            | "rate"
    ) {
        return true;
    }
    let zh = collapse_cjk_label_spaces(t);
    matches!(
        zh.as_str(),
        "规格型号"
            | "单位"
            | "数量"
            | "单价"
            | "金额"
            | "税率"
            | "税率/征收率"
            | "税额"
            | "价格"
    )
}

fn is_totals_footer_cell(text: &str) -> bool {
    let low = text.trim().to_ascii_lowercase();
    let zh = collapse_cjk_label_spaces(text.trim());
    low.starts_with("subtotal")
        || low.starts_with("total")
        || low.starts_with("amount paid")
        || low.starts_with("amount due")
        || low.starts_with("tax")
        || low.starts_with("vat")
        || zh.starts_with("合计")
        || zh.starts_with("价税合计")
        || zh.starts_with("总计")
        || zh.starts_with("实付")
}

fn looks_like_scalar_value(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let low = t.to_ascii_lowercase();
    if t.starts_with('$')
        || t.starts_with('¥')
        || t.starts_with('￥')
        || t.starts_with('€')
        || t.starts_with('£')
        || t.starts_with('₺')
        || t.starts_with("TRY ")
        || low.starts_with("usd ")
        || low.starts_with("cny ")
        || low.starts_with("eur ")
        || low.starts_with("gbp ")
        || low.starts_with("us$")
        || low.starts_with("hk$")
    {
        return true;
    }
    if t.bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'-' | b'/' | b'%' | b' '))
    {
        return true;
    }
    // Single-token invoice/order ID like `8F2A91B2-0014` or date like `October 5, 2026`
    if !t.contains(' ')
        && t.bytes().filter(u8::is_ascii_digit).count() >= 4
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return true;
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    words.len() == 3 && words[2].len() == 4 && words[2].bytes().all(|b| b.is_ascii_digit())
}

fn is_scalar_kv_label(text: &str) -> bool {
    let low = text
        .trim()
        .trim_end_matches([':', '：'])
        .to_ascii_lowercase();
    matches!(
        low.as_str(),
        "invoice number"
            | "invoice #"
            | "receipt number"
            | "order number"
            | "date of issue"
            | "issue date"
            | "invoice date"
            | "date due"
            | "due date"
            | "date paid"
            | "payment date"
            | "subtotal"
            | "total"
            | "tax"
            | "vat"
            | "amount paid"
            | "amount due"
            | "balance due"
            | "total paid"
    )
}

fn has_kv_colon(text: &str) -> bool {
    text.contains('：') || text.contains(": ") || text.ends_with(':')
}

fn find_two_column_run(
    rows: &[LayoutRow],
    start: usize,
) -> Option<(usize, Vec<String>, Vec<String>)> {
    let first = &rows[start];
    if first.cells.len() < 2 {
        return None;
    }

    // Do not split a table header row (`Description | Qty | Unit price | Amount`)
    if first.cells.len() >= 3
        && first.cells.iter().any(|c| is_table_header_cell(&c.text))
        && first
            .cells
            .iter()
            .any(|c| is_price_col_header_cell(&c.text))
    {
        return None;
    }
    if first.cells.len() == 2
        && is_table_header_cell(&first.cells[0].text)
        && is_price_col_header_cell(&first.cells[1].text)
    {
        return None;
    }

    // Find page horizontal extent near this block to validate central gutter
    let window_end = (start + 12).min(rows.len());
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for r in &rows[start..window_end] {
        for c in &r.cells {
            min_x = min_x.min(c.x0);
            max_x = max_x.max(c.x1);
        }
    }
    let page_w = (max_x - min_x).max(1.0);

    // Pick widest inter-cell gap on `first` row inside central 20%..80% band
    let mut best_gutter: Option<(f64, f64)> = None;
    for pair in first.cells.windows(2) {
        let gap = pair[1].x0 - pair[0].x1;
        let gx = (pair[0].x1 + pair[1].x0) * 0.5;
        let rel = (gx - min_x) / page_w;
        if gap >= 14.0
            && (0.20..=0.80).contains(&rel)
            && best_gutter.is_none_or(|(best_gap, _)| gap > best_gap)
        {
            best_gutter = Some((gap, gx));
        }
    }
    let (_, gutter_x) = best_gutter?;

    // Extend contiguous rows respecting vertical proximity and clean gutter partition
    let mut end = start + 1;
    let mut prev_y = first.y;
    while end < rows.len() && end - start < 14 {
        let row = &rows[end];
        if (prev_y - row.y).abs() > 42.0 {
            break;
        }
        // Stop if a row starts a multi-column item table
        if row.cells.len() >= 2
            && row.cells.iter().any(|c| is_table_header_cell(&c.text))
            && row.cells.iter().any(|c| is_price_col_header_cell(&c.text))
        {
            break;
        }
        // Every cell must lie cleanly to the left or right of `gutter_x`
        let straddles = row
            .cells
            .iter()
            .any(|c| c.x0 < gutter_x - 4.0 && c.x1 > gutter_x + 4.0);
        if straddles {
            break;
        }
        prev_y = row.y;
        end += 1;
    }

    if end - start < 2 {
        return None;
    }

    let mut left_lines = Vec::new();
    let mut right_lines = Vec::new();
    let mut both_kv_rows = 0usize;
    for row in &rows[start..end] {
        let left_parts: Vec<&str> = row
            .cells
            .iter()
            .filter(|c| c.x1 <= gutter_x + 4.0)
            .map(|c| c.text.as_str())
            .collect();
        let right_parts: Vec<&str> = row
            .cells
            .iter()
            .filter(|c| c.x0 >= gutter_x - 4.0)
            .map(|c| c.text.as_str())
            .collect();
        let left_str = left_parts.join(" ");
        let right_str = right_parts.join(" ");
        if !left_str.is_empty()
            && !right_str.is_empty()
            && has_kv_colon(&left_str)
            && has_kv_colon(&right_str)
        {
            both_kv_rows += 1;
        }
        if !left_str.is_empty() {
            left_lines.push(left_str);
        }
        if !right_str.is_empty() {
            right_lines.push(right_str);
        }
    }

    if left_lines.is_empty() || right_lines.is_empty() {
        return None;
    }

    // Distinguish true 2-column blocks (Pattern B) from horizontal label-value lists (Pattern A)
    let has_section_header = left_lines
        .first()
        .is_some_and(|s| is_two_col_section_header(s))
        || right_lines
            .first()
            .is_some_and(|s| is_two_col_section_header(s));
    let right_scalar_count = right_lines
        .iter()
        .filter(|s| looks_like_scalar_value(s))
        .count();
    let left_kv_label_count = left_lines.iter().filter(|s| is_scalar_kv_label(s)).count();

    let is_pattern_b = both_kv_rows >= 1
        || has_section_header
        || (left_lines.len() >= 2
            && right_lines.len() >= 2
            && left_kv_label_count * 2 < left_lines.len()
            && right_scalar_count * 2 < right_lines.len());

    if is_pattern_b {
        Some((end, left_lines, right_lines))
    } else {
        None
    }
}

fn cluster_positioned_spans(mut spans: Vec<PositionedSpan>) -> (Vec<String>, Vec<String>) {
    if spans.is_empty() {
        return (Vec::new(), Vec::new());
    }
    spans.sort_by(|a, b| b.y.total_cmp(&a.y).then_with(|| a.seq.cmp(&b.seq)));

    let mut raw_rows: Vec<Vec<PositionedSpan>> = Vec::new();
    let mut row_anchor_y: Vec<f64> = Vec::new();
    let mut row_min_fs: Vec<f64> = Vec::new();

    for span in spans {
        if let (Some(&anchor), Some(&min_fs)) = (row_anchor_y.last(), row_min_fs.last()) {
            let y_tol = (min_fs.min(span.font_size) * 0.35).clamp(1.5, 5.0);
            if (anchor - span.y).abs() <= y_tol {
                if let Some(last_row) = raw_rows.last_mut() {
                    last_row.push(span);
                }
                if let Some(fs_slot) = row_min_fs.last_mut() {
                    if let Some(last_span) = raw_rows.last().and_then(|r| r.last()) {
                        *fs_slot = fs_slot.min(last_span.font_size);
                    }
                }
                continue;
            }
        }
        row_anchor_y.push(span.y);
        row_min_fs.push(span.font_size);
        raw_rows.push(vec![span]);
    }

    let mut rows: Vec<LayoutRow> = Vec::with_capacity(raw_rows.len());
    let mut flat_lines: Vec<String> = Vec::with_capacity(raw_rows.len());

    for (row_idx, mut row) in raw_rows.into_iter().enumerate() {
        row.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.seq.cmp(&b.seq)));
        let mut cells: Vec<LayoutCell> = Vec::new();
        let mut cur_text = String::new();
        let mut cur_x0 = 0.0;
        let mut cur_x1 = 0.0;
        let mut prev_end_x: Option<f64> = None;
        let mut prev_fs: f64 = 10.0;
        let mut prev_real_w = false;

        for span in row {
            let trimmed = span.text.trim_matches('\0');
            if trimmed.trim().is_empty() {
                continue;
            }
            if let Some(end_x) = prev_end_x {
                let gap = span.x - end_x;
                let ref_fs = prev_fs.max(span.font_size).max(6.0);
                let cell_break = gap > (ref_fs * 1.35).max(12.0);
                if cell_break {
                    let cell_str = cur_text.trim();
                    if !cell_str.is_empty() {
                        cells.push(LayoutCell {
                            x0: cur_x0,
                            x1: cur_x1,
                            text: cell_str.to_string(),
                        });
                    }
                    cur_text.clear();
                    cur_x0 = span.x;
                    cur_x1 = span.end_x;
                    cur_text.push_str(trimmed);
                } else {
                    let both_cjk = cur_text.chars().next_back().is_some_and(is_cjk_ideograph)
                        && trimmed.chars().next().is_some_and(is_cjk_ideograph);
                    let space_mult = if both_cjk {
                        0.65
                    } else if prev_real_w && span.used_real_widths {
                        0.22
                    } else {
                        0.16
                    };
                    if gap > ref_fs * space_mult
                        && !cur_text.ends_with(' ')
                        && !trimmed.starts_with(' ')
                    {
                        cur_text.push(' ');
                    }
                    cur_text.push_str(trimmed);
                    cur_x1 = cur_x1.max(span.end_x);
                }
            } else {
                cur_x0 = span.x;
                cur_x1 = span.end_x;
                cur_text.push_str(trimmed);
            }
            prev_end_x = Some(span.end_x);
            prev_fs = span.font_size;
            prev_real_w = span.used_real_widths;
        }

        let cell_str = cur_text.trim();
        if !cell_str.is_empty() {
            cells.push(LayoutCell {
                x0: cur_x0,
                x1: cur_x1,
                text: cell_str.to_string(),
            });
        }
        if !cells.is_empty() {
            let flat: String = cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            flat_lines.push(flat);
            rows.push(LayoutRow {
                y: row_anchor_y[row_idx],
                cells,
            });
        }
    }

    // Build layout-aware lines: vertical 2-col block separation + ` | ` table rows
    let mut layout_lines = Vec::with_capacity(rows.len());
    let mut i = 0usize;
    let mut in_two_col_table = false;
    while i < rows.len() {
        if let Some((next_i, left_lines, right_lines)) = find_two_column_run(&rows, i) {
            in_two_col_table = false;
            layout_lines.extend(left_lines);
            layout_lines.extend(right_lines);
            i = next_i;
            continue;
        }
        let row = &rows[i];
        if row.cells.len() >= 3 {
            in_two_col_table = false;
            let joined = row
                .cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join(" | ");
            layout_lines.push(joined);
        } else if row.cells.len() == 2 {
            let is_hdr = is_table_header_cell(&row.cells[0].text)
                && is_price_col_header_cell(&row.cells[1].text);
            if is_hdr {
                in_two_col_table = true;
                layout_lines.push(format!("{} | {}", row.cells[0].text, row.cells[1].text));
            } else if in_two_col_table {
                if is_totals_footer_cell(&row.cells[0].text) {
                    in_two_col_table = false;
                    layout_lines.push(format!("{} {}", row.cells[0].text, row.cells[1].text));
                } else {
                    layout_lines.push(format!("{} | {}", row.cells[0].text, row.cells[1].text));
                }
            } else {
                layout_lines.push(format!("{} {}", row.cells[0].text, row.cells[1].text));
            }
        } else if let Some(only) = row.cells.first() {
            layout_lines.push(only.text.clone());
        }
        i += 1;
    }

    (flat_lines, layout_lines)
}

fn is_page_number_line(line: &str) -> bool {
    let trimmed = line.trim();
    let low = trimmed.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("page ") {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() == 3
            && parts[1] == "of"
            && parts[0].bytes().all(|b| b.is_ascii_digit())
            && parts[2].bytes().all(|b| b.is_ascii_digit())
        {
            return true;
        }
        if parts.len() == 1 && parts[0].bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    if trimmed.contains("第") && trimmed.contains("页") && trimmed.chars().count() <= 16 {
        let stripped: String = trimmed
            .chars()
            .filter(|c| {
                !c.is_whitespace() && !c.is_ascii_digit() && !matches!(c, '第' | '页' | '共' | '/')
            })
            .collect();
        if stripped.is_empty() {
            return true;
        }
    }
    false
}

fn normalize_margin_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_digits = false;
    for ch in line.trim().chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push('#');
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn strip_repeated_multipage_headers_footers(pages: &mut [ExtractedPage]) {
    let mut top_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut bot_counts: BTreeMap<String, usize> = BTreeMap::new();

    for page in pages.iter() {
        let mut seen_top = BTreeSet::new();
        for line in page.layout_lines.iter().take(2) {
            let key = normalize_margin_line(line);
            if seen_top.insert(key.clone()) {
                *top_counts.entry(key).or_insert(0) += 1;
            }
        }
        let mut seen_bot = BTreeSet::new();
        for line in page.layout_lines.iter().rev().take(2) {
            let key = normalize_margin_line(line);
            if seen_bot.insert(key.clone()) {
                *bot_counts.entry(key).or_insert(0) += 1;
            }
        }
    }

    let mut kept_once: BTreeSet<String> = BTreeSet::new();
    for (page_idx, page) in pages.iter_mut().enumerate() {
        let len = page.layout_lines.len();
        let mut filtered = Vec::with_capacity(len);
        for (idx, line) in page.layout_lines.iter().enumerate() {
            if is_page_number_line(line) {
                continue;
            }
            let in_top = idx < 2;
            let in_bot = len >= 2 && idx >= len - 2;
            if in_top || in_bot {
                let key = normalize_margin_line(line);
                let is_repeated = (in_top && top_counts.get(&key).copied().unwrap_or(0) >= 2)
                    || (in_bot && bot_counts.get(&key).copied().unwrap_or(0) >= 2);
                if is_repeated {
                    if page_idx == 0 && kept_once.insert(key) {
                        filtered.push(line.clone());
                    }
                    continue;
                }
            }
            filtered.push(line.clone());
        }
        page.layout_lines = filtered;
    }
}

fn tokenize_content_stream(stream: &[u8]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = stream.len();

    while i < n {
        let b = stream[i];
        if is_pdf_ws(b) {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < n && stream[i] != b'\n' && stream[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            let (raw, next) = parse_pdf_literal_string(stream, i);
            out.push(Token::Str(raw));
            i = next;
            continue;
        }
        if b == b'<' {
            if i + 1 < n && stream[i + 1] == b'<' {
                i += 2;
                continue;
            }
            let (raw, next) = parse_pdf_hex_string(stream, i);
            out.push(Token::Str(raw));
            i = next;
            continue;
        }
        if b == b'>' && i + 1 < n && stream[i + 1] == b'>' {
            i += 2;
            continue;
        }
        if b == b'[' {
            let (items, next) = parse_pdf_array(stream, i);
            out.push(Token::Array(items));
            i = next;
            continue;
        }
        if b == b'/' {
            let name_start = i;
            i += 1;
            while i < n && !is_pdf_delimiter(stream[i]) {
                i += 1;
            }
            if let Some(name) = decode_pdf_name(&stream[name_start..i]) {
                out.push(Token::Name(name));
            }
            continue;
        }
        if b == b'\'' || b == b'"' {
            out.push(Token::Op(char::from(b).to_string()));
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !is_pdf_delimiter(stream[i]) {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let word = std::str::from_utf8(&stream[start..i]).unwrap_or("");
        if word == "BI" {
            i = skip_inline_image(stream, i);
            out.push(Token::Op("BI_SKIP".to_string()));
            continue;
        }
        if let Ok(num) = word.parse::<f64>() {
            out.push(Token::Num(num));
        } else if !word.is_empty() {
            out.push(Token::Op(word.to_string()));
        }
    }

    out
}

fn skip_inline_image(stream: &[u8], start: usize) -> usize {
    let mut i = start;
    let n = stream.len();
    let mut data_start = None;

    while i < n {
        let b = stream[i];
        if b == b'(' {
            i = skip_pdf_literal_string(stream, i);
            continue;
        }
        if b == b'<' && !stream[i..].starts_with(b"<<") {
            i = skip_pdf_hex_string(stream, i);
            continue;
        }
        if b == b'/' {
            i += 1;
            while i < n && !is_pdf_delimiter(stream[i]) {
                i += 1;
            }
            continue;
        }
        if b == b'%' {
            while i < n && stream[i] != b'\n' && stream[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if stream[i..].starts_with(b"ID")
            && (i == 0 || is_pdf_delimiter(stream[i - 1]))
            && i + 2 < n
            && is_pdf_ws(stream[i + 2])
        {
            data_start = Some(i + 3);
            break;
        }
        i += 1;
    }

    let Some(mut p) = data_start else {
        return n;
    };
    while p + 1 < n {
        if stream[p..].starts_with(b"EI") {
            let before_ok = p > start && (is_pdf_ws(stream[p - 1]) || stream[p - 1] == b'>');
            let after_ok = p + 2 >= n || is_pdf_delimiter(stream[p + 2]);
            if before_ok && after_ok {
                return p + 2;
            }
        }
        p += 1;
    }
    n
}

fn parse_pdf_literal_string(stream: &[u8], start: usize) -> (Vec<u8>, usize) {
    let mut i = start + 1;
    let mut depth = 1usize;
    let mut raw = Vec::new();
    while i < stream.len() && depth > 0 {
        let b = stream[i];
        if b == b'\\' && i + 1 < stream.len() {
            i += 1;
            match stream[i] {
                b'n' => raw.push(b'\n'),
                b'r' => raw.push(b'\r'),
                b't' => raw.push(b'\t'),
                b'b' => raw.push(0x08),
                b'f' => raw.push(0x0c),
                b'(' => raw.push(b'('),
                b')' => raw.push(b')'),
                b'\\' => raw.push(b'\\'),
                b'\r' => {
                    if i + 1 < stream.len() && stream[i + 1] == b'\n' {
                        i += 1;
                    }
                }
                b'\n' => {}
                c @ b'0'..=b'7' => {
                    let mut val = u32::from(c - b'0');
                    for _ in 0..2 {
                        if i + 1 < stream.len() && matches!(stream[i + 1], b'0'..=b'7') {
                            i += 1;
                            val = (val << 3) | u32::from(stream[i] - b'0');
                        } else {
                            break;
                        }
                    }
                    raw.push((val & 0xff) as u8);
                }
                other => raw.push(other),
            }
            i += 1;
            continue;
        }
        if b == b'(' {
            depth += 1;
            raw.push(b);
        } else if b == b')' {
            depth -= 1;
            if depth > 0 {
                raw.push(b);
            }
        } else {
            raw.push(b);
        }
        i += 1;
    }
    (raw, i)
}

fn parse_pdf_hex_string(stream: &[u8], start: usize) -> (Vec<u8>, usize) {
    let mut i = start + 1;
    let mut nibbles = Vec::new();
    while i < stream.len() && stream[i] != b'>' {
        if let Some(v) = hex_nibble(stream[i]) {
            nibbles.push(v);
        }
        i += 1;
    }
    if i < stream.len() && stream[i] == b'>' {
        i += 1;
    }
    let mut bytes = Vec::with_capacity(nibbles.len().div_ceil(2));
    for chunk in nibbles.chunks(2) {
        let hi = chunk[0];
        let lo = chunk.get(1).copied().unwrap_or(0);
        bytes.push((hi << 4) | lo);
    }
    (bytes, i)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_pdf_array(stream: &[u8], start: usize) -> (Vec<ArrayItem>, usize) {
    let mut i = start + 1;
    let mut items = Vec::new();
    while i < stream.len() && stream[i] != b']' {
        let b = stream[i];
        if is_pdf_ws(b) {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < stream.len() && stream[i] != b'\n' && stream[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            let (raw, next) = parse_pdf_literal_string(stream, i);
            items.push(ArrayItem::Str(raw));
            i = next;
            continue;
        }
        if b == b'<' {
            let (raw, next) = parse_pdf_hex_string(stream, i);
            items.push(ArrayItem::Str(raw));
            i = next;
            continue;
        }
        if b == b'[' {
            i = find_array_bounds(stream, i).unwrap_or(stream.len());
            continue;
        }
        if b == b'/' {
            i += 1;
            while i < stream.len() && !is_pdf_delimiter(stream[i]) {
                i += 1;
            }
            continue;
        }
        let num_start = i;
        while i < stream.len() && !is_pdf_delimiter(stream[i]) {
            i += 1;
        }
        if i == num_start {
            i += 1;
            continue;
        }
        if let Ok(num) = std::str::from_utf8(&stream[num_start..i])
            .unwrap_or("")
            .parse::<f64>()
        {
            items.push(ArrayItem::Num(num));
        }
    }
    if i < stream.len() && stream[i] == b']' {
        i += 1;
    }
    (items, i)
}

// --- Epistemic Line Classification ---

fn classify_lines(lines: &[PdfLine], page_count: usize) -> PdfExtraction {
    let has_credit_label = lines.iter().any(|l| {
        l.text == "This Total is a credit-note total, not an amount paid."
            || l.text.eq_ignore_ascii_case("Document: credit note")
    });
    let has_order_label = lines.iter().any(|l| {
        l.text == "This Total is an order total whose payment nature is not stated."
            || l.text.eq_ignore_ascii_case("Document: order confirmation")
    });
    let has_refund_not_stated = lines
        .iter()
        .any(|l| l.text == "Receipt of the refund is not stated.");
    let total_count = lines
        .iter()
        .filter(|l| parse_usd_prefixed(&l.text, "Total USD ").is_some())
        .count();

    let mut candidates: Vec<PdfCandidate> = Vec::new();
    let mut amount_indices: Vec<(usize, String)> = Vec::new();
    let mut period_indices: Vec<(usize, String, String)> = Vec::new();

    for line in lines {
        if candidates.len() >= MAX_CANDIDATES {
            return unsupported("too_many_candidates", page_count);
        }
        let text = line.text.as_str();

        if let Some(amount) = parse_usd_prefixed(text, "Amount paid USD ") {
            let mut value = base_value("stated_amount_paid", false);
            value.insert("currency".into(), json!("USD"));
            value.insert("amount_text".into(), json!(amount));
            value.insert("payment_verified".into(), json!(false));
            let idx = candidates.len();
            amount_indices.push((idx, amount.to_string()));
            candidates.push(PdfCandidate {
                kind: "stated_amount_paid".into(),
                usable: true,
                excerpt: text.to_string(),
                value,
                locator: make_locator(line),
            });
            continue;
        }

        if let Some((start, end)) = parse_service_period(text) {
            let mut value = base_value("stated_service_period", false);
            value.insert("period_start".into(), json!(start));
            value.insert("period_end".into(), json!(end));
            let idx = candidates.len();
            period_indices.push((idx, start.to_string(), end.to_string()));
            candidates.push(PdfCandidate {
                kind: "stated_service_period".into(),
                usable: true,
                excerpt: text.to_string(),
                value,
                locator: make_locator(line),
            });
            continue;
        }

        if let Some(total) = parse_usd_prefixed(text, "Total USD ") {
            let (kind, semantic) = if total_count == 1 && has_credit_label && !has_order_label {
                ("credit_note_total", "credit_note_total")
            } else if total_count == 1 && has_order_label && !has_credit_label {
                ("unjudged_order_total", "unjudged_order_total")
            } else {
                ("unresolved_total", "unresolved_total")
            };
            let mut value = base_value(kind, false);
            value.insert("currency".into(), json!("USD"));
            value.insert("amount_text".into(), json!(total));
            value.insert("semantic".into(), json!(semantic));
            value.insert("payment_verified".into(), json!(false));
            if semantic == "credit_note_total" {
                value.insert(
                    "refund_received_stated".into(),
                    json!(!has_refund_not_stated),
                );
            }
            candidates.push(PdfCandidate {
                kind: kind.into(),
                usable: false,
                excerpt: text.to_string(),
                value,
                locator: make_locator(line),
            });
            continue;
        }

        if let Some(email) = text
            .strip_prefix("Account email: ")
            .or_else(|| text.strip_prefix("Buyer email: "))
        {
            let email = email.trim();
            if !email.is_empty() {
                let masked = email.contains('*');
                let kind = if masked {
                    "masked_account_email"
                } else {
                    "account_email"
                };
                let mut value = base_value(kind, false);
                value.insert("email".into(), json!(email));
                value.insert("masked".into(), json!(masked));
                value.insert("attributed".into(), json!(false));
                candidates.push(PdfCandidate {
                    kind: kind.into(),
                    usable: false,
                    excerpt: text.to_string(),
                    value,
                    locator: make_locator(line),
                });
                continue;
            }
        }

        if let Some(rest) = text.strip_prefix("The service remains usable through ") {
            if let Some(date) = rest.strip_suffix('.') {
                if is_iso_date(date) {
                    let mut value = base_value("cancellation_usable_through", false);
                    value.insert("usable_through".into(), json!(date));
                    value.insert("auto_renewal_cancelled".into(), json!(true));
                    candidates.push(PdfCandidate {
                        kind: "cancellation_usable_through".into(),
                        usable: false,
                        excerpt: text.to_string(),
                        value,
                        locator: make_locator(line),
                    });
                    continue;
                }
            }
        }

        if let Some(scope) = text.strip_prefix("License scope, original wording: ") {
            let scope = scope.trim();
            if !scope.is_empty() {
                let mut value = base_value("onetime_license_scope", false);
                value.insert("purchase_kind".into(), json!("one-time"));
                value.insert("verbatim_scope".into(), json!(scope));
                candidates.push(PdfCandidate {
                    kind: "onetime_license_scope".into(),
                    usable: false,
                    excerpt: text.to_string(),
                    value,
                    locator: make_locator(line),
                });
                continue;
            }
        }
    }

    let mut has_conflict = false;
    let distinct_amounts: BTreeSet<&str> = amount_indices.iter().map(|(_, a)| a.as_str()).collect();
    let adopt_amount_idx = if distinct_amounts.len() == 1 {
        let first = amount_indices[0].0;
        for (idx, _) in amount_indices.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_amounts.len() > 1 {
        has_conflict = true;
        for (idx, _) in &amount_indices {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_statements"));
        }
        None
    } else {
        None
    };

    let distinct_periods: BTreeSet<(&str, &str)> = period_indices
        .iter()
        .map(|(_, s, e)| (s.as_str(), e.as_str()))
        .collect();
    let adopt_period_idx = if distinct_periods.len() == 1 {
        let first = period_indices[0].0;
        for (idx, _, _) in period_indices.iter().skip(1) {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("duplicate_statement"));
        }
        Some(first)
    } else if distinct_periods.len() > 1 {
        has_conflict = true;
        for (idx, _, _) in &period_indices {
            candidates[*idx].usable = false;
            candidates[*idx]
                .value
                .insert("reason".into(), json!("conflicting_statements"));
        }
        None
    } else {
        None
    };

    let (status, reason) = if has_conflict {
        ("conflict", Some("conflicting_statements"))
    } else if adopt_amount_idx.is_some() || adopt_period_idx.is_some() {
        ("matched", None)
    } else if !candidates.is_empty() {
        ("no_match", Some("no_adoptable_fact"))
    } else {
        ("no_match", Some("no_extractable_text"))
    };

    PdfExtraction {
        status,
        reason,
        page_count,
        candidates,
        adopt_amount_idx,
        adopt_period_idx,
    }
}

fn base_value(kind: &str, adopted: bool) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("type".into(), json!(kind));
    map.insert("statement".into(), json!("source_stated"));
    map.insert("purchase_id".into(), Value::Null);
    map.insert("account_id".into(), Value::Null);
    map.insert("relationship".into(), Value::Null);
    map.insert("observed_at".into(), Value::Null);
    map.insert("time_status".into(), json!("unknown"));
    map.insert("current_status".into(), json!("unknown"));
    map.insert("effective".into(), json!(false));
    map.insert("adopted".into(), json!(adopted));
    map
}

fn make_locator(line: &PdfLine) -> Value {
    json!({
        "offset_unit": OFFSET_UNIT,
        "normalization": NORMALIZATION,
        "join": JOIN,
        "pdf_page": line.page,
        "stream_object": line.stream_object,
        "line_no": line.line_no,
        "byte_start": line.byte_start,
        "byte_end": line.byte_end,
        "unicode_scalar_start": line.byte_start,
        "unicode_scalar_end": line.byte_end,
        "eml": Value::Null,
        "coordinates": Value::Null
    })
}

fn parse_usd_prefixed<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(prefix)?;
    body::usd_amount_text(rest).then_some(rest)
}

fn parse_service_period(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("Service period: ")?;
    let (start, end) = rest.split_once(" through ")?;
    (is_iso_date(start) && is_iso_date(end)).then_some((start, end))
}

fn is_iso_date(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_pdf(stream: &[u8], flate: bool) -> Vec<u8> {
        let (filter_entry, body) = if flate {
            let compressed = miniz_oxide::deflate::compress_to_vec_zlib(stream, 6);
            ("/Filter /FlateDecode ", compressed)
        } else {
            ("", stream.to_vec())
        };
        let mut out = b"%PDF-1.4\n".to_vec();
        out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        out.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\nendobj\n",
        );
        out.extend_from_slice(
            format!(
                "4 0 obj\n<< {filter_entry}/Length {} >>\nstream\n",
                body.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(&body);
        out.extend_from_slice(b"\nendstream\nendobj\n%%EOF\n");
        out
    }

    fn build_pdf_from_objects(objs: &[(u32, Vec<u8>)], trailer_extra: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec();
        for (num, body) in objs {
            out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        if !trailer_extra.is_empty() {
            out.extend_from_slice(trailer_extra.as_bytes());
        }
        out.extend_from_slice(b"%%EOF\n");
        out
    }

    fn stream_obj(dict_inner: &str, data: &[u8]) -> Vec<u8> {
        let mut out = format!("<< {dict_inner} /Length {} >>\nstream\n", data.len()).into_bytes();
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream");
        out
    }

    #[test]
    fn extracts_flate_compressed_tj_and_tj_array_pdf() {
        let content = b"BT\n[(Amount paid) -220 (USD 29.00)] TJ\nT* (Service period: 2026-01-01 through 2026-12-31) Tj\nET\n";
        let pdf = minimal_pdf(content, true);
        let res = extract(&pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(res.page_count, 1);
        assert!(res.adopt_amount_idx.is_some());
        assert!(res.adopt_period_idx.is_some());
        let amt = &res.candidates[res.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["amount_text"], "29.00");
        assert_eq!(amt.locator["pdf_page"], 1);
    }

    #[test]
    fn detects_encrypted_pdf_without_guessing() {
        let mut pdf = minimal_pdf(b"BT (Amount paid USD 10.00) Tj ET\n", false);
        let trailer = b"trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n%%EOF\n";
        pdf.extend_from_slice(trailer);
        let res = extract(&pdf);
        assert_eq!(res.status, "unsupported");
        assert_eq!(res.reason, Some("encrypted_pdf"));
        assert!(res.candidates.is_empty());
    }

    #[test]
    fn keeps_credit_note_total_unadopted() {
        let content = b"BT\n(Document: credit note) Tj\nT* (Total USD 15.99) Tj\nT* (This Total is a credit-note total, not an amount paid.) Tj\nT* (Receipt of the refund is not stated.) Tj\nET\n";
        let pdf = minimal_pdf(content, false);
        let res = extract(&pdf);
        assert_eq!(res.status, "no_match");
        assert!(res.adopt_amount_idx.is_none());
        assert_eq!(res.candidates.len(), 1);
        assert_eq!(res.candidates[0].kind, "credit_note_total");
        assert!(!res.candidates[0].usable);
    }

    #[test]
    fn extracts_objstm_compressed_catalog_pages_and_page_objects() {
        let obj1 = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        let obj2 =
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_vec();
        let obj3 = b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec();
        let obj5 = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec();

        let mut body = Vec::new();
        let mut offsets = Vec::new();
        for (num, data) in [(1u32, &obj1), (2, &obj2), (3, &obj3), (5, &obj5)] {
            offsets.push((num, body.len()));
            body.extend_from_slice(data);
            body.push(b'\n');
        }
        let header: String = offsets
            .iter()
            .map(|(n, off)| format!("{n} {off} "))
            .collect();
        let first = header.len();
        let mut objstm_raw = header.into_bytes();
        objstm_raw.extend_from_slice(&body);
        let objstm_compressed = miniz_oxide::deflate::compress_to_vec_zlib(&objstm_raw, 6);

        let content = b"BT /F1 11 Tf 54 740 Td (Amount paid USD 42.00) Tj ET\n";
        let content_compressed = miniz_oxide::deflate::compress_to_vec_zlib(content, 6);

        let pdf = build_pdf_from_objects(
            &[
                (
                    10,
                    stream_obj(
                        &format!("/Type /ObjStm /N 4 /First {first} /Filter /FlateDecode"),
                        &objstm_compressed,
                    ),
                ),
                (4, stream_obj("/Filter /FlateDecode", &content_compressed)),
            ],
            "",
        );

        let pages = extract_pages_for_redaction(&pdf).expect("objstm pdf");
        assert_eq!(pages, vec![(1, vec!["Amount paid USD 42.00".to_string()])]);
        let res = extract(&pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(
            res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
            "42.00"
        );
    }

    #[test]
    fn decodes_flate_stream_with_png_predictors_and_respects_numeric_length() {
        let cols = 5usize;
        let payload: Vec<u8> = b"BT\n(Amount paid USD 18.25)\nTj\nET\n".to_vec();
        let mut padded = payload.clone();
        while padded.len() % cols != 0 {
            padded.push(b' ');
        }
        let rows: Vec<&[u8]> = padded.chunks(cols).collect();
        let mut encoded = Vec::new();
        let mut prev = vec![0u8; cols];
        for (idx, row) in rows.iter().enumerate() {
            let filter = u8::try_from(idx % 5).unwrap();
            encoded.push(filter);
            for c in 0..cols {
                let pred = match filter {
                    0 => 0,
                    1 => {
                        if c >= 1 {
                            row[c - 1]
                        } else {
                            0
                        }
                    }
                    2 => prev[c],
                    3 => {
                        let left = if c >= 1 { u16::from(row[c - 1]) } else { 0 };
                        let up = u16::from(prev[c]);
                        u8::try_from((left + up) / 2).unwrap()
                    }
                    4 => {
                        let a = if c >= 1 { row[c - 1] } else { 0 };
                        let b = prev[c];
                        let cc = if c >= 1 { prev[c - 1] } else { 0 };
                        paeth_predictor(a, b, cc)
                    }
                    _ => unreachable!(),
                };
                encoded.push(row[c].wrapping_sub(pred));
            }
            prev = row.to_vec();
        }
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&encoded, 6);

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (
                    4,
                    stream_obj(
                        "/Filter [/FlateDecode] /DecodeParms [<< /Predictor 12 /Columns 5 >>]",
                        &compressed,
                    ),
                ),
            ],
            "",
        );

        let res = extract(&pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(
            res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
            "18.25"
        );

        // Also ensure numeric /Length handles stream payload containing literal "endstream endobj"
        let decoy_stream = b"BT (endstream endobj Amount paid USD 21.00) Tj ET";
        let pdf_decoy = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("", decoy_stream)),
            ],
            "",
        );
        let pages = extract_pages_for_redaction(&pdf_decoy).expect("numeric length");
        assert_eq!(
            pages,
            vec![(
                1,
                vec!["endstream endobj Amount paid USD 21.00".to_string()]
            )]
        );
    }

    #[test]
    fn decodes_tounicode_cmap_chinese_bfchar_and_bfrange() {
        let cmap = br#"begincodespacerange
<0000> <FFFF>
endcodespacerange
4 beginbfchar
<0001> <4EF7>
<0002> <7A0E>
<0003> <5408>
<0004> <8BA1>
endbfchar
2 beginbfrange
<0010> <0012> [<4EBA> <6C11> <5E01>]
<0020> <0029> <0030>
endbfrange
2 beginbfchar
<0030> <002E>
<0031> <00A5>
endbfchar"#;
        let cmap_z = miniz_oxide::deflate::compress_to_vec_zlib(cmap, 6);
        // <0001><0002><0003><0004> -> 价税合计 ; <0010><0011><0012><0031><0029><0028><0030><0020><0020> -> 人民币¥98.00
        let content = b"BT /C2_0 10 Tf 1 0 0 1 50 700 Tm <0001000200030004> Tj 1 0 0 1 130 700 Tm <001000110012003100290028003000200020> Tj ET\n";

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /C2_0 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", content)),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H /ToUnicode 6 0 R >>"
                        .to_vec(),
                ),
                (6, stream_obj("/Filter /FlateDecode", &cmap_z)),
            ],
            "",
        );

        let pages = extract_pages_for_redaction(&pdf).expect("tounicode chinese");
        assert_eq!(pages, vec![(1, vec!["价税合计 人民币¥98.00".to_string()])]);
    }

    #[test]
    fn decodes_winansi_euro_endash_and_differences() {
        let content = b"BT /F1 11 Tf 50 700 Td (Plan \x96 \x8019.00) Tj /F2 11 Tf 0 -15 Td (Fee \x814.50) Tj ET\n";
        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", content)),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                        .to_vec(),
                ),
                (
                    6,
                    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [129 /sterling] >> >>"
                        .to_vec(),
                ),
            ],
            "",
        );

        let pages = extract_pages_for_redaction(&pdf).expect("winansi");
        assert_eq!(
            pages,
            vec![(
                1,
                vec!["Plan – €19.00".to_string(), "Fee £4.50".to_string()]
            )]
        );
    }

    #[test]
    fn concatenates_multi_contents_and_skips_inline_images() {
        let part1 = b"BT /F1 12 Tf 1 0 0 1 50 720 Tm (Amount paid ) Tj\nBI /W 2 /H 2 /BPC 8 /CS /G ID \x00(BT (DECOY) Tj ET)\xff EI\n";
        let part2 = b"(USD 77.00) Tj ET\n";

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 6 0 R >> >> /Contents [4 0 R 5 0 R] >>"
                        .to_vec(),
                ),
                (4, stream_obj("", part1)),
                (5, stream_obj("", part2)),
                (
                    6,
                    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
                ),
            ],
            "",
        );

        let res = extract(&pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(
            res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
            "77.00"
        );
        let pages = extract_pages_for_redaction(&pdf).expect("multi contents");
        assert_eq!(pages, vec![(1, vec!["Amount paid USD 77.00".to_string()])]);
    }

    #[test]
    fn expands_form_xobjects_with_cycle_guard_and_merges_same_row_columns() {
        let page_stream = b"q 1 0 0 1 0 0 cm /Fm0 Do Q\nBT /F1 10 Tf 1 0 0 1 50 700 Tm (Total Paid) Tj ET\nBT /F1 10 Tf 1 0 0 1 400 700 Tm ($49.00) Tj ET\n";
        let form_stream =
            b"BT /F1 10 Tf 1 0 0 1 50 740 Tm (Amount paid USD 49.00) Tj ET\n/Fm0 Do\n";

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 6 0 R >> /XObject << /Fm0 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", page_stream)),
                (
                    5,
                    stream_obj(
                        "/Type /XObject /Subtype /Form /BBox [0 0 600 800] /Resources << /XObject << /Fm0 5 0 R >> >>",
                        form_stream,
                    ),
                ),
                (
                    6,
                    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
                ),
            ],
            "",
        );

        let pages = extract_pages_for_redaction(&pdf).expect("xobject");
        assert_eq!(
            pages,
            vec![(
                1,
                vec![
                    "Amount paid USD 49.00".to_string(),
                    "Total Paid $49.00".to_string(),
                ]
            )]
        );
        let res = extract(&pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(
            res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
            "49.00"
        );
    }

    #[test]
    fn detects_encrypt_inside_xref_stream_dict() {
        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("", b"BT (Amount paid USD 10.00) Tj ET")),
                (
                    9,
                    stream_obj("/Type /XRef /Size 10 /Root 1 0 R /Encrypt 10 0 R", b""),
                ),
            ],
            "",
        );
        let res = extract(&pdf);
        assert_eq!(res.status, "unsupported");
        assert_eq!(res.reason, Some("encrypted_pdf"));
    }

    fn hex_str(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2 + 2);
        s.push('<');
        for b in bytes {
            s.push_str(&format!("{b:02X}"));
        }
        s.push('>');
        s
    }

    fn utf16be_raw_hex(text: &str) -> String {
        let mut s = String::from("<");
        for u in text.encode_utf16() {
            s.push_str(&format!("{u:04X}"));
        }
        s.push('>');
        s
    }

    fn aes_cbc_encrypt_pkcs7(key: &[u8], iv: &[u8; 16], plain: &[u8]) -> Vec<u8> {
        let rk = aes_key_expand(key);
        let pad_len = 16 - (plain.len() % 16);
        let mut padded = plain.to_vec();
        padded.resize(plain.len() + pad_len, pad_len as u8);
        let mut out = iv.to_vec();
        let mut prev = *iv;
        for chunk in padded.chunks_exact(16) {
            let mut blk = [0u8; 16];
            for ((dst, &c), &p) in blk.iter_mut().zip(chunk.iter()).zip(prev.iter()) {
                *dst = c ^ p;
            }
            let ct = aes_encrypt_block(&rk, &blk);
            out.extend_from_slice(&ct);
            prev = ct;
        }
        out
    }

    fn aes_256_cbc_encrypt_nopad(key: &[u8; 32], iv: &[u8; 16], plain: &[u8]) -> Vec<u8> {
        let rk = aes_key_expand(key);
        let mut out = Vec::with_capacity(plain.len());
        let mut prev = *iv;
        for chunk in plain.chunks_exact(16) {
            let mut blk = [0u8; 16];
            for ((dst, &c), &p) in blk.iter_mut().zip(chunk.iter()).zip(prev.iter()) {
                *dst = c ^ p;
            }
            let ct = aes_encrypt_block(&rk, &blk);
            out.extend_from_slice(&ct);
            prev = ct;
        }
        out
    }

    fn build_standard_r3_r4_encrypted_pdf(
        user_pwd: &[u8],
        use_aes: bool,
        content: &[u8],
    ) -> Vec<u8> {
        let id0 = b"0123456789ABCDEF";
        let o_bytes = [0x42u8; 32];
        let p_i32: i32 = -4;

        let mut padded_pwd = [0u8; 32];
        let take = user_pwd.len().min(32);
        padded_pwd[..take].copy_from_slice(&user_pwd[..take]);
        padded_pwd[take..].copy_from_slice(&PDF_PADDING[..32 - take]);

        let mut seed = Vec::new();
        seed.extend_from_slice(&padded_pwd);
        seed.extend_from_slice(&o_bytes);
        seed.extend_from_slice(&p_i32.to_le_bytes());
        seed.extend_from_slice(id0);
        let mut digest = md5_digest(&seed);
        for _ in 0..50 {
            digest = md5_digest(&digest[..16]);
        }
        let file_key = digest;

        let mut h_in = Vec::new();
        h_in.extend_from_slice(&PDF_PADDING);
        h_in.extend_from_slice(id0);
        let h = md5_digest(&h_in);
        let mut u_val = rc4_apply(&file_key, &h);
        for round in 1u8..=19 {
            let rk: Vec<u8> = file_key.iter().map(|&b| b ^ round).collect();
            u_val = rc4_apply(&rk, &u_val);
        }
        u_val.resize(32, 0);

        // Encrypt stream obj 4 gen 0
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(content, 6);
        let mut obj_seed = Vec::new();
        obj_seed.extend_from_slice(&file_key);
        obj_seed.extend_from_slice(&4u32.to_le_bytes()[..3]);
        obj_seed.extend_from_slice(&0u16.to_le_bytes());
        if use_aes {
            obj_seed.extend_from_slice(b"sAlT");
        }
        let obj_key = md5_digest(&obj_seed);
        let enc_stream = if use_aes {
            let iv = [0x11u8; 16];
            aes_cbc_encrypt_pkcs7(&obj_key, &iv, &compressed)
        } else {
            rc4_apply(&obj_key, &compressed)
        };

        let enc_dict = if use_aes {
            format!(
                "<< /Filter /Standard /V 4 /R 4 /Length 128 /P {p_i32} /O {} /U {} /CF << /StdCF << /CFM /AESV2 /Length 16 >> >> /StmF /StdCF /StrF /StdCF >>",
                hex_str(&o_bytes),
                hex_str(&u_val),
            )
        } else {
            format!(
                "<< /Filter /Standard /V 2 /R 3 /Length 128 /P {p_i32} /O {} /U {} >>",
                hex_str(&o_bytes),
                hex_str(&u_val),
            )
        };

        let trailer = format!(
            "trailer\n<< /Root 1 0 R /Encrypt 5 0 R /ID [{} {}] >>\n",
            hex_str(id0),
            hex_str(id0)
        );
        build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("/Filter /FlateDecode", &enc_stream)),
                (5, enc_dict.into_bytes()),
            ],
            &trailer,
        )
    }

    fn build_standard_r6_encrypted_pdf(user_pwd: &[u8], content: &[u8]) -> Vec<u8> {
        let file_key = [0x5Au8; 32];
        let val_salt = [0x10u8; 8];
        let key_salt = [0x20u8; 8];
        let u_hash = pdf_alg_2b(user_pwd, &val_salt, b"");
        let inter_key = pdf_alg_2b(user_pwd, &key_salt, b"");
        let ue = aes_256_cbc_encrypt_nopad(&inter_key, &[0u8; 16], &file_key);
        let mut u_bytes = Vec::with_capacity(48);
        u_bytes.extend_from_slice(&u_hash);
        u_bytes.extend_from_slice(&val_salt);
        u_bytes.extend_from_slice(&key_salt);

        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(content, 6);
        let iv = [0x33u8; 16];
        let enc_stream = aes_cbc_encrypt_pkcs7(&file_key, &iv, &compressed);

        let enc_dict = format!(
            "<< /Filter /Standard /V 5 /R 6 /Length 256 /P -4 /O {} /U {} /UE {} /CF << /StdCF << /CFM /AESV3 /Length 32 >> >> /StmF /StdCF /StrF /StdCF >>",
            hex_str(&[0x77u8; 48]),
            hex_str(&u_bytes),
            hex_str(&ue),
        );
        let trailer = "trailer\n<< /Root 1 0 R /Encrypt 5 0 R >>\n";
        build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("/Filter /FlateDecode", &enc_stream)),
                (5, enc_dict.into_bytes()),
            ],
            trailer,
        )
    }

    #[test]
    fn crypto_primitives_match_rfc1321_and_fips197_vectors() {
        assert_eq!(
            hex_str(&md5_digest(b"")),
            "<D41D8CD98F00B204E9800998ECF8427E>"
        );
        assert_eq!(
            hex_str(&md5_digest(b"abc")),
            "<900150983CD24FB0D6963F7D28E17F72>"
        );

        // FIPS-197 Appendix C.1 AES-128
        let key128 = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let pt = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let rk128 = aes_key_expand(&key128);
        let ct128 = aes_encrypt_block(&rk128, &pt);
        assert_eq!(hex_str(&ct128), "<69C4E0D86A7B0430D8CDB78070B4C55A>");
        assert_eq!(aes_decrypt_block(&rk128, &ct128), pt);

        // FIPS-197 Appendix C.3 AES-256
        let key256 = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let rk256 = aes_key_expand(&key256);
        let ct256 = aes_encrypt_block(&rk256, &pt);
        assert_eq!(hex_str(&ct256), "<8EA2B7CA516745BFEAFC49904B496089>");
        assert_eq!(aes_decrypt_block(&rk256, &ct256), pt);
    }

    #[test]
    fn decrypts_empty_password_rc4_aes128_aes256_and_refuses_user_password() {
        let content = b"BT /F1 11 Tf 50 700 Td (Amount paid USD 64.00) Tj ET\n";

        for pdf in [
            build_standard_r3_r4_encrypted_pdf(b"", false, content),
            build_standard_r3_r4_encrypted_pdf(b"", true, content),
            build_standard_r6_encrypted_pdf(b"", content),
        ] {
            let (pages, meta) = extract_pages_with_meta(&pdf).expect("empty password decrypt");
            assert!(meta.decrypted_empty_password);
            assert_eq!(pages, vec![(1, vec!["Amount paid USD 64.00".to_string()])]);
            let res = extract(&pdf);
            assert_eq!(res.status, "matched");
            assert_eq!(
                res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
                "64.00"
            );
        }

        // Real user-password PDFs MUST be honestly rejected as encrypted_pdf
        for locked in [
            build_standard_r3_r4_encrypted_pdf(b"secret123", false, content),
            build_standard_r3_r4_encrypted_pdf(b"secret123", true, content),
            build_standard_r6_encrypted_pdf(b"secret123", content),
        ] {
            assert_eq!(
                extract_pages_with_meta(&locked).unwrap_err(),
                "encrypted_pdf"
            );
            let res = extract(&locked);
            assert_eq!(res.status, "unsupported");
            assert_eq!(res.reason, Some("encrypted_pdf"));
        }
    }

    #[test]
    fn separates_two_column_chinese_fapiao_and_decodes_unigb_utf16_and_gbk() {
        // 1. 数电票 with /Encoding /UniGB-UTF16-H (no /ToUnicode!), 2-col 购买方 vs 销售方, and multi-col item table
        let stream = format!(
            "BT /F1 10 Tf\n\
             1 0 0 1 50 750 Tm {} Tj\n\
             1 0 0 1 320 750 Tm {} Tj\n\
             1 0 0 1 50 735 Tm {} Tj\n\
             1 0 0 1 320 735 Tm {} Tj\n\
             1 0 0 1 50 680 Tm {} Tj\n\
             1 0 0 1 280 680 Tm {} Tj\n\
             1 0 0 1 360 680 Tm {} Tj\n\
             1 0 0 1 440 680 Tm {} Tj\n\
             1 0 0 1 50 660 Tm {} Tj\n\
             1 0 0 1 280 660 Tm {} Tj\n\
             1 0 0 1 360 660 Tm {} Tj\n\
             1 0 0 1 440 660 Tm {} Tj\n\
             1 0 0 1 50 610 Tm [{} -300 {} -300 {} -300 {}] TJ\n\
             1 0 0 1 380 610 Tm {} Tj\n\
             ET\n",
            utf16be_raw_hex("购买方信息"),
            utf16be_raw_hex("销售方信息"),
            utf16be_raw_hex("名称：张三"),
            utf16be_raw_hex("名称：星澜算力科技有限公司"),
            utf16be_raw_hex("项目名称"),
            utf16be_raw_hex("数量"),
            utf16be_raw_hex("单价"),
            utf16be_raw_hex("金额"),
            utf16be_raw_hex("*信息技术服务*星澜云年卡"),
            utf16be_raw_hex("1"),
            utf16be_raw_hex("92.45"),
            utf16be_raw_hex("92.45"),
            utf16be_raw_hex("价"),
            utf16be_raw_hex("税"),
            utf16be_raw_hex("合"),
            utf16be_raw_hex("计"),
            utf16be_raw_hex("（小写）¥98.00"),
        );

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", stream.as_bytes())),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type0 /Encoding /UniGB-UTF16-H >>".to_vec(),
                ),
            ],
            "",
        );

        let (pages, meta) = extract_pages_with_meta(&pdf).expect("unigb fapiao");
        assert_eq!(meta.unmapped_glyph_runs, 0);
        let lines = &pages[0].1;
        // Left block emitted before right block — never glued as `名称：张三 名称：星澜算力科技有限公司`
        let pos_buyer = lines.iter().position(|l| l == "购买方信息").unwrap();
        let pos_buyer_name = lines.iter().position(|l| l == "名称：张三").unwrap();
        let pos_seller = lines.iter().position(|l| l == "销售方信息").unwrap();
        let pos_seller_name = lines
            .iter()
            .position(|l| l == "名称：星澜算力科技有限公司")
            .unwrap();
        assert!(
            pos_buyer < pos_buyer_name
                && pos_buyer_name < pos_seller
                && pos_seller < pos_seller_name
        );
        assert!(lines.iter().any(|l| l == "项目名称 | 数量 | 单价 | 金额"));
        assert!(lines
            .iter()
            .any(|l| l == "*信息技术服务*星澜云年卡 | 1 | 92.45 | 92.45"));
        // CJK kerning -300 kept `价税合计` intact without spurious spaces
        assert!(lines.iter().any(|l| l == "价税合计 （小写）¥98.00"));

        // 2. Classic /GBK-EUC-H font without /ToUnicode
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("开票日期：2026年03月15日");
        let gbk_stream = format!("BT /F1 10 Tf 50 700 Td {} Tj ET\n", hex_str(&gbk_bytes));
        let pdf_gbk = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", gbk_stream.as_bytes())),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type0 /Encoding /GBK-EUC-H >>".to_vec(),
                ),
            ],
            "",
        );
        let pages_gbk = extract_pages_for_redaction(&pdf_gbk).expect("gbk fapiao");
        assert_eq!(
            pages_gbk,
            vec![(1, vec!["开票日期：2026年03月15日".to_string()])]
        );
    }

    #[test]
    fn separates_two_column_unseen_saas_invoice_with_indirect_length_tj_and_watermark() {
        let content = b"BT /F1 36 Tf 0.707 0.707 -0.707 0.707 150 350 Tm (WATERMARK) Tj ET\n\
BT /F1 10 Tf\n\
1 0 0 1 40 740 Tm (Unseen Labs Inc.) Tj\n\
1 0 0 1 320 740 Tm (Bill to) Tj\n\
1 0 0 1 40 726 Tm (548 Market Street) Tj\n\
1 0 0 1 320 726 Tm (Alice Chen) Tj\n\
1 0 0 1 40 712 Tm (San Francisco, CA 94104) Tj\n\
1 0 0 1 320 712 Tm (alice@example.com) Tj\n\
1 0 0 1 40 650 Tm [(Description) -18000 (Qty) -4000 (Unit price) -4000 (Amount)] TJ\n\
1 0 0 1 40 634 Tm [(Pro Workspace Plan) -14000 (1) -4000 ($20.00) -4000 ($20.00)] TJ\n\
1 0 0 1 360 590 Tm (Amount paid) Tj 1 0 0 1 480 590 Tm ($20.00) Tj\n\
1 0 0 1 360 576 Tm (Amount due) Tj 1 0 0 1 480 576 Tm ($0.00) Tj\n\
ET\n";
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(content, 6);
        let mut s4 = b"<< /Filter /FlateDecode /Length 7 0 R >>\nstream\n".to_vec();
        s4.extend_from_slice(&compressed);
        s4.extend_from_slice(b"\nendstream");

        let pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, s4),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /FirstChar 32 /LastChar 122 /Widths [278 278 355 556 556 889 667 191 333 333 389 584 278 333 278 278 556 556 556 556 556 556 556 556 556 556 278 278 584 584 584 556 1015 667 667 722 722 667 611 778 722 278 500 667 556 833 722 778 667 778 722 667 611 722 667 944 667 667 611 278 278 278 469 556 333 556 556 500 556 556 278 556 556 222 222 500 222 833 556 556 556 556 333 500 278 556 500 722 500 500 500] >>"
                        .to_vec(),
                ),
                (7, format!("{}", compressed.len()).into_bytes()),
            ],
            "",
        );

        let (pages, _) = extract_pages_with_meta(&pdf).expect("saas 2col");
        let lines = &pages[0].1;
        assert!(!lines.iter().any(|l| l.contains("WATERMARK")));
        // Left sender block cleanly separated from right Bill to block
        let i_vendor = lines.iter().position(|l| l == "Unseen Labs Inc.").unwrap();
        let i_bill_to = lines.iter().position(|l| l == "Bill to").unwrap();
        let i_email = lines.iter().position(|l| l == "alice@example.com").unwrap();
        assert!(i_vendor < i_bill_to && i_bill_to < i_email);
        assert!(lines
            .iter()
            .any(|l| l == "Description | Qty | Unit price | Amount"));
        assert!(lines
            .iter()
            .any(|l| l == "Pro Workspace Plan | 1 | $20.00 | $20.00"));
        assert!(lines.iter().any(|l| l == "Amount paid $20.00"));
        assert!(lines.iter().any(|l| l == "Amount due $0.00"));
    }

    fn lzw_encode_msb(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut bit_buf: u64 = 0;
        let mut bit_count: u32 = 0;
        let push_code = |code: u16, bits: u32, out: &mut Vec<u8>, buf: &mut u64, cnt: &mut u32| {
            *buf = (*buf << bits) | u64::from(code);
            *cnt += bits;
            while *cnt >= 8 {
                *cnt -= 8;
                out.push(((*buf >> *cnt) & 0xff) as u8);
            }
        };
        let mut dict: BTreeMap<Vec<u8>, u16> = BTreeMap::new();
        for b in 0u8..=255 {
            dict.insert(vec![b], u16::from(b));
        }
        let mut next_code: u16 = 258;
        let mut code_size: u32 = 9;
        push_code(256, code_size, &mut out, &mut bit_buf, &mut bit_count);

        let mut cur = Vec::new();
        for &b in data {
            let mut cand = cur.clone();
            cand.push(b);
            if dict.contains_key(&cand) {
                cur = cand;
            } else {
                let code = dict[&cur];
                push_code(code, code_size, &mut out, &mut bit_buf, &mut bit_count);
                if next_code < 4096 {
                    dict.insert(cand, next_code);
                    next_code += 1;
                    if code_size < 12 && usize::from(next_code) == (1usize << code_size) {
                        code_size += 1;
                    }
                }
                cur = vec![b];
            }
        }
        if !cur.is_empty() {
            push_code(
                dict[&cur],
                code_size,
                &mut out,
                &mut bit_buf,
                &mut bit_count,
            );
        }
        push_code(257, code_size, &mut out, &mut bit_buf, &mut bit_count);
        if bit_count > 0 {
            out.push(((bit_buf << (8 - bit_count)) & 0xff) as u8);
        }
        out
    }

    #[test]
    fn decodes_lzw_bad_adler_flate_agl_variants_surrogate_cmap_and_incremental_root() {
        // 1. LZWDecode + BOM prefix + stream\r
        let lzw_payload = b"BT (Amount paid USD 33.50) Tj ET\n";
        let lzw_bytes = lzw_encode_msb(lzw_payload);
        let mut bom_lzw_pdf = b"\xEF\xBB\xBF%PDF-1.4\n".to_vec();
        bom_lzw_pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        bom_lzw_pdf
            .extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        bom_lzw_pdf.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\nendobj\n",
        );
        bom_lzw_pdf.extend_from_slice(
            format!(
                "4 0 obj\n<< /Filter /LZWDecode /Length {} >>\nstream\r",
                lzw_bytes.len()
            )
            .as_bytes(),
        );
        bom_lzw_pdf.extend_from_slice(&lzw_bytes);
        bom_lzw_pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF\n");
        let res = extract(&bom_lzw_pdf);
        assert_eq!(res.status, "matched");
        assert_eq!(
            res.candidates[res.adopt_amount_idx.unwrap()].value["amount_text"],
            "33.50"
        );

        // 2. Zlib stream with corrupted Adler-32 trailer still inflates via raw-deflate fallback
        let flate_payload = b"BT (Amount paid USD 19.25) Tj ET\n";
        let mut bad_adler = miniz_oxide::deflate::compress_to_vec_zlib(flate_payload, 6);
        let last = bad_adler.len() - 1;
        bad_adler[last] ^= 0xFF;
        let pdf_bad_adler = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("/Filter /FlateDecode", &bad_adler)),
            ],
            "",
        );
        let pages_adler = extract_pages_for_redaction(&pdf_bad_adler).expect("bad adler fallback");
        assert_eq!(
            pages_adler,
            vec![(1, vec!["Amount paid USD 19.25".to_string()])]
        );

        // 3. AGL .variant suffix (`zero.tnum`) + multi-unit `uni` + surrogate `beginbfrange`
        assert_eq!(glyph_name_to_str("zero.tnum").as_deref(), Some("0"));
        assert_eq!(glyph_name_to_str("dollar.osf").as_deref(), Some("$"));
        assert_eq!(glyph_name_to_str("uni4EF77A0E").as_deref(), Some("价税"));
        let surr_cmap = parse_cmap(
            b"begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfrange\n<0001> <0003> <D83DDE00>\nendbfrange\n",
        );
        assert_eq!(surr_cmap.lookup_2(0x0001).as_deref(), Some("\u{1F600}"));
        assert_eq!(surr_cmap.lookup_2(0x0003).as_deref(), Some("\u{1F602}"));

        // 4. Incremental update pointing trailer /Root to newer Catalog (higher obj num)
        let pdf_inc = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
                ),
                (4, stream_obj("", b"BT (Old Page) Tj ET")),
                (10, b"<< /Type /Catalog /Pages 11 0 R >>".to_vec()),
                (11, b"<< /Type /Pages /Kids [12 0 R] /Count 1 >>".to_vec()),
                (
                    12,
                    b"<< /Type /Page /Parent 11 0 R /Contents 13 0 R >>".to_vec(),
                ),
                (13, stream_obj("", b"BT (Updated Page) Tj ET")),
            ],
            "trailer\n<< /Root 10 0 R >>\n",
        );
        let pages_inc = extract_pages_for_redaction(&pdf_inc).expect("incremental root");
        assert_eq!(pages_inc, vec![(1, vec!["Updated Page".to_string()])]);
    }

    #[test]
    fn reports_scanned_pdf_and_unmapped_identity_h_honestly_and_strips_multipage_footers() {
        // 1. Scanned image-only PDF
        let scanned_pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", b"q 595 0 0 842 0 0 cm /Im0 Do Q")),
                (
                    5,
                    stream_obj("/Type /XObject /Subtype /Image /Width 1 /Height 1", b"\xff"),
                ),
            ],
            "",
        );
        let (pages_sc, meta_sc) = extract_pages_with_meta(&scanned_pdf).expect("scanned pdf");
        assert!(pages_sc[0].1.is_empty());
        assert!(meta_sc.has_image_xobjects);
        assert_eq!(meta_sc.extracted_chars, 0);
        assert_eq!(meta_sc.diagnostic_reason, Some("scanned_pdf_no_text"));

        // 2. Unmapped /Identity-H font without /ToUnicode emits NO Win-1252 mojibake
        let unmapped_pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (4, stream_obj("", b"BT /F1 10 Tf 50 700 Td <01A203B405C6> Tj ET")),
                (
                    5,
                    b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H >>".to_vec(),
                ),
            ],
            "",
        );
        let (pages_un, meta_un) = extract_pages_with_meta(&unmapped_pdf).expect("unmapped font");
        assert!(pages_un[0].1.is_empty());
        assert_eq!(meta_un.extracted_chars, 0);
        assert!(meta_un.unmapped_glyph_runs >= 3);
        assert_eq!(meta_un.diagnostic_reason, Some("unmapped_font_encoding"));

        // 3. Multi-page repeated header/footer stripped + non-fatal corrupt Form XObject skipped
        let mp_pdf = build_pdf_from_objects(
            &[
                (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
                (2, b"<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>".to_vec()),
                (
                    3,
                    b"<< /Type /Page /Parent 2 0 R /Resources << /XObject << /Bad 9 0 R >> >> /Contents 4 0 R >>"
                        .to_vec(),
                ),
                (
                    4,
                    stream_obj(
                        "",
                        b"/Bad Do\nBT /F1 10 Tf 1 0 0 1 40 780 Tm (Cloud Billing Statement) Tj 1 0 0 1 40 700 Tm (Invoice Total $124.50) Tj 1 0 0 1 40 40 Tm (Page 1 of 2) Tj ET",
                    ),
                ),
                (6, b"<< /Type /Page /Parent 2 0 R /Contents 7 0 R >>".to_vec()),
                (
                    7,
                    stream_obj(
                        "",
                        b"BT /F1 10 Tf 1 0 0 1 40 780 Tm (Cloud Billing Statement) Tj 1 0 0 1 40 700 Tm (Total for Compute $80.00) Tj 1 0 0 1 40 40 Tm (Page 2 of 2) Tj ET",
                    ),
                ),
                (
                    9,
                    stream_obj(
                        "/Type /XObject /Subtype /Form /Filter /FlateDecode",
                        b"NOT_VALID_ZLIB_BYTES",
                    ),
                ),
            ],
            "",
        );
        let (pages_mp, meta_mp) = extract_pages_with_meta(&mp_pdf).expect("multipage");
        assert_eq!(meta_mp.skipped_bad_xobjects, 1);
        assert_eq!(
            pages_mp[0].1,
            vec![
                "Cloud Billing Statement".to_string(),
                "Invoice Total $124.50".to_string()
            ]
        );
        assert_eq!(pages_mp[1].1, vec!["Total for Compute $80.00".to_string()]);
    }

    #[test]
    fn blocks_objstm_duplicate_offset_zip_bomb_and_bounds_xobject_dag() {
        // 1. ObjStm with duplicate 0-offsets must fail boundedly without OOM
        let mut header = String::new();
        for i in 100u32..1500 {
            header.push_str(&format!("{i} 0 "));
        }
        let first = header.len();
        let mut raw_objstm = header.into_bytes();
        raw_objstm.extend_from_slice(&vec![b'A'; 4096]);
        let comp = miniz_oxide::deflate::compress_to_vec_zlib(&raw_objstm, 6);
        let bomb_pdf = build_pdf_from_objects(
            &[(
                10,
                stream_obj(
                    &format!("/Type /ObjStm /N 1400 /First {first} /Filter /FlateDecode"),
                    &comp,
                ),
            )],
            "",
        );
        assert_eq!(
            extract_pages_with_meta(&bomb_pdf).unwrap_err(),
            "malformed_objstm"
        );

        // 2. 7-level Form XObject DAG (4^7 = 16,384 leaves) must stop at MAX_XOBJECT_INVOCATIONS
        let mut objs = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /Resources << /XObject << /F0 10 0 R >> >> /Contents 4 0 R >>"
                    .to_vec(),
            ),
            (4, stream_obj("", b"/F0 Do")),
        ];
        for lvl in 0u32..6 {
            let cur_id = 10 + lvl;
            let nxt_id = 11 + lvl;
            let body = format!("/F{nxt_id} Do /F{nxt_id} Do /F{nxt_id} Do /F{nxt_id} Do");
            objs.push((
                cur_id,
                stream_obj(
                    &format!("/Type /XObject /Subtype /Form /Resources << /XObject << /F{nxt_id} {nxt_id} 0 R >> >>"),
                    body.as_bytes(),
                ),
            ));
        }
        objs.push((
            16,
            stream_obj(
                "/Type /XObject /Subtype /Form",
                b"BT /F1 10 Tf 50 700 Td (OK) Tj ET",
            ),
        ));
        let dag_pdf = build_pdf_from_objects(&objs, "");
        let (pages_dag, _) = extract_pages_with_meta(&dag_pdf).expect("bounded dag");
        assert!(!pages_dag[0].1.is_empty());
    }

    #[test]
    fn glyph_name_to_str_handles_non_ascii_uni_names_without_panicking() {
        assert_eq!(glyph_name_to_str("uni0041").as_deref(), Some("A"));
        assert_eq!(glyph_name_to_str("uni00éA"), None);
        assert_eq!(glyph_name_to_str("uni中文12"), None);
    }
}
