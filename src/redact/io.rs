use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use serde_json::json;

use crate::crypto::AuthInput;
use crate::engine::csv_ingest::{xlsx, XLSX_MEDIA_TYPE};
use crate::engine::html::{EML_MEDIA_TYPE, MHTML_MEDIA_TYPE};
use crate::engine::{hosted_facts_ok, open_readonly_unlocked, place_output, Place};
use crate::facts;
use crate::model::{io_fail, unseen_db, Fail, EXIT_INTEGRITY, EXIT_RECOVERY};
use crate::store;

use super::core::{reject, InputKind, LoadedInput, MAX_REDACT_BYTES};

pub(super) fn check_vault_output(vault: &Path, out: &Path) -> Result<(), Fail> {
    match place_output(vault, out) {
        Place::Create => Ok(()),
        Place::Inside => Err(reject("output_inside_vault")),
        Place::Unresolved(msg) => Err(reject("output_unresolved").extra("os_error", json!(msg))),
        Place::MissingParent => Err(reject("output_parent_missing")),
        Place::Exists => Err(reject("output_exists")),
    }
}

pub(super) fn check_external_output(out: &Path) -> Result<(), Fail> {
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(reject("output_parent_missing"));
    }
    match fs::symlink_metadata(out) {
        Ok(_) => Err(reject("output_exists")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(reject("output_unresolved").extra("os_error", json!(err.to_string()))),
    }
}

pub(super) fn load_external_source(path: &Path) -> Result<LoadedInput, Fail> {
    let meta = fs::metadata(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            reject("source_missing")
        } else {
            io_fail(err, "redact_stat")
        }
    })?;
    if !meta.is_file() {
        return Err(reject("source_not_a_file"));
    }
    if meta.len() == 0 {
        return Err(reject("empty_source"));
    }
    if meta.len() > MAX_REDACT_BYTES {
        return Err(reject("over_input_budget").extra("limit", json!(MAX_REDACT_BYTES)));
    }
    let file = File::open(path).map_err(|err| io_fail(err, "redact_read"))?;
    let mut bytes = Vec::new();
    file.take(MAX_REDACT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| io_fail(err, "redact_read"))?;
    if bytes.len() as u64 > MAX_REDACT_BYTES {
        return Err(reject("over_input_budget").extra("limit", json!(MAX_REDACT_BYTES)));
    }
    let media_type = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .and_then(|ext| match ext.as_str() {
            "pdf" => Some("application/pdf".to_string()),
            "html" | "htm" => Some("text/html".to_string()),
            "eml" => Some(EML_MEDIA_TYPE.to_string()),
            "mhtml" | "mht" => Some(MHTML_MEDIA_TYPE.to_string()),
            "xlsx" | "xls" => Some(XLSX_MEDIA_TYPE.to_string()),
            "xml" => Some("application/xml".to_string()),
            "csv" => Some("text/csv".to_string()),
            "txt" => Some("text/plain".to_string()),
            _ => None,
        });
    Ok(LoadedInput {
        bytes,
        media_type,
        input_mode: "external_file",
        source_id: None,
        vault_format: None,
        protection: None,
    })
}

pub(super) fn load_vault_source(
    vault: &Path,
    source_id: &str,
    auth: &AuthInput,
) -> Result<LoadedInput, Fail> {
    let (conn, version, protection, cipher) = open_readonly_unlocked(vault, auth)?;
    let source = store::source_by_id_with_cipher(&conn, source_id, &cipher)
        .map_err(|err| unseen_db(err, "source_lookup"))?
        .ok_or_else(|| reject("unknown_source"))?;
    let object = store::object_by_id_with_cipher(&conn, &source.object_id, &cipher)
        .map_err(|err| unseen_db(err, "object_lookup"))?
        .ok_or_else(|| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_row_missing")
                .extra("new_effect", json!(false))
        })?;
    let (obj_facts, payload) = facts::read_and_verify_object(
        vault,
        &object.object_id,
        Some(&object.relpath),
        &source.content_sha256,
        source.byte_length,
        &cipher,
    );
    hosted_facts_ok(&obj_facts)?;
    let Some(bytes) = payload else {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "hash_mismatch")
                .extra("new_effect", json!(false)),
        );
    };
    Ok(LoadedInput {
        bytes,
        media_type: Some(source.media_type),
        input_mode: "vault_source",
        source_id: Some(source.source_id),
        vault_format: Some(version),
        protection,
    })
}

