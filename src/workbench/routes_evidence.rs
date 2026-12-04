use serde_json::json;

use crate::engine;

use super::helpers::map_engine_error;
use super::http::{content_disposition, HttpRequest, HttpResponse};
use super::state::{with_active, ActiveVault, ServerState};

pub(super) fn api_source_raw(
    req: &HttpRequest,
    state: &ServerState,
    source_id: &str,
) -> HttpResponse {
    let download = req
        .query
        .get("download")
        .is_some_and(|v| v == "1" || v == "true");
    with_active(state, |active| {
        match engine::read_source_bytes(&active.path, source_id, &active.auth()) {
            Ok((bytes, media_type, display_name)) => {
                let base_mime = media_type
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let (content_type, force_download, csp, body_bytes) = if download {
                    (
                        "application/octet-stream".to_string(),
                        true,
                        Some("sandbox; default-src 'none'"),
                        bytes,
                    )
                } else {
                    match base_mime.as_str() {
                        "text/html" => {
                            let body = if std::str::from_utf8(&bytes).is_err() {
                                engine::decode_html_bytes(&bytes, true)
                                    .map(|(decoded, _)| decoded.into_bytes())
                                    .unwrap_or(bytes)
                            } else {
                                bytes
                            };
                            (
                                "text/html; charset=utf-8".to_string(),
                                false,
                                Some("sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:"),
                                body,
                            )
                        }
                        "message/rfc822" | "multipart/related" => {
                            if let Some(parsed) = crate::mime::parse_email_or_mhtml(&bytes) {
                                if let Some(html_body) = parsed.html_body {
                                    (
                                        "text/html; charset=utf-8".to_string(),
                                        false,
                                        Some("sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:"),
                                        html_body.into_bytes(),
                                    )
                                } else {
                                    let mut text_out = String::new();
                                    if let Some(ref f) = parsed.headers.from {
                                        text_out.push_str(&format!("From: {f}\n"));
                                    }
                                    if let Some(ref s) = parsed.headers.subject {
                                        text_out.push_str(&format!("Subject: {s}\n"));
                                    }
                                    if let Some(ref d) = parsed.headers.date {
                                        text_out.push_str(&format!("Date: {d}\n"));
                                    }
                                    if !text_out.is_empty() {
                                        text_out.push('\n');
                                    }
                                    if let Some(tb) = parsed.text_body {
                                        text_out.push_str(&tb);
                                    }
                                    (
                                        "text/plain; charset=utf-8".to_string(),
                                        false,
                                        Some("sandbox; default-src 'none'"),
                                        text_out.into_bytes(),
                                    )
                                }
                            } else {
                                (
                                    "text/plain; charset=utf-8".to_string(),
                                    false,
                                    Some("sandbox; default-src 'none'"),
                                    bytes,
                                )
                            }
                        }
                        "text/plain" | "text/csv" => {
                            let body = if std::str::from_utf8(&bytes).is_err() {
                                let (decoded, _) =
                                    engine::csv_ingest::statement::decode_csv_bytes(&bytes);
                                decoded.into_bytes()
                            } else {
                                bytes
                            };
                            (
                                "text/plain; charset=utf-8".to_string(),
                                false,
                                Some("sandbox; default-src 'none'"),
                                body,
                            )
                        }
                        "application/pdf" => ("application/pdf".to_string(), false, None, bytes),
                        "image/png" | "image/jpeg" | "image/webp" | "image/bmp" | "image/gif" => {
                            (base_mime, false, Some("sandbox; default-src 'none'"), bytes)
                        }
                        // Disallow active or ambiguous types (e.g. image/svg+xml, application/xhtml+xml, js/xml) inline
                        _ => (
                            "application/octet-stream".to_string(),
                            true,
                            Some("sandbox; default-src 'none'"),
                            bytes,
                        ),
                    }
                };
                let mut resp = HttpResponse::ok_bytes(&content_type, body_bytes);
                if let Some(policy) = csp {
                    resp = resp.with_header("Content-Security-Policy", policy);
                }
                let disp = content_disposition(
                    if force_download {
                        "attachment"
                    } else {
                        "inline"
                    },
                    &display_name,
                );
                resp.with_header("Content-Disposition", disp)
            }
            Err(fail) => map_engine_error(&fail.into_report()),
        }
    })
}

pub(super) fn extract_source_text_tuple(
    active: &ActiveVault,
    source_id: &str,
) -> Result<(&'static str, String, String, String, Option<&'static str>), HttpResponse> {
    let (bytes, media_type, display_name) =
        engine::read_source_bytes(&active.path, source_id, &active.auth())
            .map_err(|fail| map_engine_error(&fail.into_report()))?;
    let lower = display_name.to_ascii_lowercase();
    let base_mt = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let (kind, text, extraction_reason): (&'static str, String, Option<&'static str>) = if base_mt
        == "application/pdf"
        || lower.ends_with(".pdf")
        || engine::has_pdf_magic(&bytes)
    {
        match crate::pdf_parse::extract_pages_with_meta(&bytes) {
            Ok((pages, meta)) => {
                let mut buf = String::new();
                let mut has_any_text = false;
                for (page_no, lines) in pages {
                    let non_empty: Vec<&str> = lines
                        .iter()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .collect();
                    if non_empty.is_empty() {
                        continue;
                    }
                    has_any_text = true;
                    buf.push_str(&format!("--- 第 {page_no} 页 ---\n"));
                    for line in non_empty {
                        buf.push_str(line);
                        buf.push('\n');
                    }
                }
                if !has_any_text || meta.extracted_chars == 0 {
                    if let Some(cached) =
                        engine::read_cached_ocr_text(&active.path, source_id, &active.auth())
                    {
                        ("pdf_ocr_text", cached, None)
                    } else if meta.unmapped_glyph_runs > 0 {
                        (
                            "pdf_empty",
                            "该 PDF 包含未映射的自定义字体编码，静态解析无法直接还原文字。原件已完整存证，请在左侧查看原版 PDF 并手动补录。".to_string(),
                            Some("unmapped_font_encoding"),
                        )
                    } else if meta.has_image_xobjects {
                        (
                            "pdf_empty",
                            "该 PDF 为图片扫描件，不包含可直接读取的文字层。原件已完整存证，您可直接在左侧查看原版 PDF 并手动补录金额与备注。".to_string(),
                            Some("scanned_pdf_no_text"),
                        )
                    } else {
                        (
                            "pdf_empty",
                            "该 PDF 未包含可提取的文本内容。原件已完整存证，您可直接在左侧查看原版 PDF 并手动补录。".to_string(),
                            Some("no_extractable_text"),
                        )
                    }
                } else {
                    ("pdf_text", buf, None)
                }
            }
            Err(reason) => {
                let msg = if reason == "encrypted_pdf" {
                    "该 PDF 设置了打开密码，无法自动提取文字。原件已完整存证，建议解密后重新导入或手动补录。".to_string()
                } else {
                    format!("无法静态提取文字（原因：{reason}），原件已完整存证。")
                };
                ("pdf_unsupported", msg, Some(reason))
            }
        }
    } else if matches!(base_mt.as_str(), "message/rfc822" | "multipart/related")
        || lower.ends_with(".eml")
        || lower.ends_with(".mhtml")
        || lower.ends_with(".mht")
        || crate::mime::looks_like_eml_or_mhtml(&bytes).is_some()
    {
        if let Some(parsed) = crate::mime::parse_email_or_mhtml(&bytes) {
            let mut out = String::new();
            if let Some(ref f) = parsed.headers.from {
                out.push_str(&format!("发件人：{f}\n"));
            }
            if let Some(ref t) = parsed.headers.to {
                out.push_str(&format!("收件人：{t}\n"));
            }
            if let Some(ref s) = parsed.headers.subject {
                out.push_str(&format!("主题：{s}\n"));
            }
            if let Some(ref d) = parsed.headers.date {
                out.push_str(&format!("日期：{d}\n"));
            }
            if !out.is_empty() {
                out.push_str("---\n");
            }
            if let Some(ref html_body) = parsed.html_body {
                let lines = crate::html_dom::extract_visible_text_lines(html_body);
                for l in lines {
                    out.push_str(&l);
                    out.push('\n');
                }
            } else if let Some(ref plain) = parsed.text_body {
                out.push_str(plain);
            }
            let preview: String = out.chars().take(16_000).collect();
            ("email_text", preview, None)
        } else {
            let (decoded, _) = engine::csv_ingest::statement::decode_csv_bytes(&bytes);
            ("email_text", decoded.chars().take(16_000).collect(), None)
        }
    } else if base_mt == engine::csv_ingest::XLSX_MEDIA_TYPE || lower.ends_with(".xlsx") {
        match engine::csv_ingest::xlsx::parse_xlsx_rows(&bytes) {
            Ok(rows) => {
                let mut out = String::from("[Excel 工作簿文本预览]\n");
                for row in rows.iter().take(200) {
                    out.push_str(&row.join("\t"));
                    out.push('\n');
                    if out.len() >= 16_000 {
                        break;
                    }
                }
                ("xlsx_text", out.chars().take(16_000).collect(), None)
            }
            Err(reason) => (
                "xlsx_unsupported",
                format!("无法读取工作簿文本（原因：{reason}），原件已完整存证。"),
                Some(reason),
            ),
        }
    } else if base_mt == "text/csv" || lower.ends_with(".csv") {
        let (decoded, enc) = engine::csv_ingest::statement::decode_csv_bytes(&bytes);
        let preview: String = decoded.chars().take(16_000).collect();
        (
            "csv_text",
            format!("[自动解码编码：{enc}]\n{preview}"),
            None,
        )
    } else if base_mt == "text/html" || lower.ends_with(".html") || lower.ends_with(".htm") {
        let decoded = engine::decode_html_bytes(&bytes, true)
            .map(|(s, _)| s)
            .unwrap_or_else(|| engine::csv_ingest::statement::decode_csv_bytes(&bytes).0);
        let lines = crate::html_dom::extract_visible_text_lines(&decoded);
        let joined = lines.join("\n");
        ("html_text", joined.chars().take(16_000).collect(), None)
    } else if matches!(base_mt.as_str(), "application/xml" | "text/xml")
        || lower.ends_with(".xml")
    {
        if let Some(fp) = engine::csv_ingest::xlsx::parse_fapiao_xml(&bytes) {
            let mut out = String::from("[数电票 XML 摘要]\n");
            if let Some(ref t) = fp.invoice_type {
                out.push_str(&format!("票种：{t}\n"));
            }
            if let Some(ref n) = fp.invoice_number {
                out.push_str(&format!("发票号码：{n}\n"));
            }
            if let Some(ref s) = fp.seller_name {
                out.push_str(&format!("销售方：{s}\n"));
            }
            if let Some(ref b) = fp.buyer_name {
                out.push_str(&format!("购买方：{b}\n"));
            }
            if !fp.item_names.is_empty() {
                out.push_str(&format!("项目：{}\n", fp.item_names.join("、")));
            }
            if let Some(ref a) = fp.amount_text {
                out.push_str(&format!(
                    "价税合计：{} {}{}\n",
                    fp.currency,
                    a,
                    if fp.is_credit_note {
                        "（红字/冲红发票）"
                    } else {
                        ""
                    }
                ));
            }
            if let Some(ref d) = fp.issue_date {
                out.push_str(&format!("开票日期：{d}\n"));
            }
            ("xml_text", out, None)
        } else {
            let (decoded, _) = engine::csv_ingest::statement::decode_csv_bytes(&bytes);
            ("xml_text", decoded.chars().take(16_000).collect(), None)
        }
    } else if base_mt.starts_with("image/") {
        if let Some(cached) =
            engine::read_cached_ocr_text(&active.path, source_id, &active.auth())
        {
            ("ocr_text", cached, None)
        } else if matches!(
            base_mt.as_str(),
            "image/png"
                | "image/jpeg"
                | "image/webp"
                | "image/bmp"
                | "image/gif"
                | "image/tiff"
        ) && crate::ocr::is_available()
        {
            match crate::ocr::ocr_image_bytes(&bytes) {
                Ok(outcome) if outcome.char_count() > 0 => (
                    "ocr_text",
                    outcome.joined_text().chars().take(16_000).collect(),
                    None,
                ),
                _ => ("image", String::new(), None),
            }
        } else {
            ("image", String::new(), None)
        }
    } else if base_mt == "text/plain" || lower.ends_with(".txt") {
        let (decoded, _) = engine::csv_ingest::statement::decode_csv_bytes(&bytes);
        ("plain_text", decoded.chars().take(16_000).collect(), None)
    } else if let Ok(s) = std::str::from_utf8(&bytes) {
        ("plain_text", s.chars().take(16_000).collect(), None)
    } else {
        (
            "binary",
            format!(
                "二进制原件（{} 字节），可点击上方按钮下载原件。",
                bytes.len()
            ),
            None,
        )
    };
    Ok((kind, media_type, display_name, text, extraction_reason))
}

pub(super) fn api_source_text(state: &ServerState, source_id: &str) -> HttpResponse {
    with_active(state, |active| match extract_source_text_tuple(active, source_id) {
        Ok((kind, media_type, display_name, text, extraction_reason)) => HttpResponse::json(
            200,
            json!({
                "ok": true,
                "kind": kind,
                "media_type": media_type,
                "display_name": display_name,
                "extraction_reason": extraction_reason,
                "text": text,
            }),
        ),
        Err(resp) => resp,
    })
}