pub(super) fn looks_like_binary_non_text(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"%PDF-")
    {
        return true;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    bytes.iter().take(4096).any(|&b| b == 0)
}

pub(super) fn detect_kind(bytes: &[u8], media_type: Option<&str>) -> InputKind {
    let mt_low = media_type.map(|m| m.to_ascii_lowercase());
    if bytes.starts_with(b"%PDF-")
        || mt_low
            .as_deref()
            .is_some_and(|m| m.starts_with("application/pdf"))
    {
        return InputKind::Pdf;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.contains("spreadsheetml") || m.contains("ms-excel"))
        || xlsx::has_ole2_signature(bytes)
    {
        return InputKind::Xlsx;
    }
    if xlsx::has_zip_signature(bytes) {
        let insp = xlsx::inspect_zip(bytes);
        if insp.kind == xlsx::ZipKind::XlsxWorkbook {
            return InputKind::Xlsx;
        }
    }
    if mt_low.as_deref().is_some_and(|m| {
        m.starts_with("message/rfc822")
            || m.starts_with("multipart/related")
            || m.contains("mimearchive")
    }) || crate::mime::looks_like_eml_or_mhtml(bytes).is_some()
    {
        return InputKind::Email;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.starts_with("text/html"))
    {
        return InputKind::Html;
    }
    if mt_low
        .as_deref()
        .is_some_and(|m| m.starts_with("application/xml") || m.starts_with("text/xml"))
    {
        return InputKind::Xml;
    }
    let decoded_probe: Option<Cow<'_, str>> = match std::str::from_utf8(bytes) {
        Ok(s) => Some(Cow::Borrowed(s.strip_prefix('\u{feff}').unwrap_or(s))),
        Err(_) => crate::html_dom::decode_html_bytes_general(bytes).map(|(s, _)| Cow::Owned(s)),
    };
    if let Some(text) = decoded_probe {
        let probe: String = text.trim_start().chars().take(512).collect();
        let lower = probe.to_ascii_lowercase();
        if (lower.starts_with("<?xml")
            && !lower.contains("<!doctype html")
            && !lower.contains("<html"))
            || probe.starts_with("<EInvoice")
            || probe.contains("<EInvoice")
            || probe.contains("<TaxSupervisionInfo")
        {
            return InputKind::Xml;
        }
        if lower.starts_with("<!doctype html")
            || lower.starts_with("<html")
            || lower.starts_with("<table")
            || lower.starts_with("<body")
            || lower.starts_with("<div")
            || lower.starts_with("<tr")
            || lower.starts_with("<p>")
            || lower.contains("<table")
            || lower.contains("<html")
        {
            return InputKind::Html;
        }
    }
    InputKind::Text
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    let mut file = match crate::platform::open_new_nofollow(path) {
        Ok(file) => file,
        Err(err)
            if err.kind() == io::ErrorKind::AlreadyExists
                || crate::platform::exclusive_create_refused(&err) =>
        {
            return Err(reject("output_exists"));
        }
        Err(err) => {
            return Err(Fail::new(EXIT_INTEGRITY, "IntegrityAlert", "io_error")
                .extra("during", json!("redact_write"))
                .extra("os_error", json!(err.to_string()))
                .extra("output_written", json!(false))
                .extra("read_only", json!(true)));
        }
    };
    if let Err(err) = file
        .write_all(bytes)
        .and_then(|_| file.flush())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(Fail::new(EXIT_INTEGRITY, "IntegrityAlert", "io_error")
            .extra("during", json!("redact_write"))
            .extra("os_error", json!(err.to_string()))
            .extra("output_written", json!(false))
            .extra("read_only", json!(true)));
    }
    Ok(())
}
