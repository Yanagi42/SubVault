//! Deterministic, local-only redacted template exporter (`subvault redact`).
//!
//! Produces a human-inspectable UTF-8 template with PII, credentials, URLs,
//! emails, IDs, dates, monetary values, and user-specified `--redact-term`
//! strings replaced by stable numbered placeholders while preserving layout
//! structure (HTML tables/tags, CSV columns, billing labels, currency symbols).
//!
//! PDFs are converted through static text extraction (`pdf_parse`), so raw PDF
//! binary dictionaries, XMP metadata, and embedded streams are never emitted.
//! Stdout JSON reports counts and output line numbers only — never raw PII.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::crypto::AuthInput;
use crate::ids::is_prefixed_id;
use crate::model::{honesty, Fail, Report, EXIT_OK, EXIT_REJECTED, EXIT_USAGE};

mod core;
mod formats;
mod html;
mod identifiers;
mod io;
mod patterns;
mod preview;

use self::core::{InputKind, LoadedInput, RedactionCounts, Redactor, REDACTION_RULES_VERSION};
use self::formats::{redact_email, redact_pdf, redact_plain_text, redact_xlsx, redact_xml};
use self::html::redact_html;
use self::preview::build_redacted_preview_html;

pub struct RedactRequest {
    pub source: Option<PathBuf>,
    pub vault: Option<PathBuf>,
    pub source_id: Option<String>,
    pub out: PathBuf,
    pub redact_terms: Vec<String>,
    pub auth: AuthInput,
}

pub fn redact_template(req: RedactRequest) -> Report {
    match redact_inner(req) {
        Ok(report) => report,
        Err(fail) => fail.into_report(),
    }
}

/// Redacts a vaulted source entirely in memory without creating plaintext files in `%TEMP%`/`/tmp`.
pub(crate) fn redact_vault_source_in_memory(
    vault: &Path,
    source_id: &str,
    redact_terms: Vec<String>,
    auth: &AuthInput,
) -> Report {
    match redact_vault_source_in_memory_inner(vault, source_id, redact_terms, auth) {
        Ok(report) => report,
        Err(fail) => fail.into_report(),
    }
}

struct RedactedPayload {
    kind: InputKind,
    final_output: String,
    shifted_lines: Vec<usize>,
    counts: RedactionCounts,
}

fn redact_loaded(loaded: &LoadedInput, redact_terms: Vec<String>) -> Result<RedactedPayload, Fail> {
    let kind = io::detect_kind(&loaded.bytes, loaded.media_type.as_deref());
    let mut redactor = Redactor::new(redact_terms);
    let (body_text, redacted_lines) = match kind {
        InputKind::Pdf => redact_pdf(&loaded.bytes, &mut redactor)?,
        InputKind::Html => {
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let decoded = if allow_non_utf8 {
                crate::html_dom::decode_html_bytes_general(&loaded.bytes)
            } else {
                crate::engine::html::decode_html_bytes(&loaded.bytes, false)
            };
            let (text, _) = decoded.ok_or_else(|| {
                Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                    .extra("read_only", json!(true))
                    .extra("output_written", json!(false))
            })?;
            redact_html(&text, &mut redactor)
        }
        InputKind::Email => redact_email(&loaded.bytes, &mut redactor)?,
        InputKind::Xlsx => redact_xlsx(&loaded.bytes, &mut redactor)?,
        InputKind::Xml => redact_xml(&loaded.bytes, &mut redactor)?,
        InputKind::Text => {
            let is_csv = loaded
                .media_type
                .as_deref()
                .is_some_and(|m| m.to_ascii_lowercase().starts_with("text/csv"));
            let allow_non_utf8 = loaded.vault_format.is_none_or(|v| v >= 6);
            let text: Cow<'_, str> = match std::str::from_utf8(&loaded.bytes) {
                Ok(s) => Cow::Borrowed(s.strip_prefix('\u{feff}').unwrap_or(s)),
                Err(_) if is_csv => {
                    if io::looks_like_binary_non_text(&loaded.bytes) {
                        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                            .extra("read_only", json!(true))
                            .extra("output_written", json!(false)));
                    }
                    let (decoded, _) =
                        crate::engine::csv_ingest::statement::decode_csv_bytes(&loaded.bytes);
                    Cow::Owned(decoded)
                }
                Err(_) if allow_non_utf8 => {
                    let Some((decoded, _)) =
                        crate::html_dom::decode_html_bytes_general(&loaded.bytes)
                    else {
                        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                            .extra("read_only", json!(true))
                            .extra("output_written", json!(false)));
                    };
                    Cow::Owned(decoded)
                }
                Err(_) => {
                    return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_utf8")
                        .extra("read_only", json!(true))
                        .extra("output_written", json!(false)));
                }
            };
            redact_plain_text(&text, &mut redactor)
        }
    };
    let (header, header_lines) = format_header(kind);
    let final_output = format!("{header}{body_text}");
    let shifted_lines: Vec<usize> = redacted_lines
        .into_iter()
        .map(|ln| ln + header_lines)
        .collect();
    Ok(RedactedPayload {
        kind,
        final_output,
        shifted_lines,
        counts: redactor.counts,
    })
}

fn redaction_report_body(
    loaded: &LoadedInput,
    payload: &RedactedPayload,
) -> serde_json::Map<String, Value> {
    let total_redactions = payload.counts.total_redactions();
    let mut body = honesty("Redacted");
    body.insert("slice".into(), json!("M4-real"));
    body.insert("read_only".into(), json!(true));
    body.insert("new_effect".into(), json!(false));
    body.insert("input_mode".into(), json!(loaded.input_mode));
    body.insert("input_kind".into(), json!(payload.kind.as_str()));
    body.insert("redaction_rules".into(), json!(REDACTION_RULES_VERSION));
    body.insert("manual_review_required".into(), json!(true));
    body.insert(
        "counts".into(),
        json!({
            "custom_terms": payload.counts.custom_terms,
            "header_fields": payload.counts.header_fields,
            "emails": payload.counts.emails,
            "urls_and_ips": payload.counts.urls_and_ips,
            "identifiers": payload.counts.identifiers,
            "amounts": payload.counts.amounts,
            "dates": payload.counts.dates,
            "stripped_scripts": payload.counts.stripped_scripts,
            "stripped_styles": payload.counts.stripped_styles,
            "stripped_comments": payload.counts.stripped_comments,
            "total_redactions": total_redactions,
        }),
    );
    body.insert("redacted_lines".into(), json!(payload.shifted_lines));
    if let Some(ref sid) = loaded.source_id {
        body.insert("source_id".into(), json!(sid));
    }
    if let Some(version) = loaded.vault_format {
        body.insert("vault_format".into(), json!(version));
        crate::model::apply_format_honesty(&mut body, version, loaded.protection);
    } else {
        body.insert("synthetic_only".into(), json!(false));
    }
    body
}

fn redact_vault_source_in_memory_inner(
    vault: &Path,
    source_id: &str,
    redact_terms: Vec<String>,
    auth: &AuthInput,
) -> Result<Report, Fail> {
    for term in &redact_terms {
        if term.trim().is_empty() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "empty_redact_term"));
        }
    }
    if !is_prefixed_id(source_id, "src_") {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
    }
    let loaded = io::load_vault_source(vault, source_id, auth)?;
    let preview_terms = redact_terms.clone();
    let payload = redact_loaded(&loaded, redact_terms)?;
    let preview_html = build_redacted_preview_html(&loaded, payload.kind, &preview_terms);
    let mut body = redaction_report_body(&loaded, &payload);
    body.insert(
        "total_redactions".into(),
        json!(payload.counts.total_redactions()),
    );
    body.insert("redacted_text".into(), json!(payload.final_output));
    if let Some(html) = preview_html {
        body.insert("preview_html".into(), json!(html));
    }
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn redact_inner(req: RedactRequest) -> Result<Report, Fail> {
    for term in &req.redact_terms {
        if term.trim().is_empty() {
            return Err(Fail::new(EXIT_USAGE, "Usage", "empty_redact_term"));
        }
    }
    let loaded = match (&req.source, &req.vault, &req.source_id) {
        (Some(source), None, None) => {
            io::check_external_output(&req.out)?;
            io::load_external_source(source)?
        }
        (None, Some(vault), Some(source_id)) => {
            if !is_prefixed_id(source_id, "src_") {
                return Err(Fail::new(EXIT_USAGE, "Usage", "bad_id"));
            }
            io::check_vault_output(vault, &req.out)?;
            io::load_vault_source(vault, source_id, &req.auth)?
        }
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return Err(Fail::new(EXIT_USAGE, "Usage", "redact_conflicting_inputs"));
        }
        _ => {
            return Err(Fail::new(EXIT_USAGE, "Usage", "redact_required_flags"));
        }
    };

    let payload = redact_loaded(&loaded, req.redact_terms)?;
    io::write_new(&req.out, payload.final_output.as_bytes())?;

    let mut body = redaction_report_body(&loaded, &payload);
    body.insert("output".into(), json!(req.out.display().to_string()));
    body.insert("output_written".into(), json!(true));
    Ok(Report {
        code: EXIT_OK,
        body: Value::Object(body),
    })
}

fn format_header(kind: InputKind) -> (String, usize) {
    match kind {
        InputKind::Html => (
            "<!--\n=== SUBVAULT REDACTED TEMPLATE — REVIEW MANUALLY BEFORE SHARING ===\ninput_kind: html\nredaction_rules: redact-template-1\nwarning: Automated redaction is best-effort. Manually inspect every line before sharing.\n=== END HEADER ===\n-->\n".to_string(),
            7,
        ),
        InputKind::Pdf
        | InputKind::Email
        | InputKind::Xlsx
        | InputKind::Xml
        | InputKind::Text => (
            format!(
                "=== SUBVAULT REDACTED TEMPLATE — REVIEW MANUALLY BEFORE SHARING ===\n# input_kind: {}\n# redaction_rules: {REDACTION_RULES_VERSION}\n# warning: Automated redaction is best-effort. Manually inspect every line before sharing.\n=== END HEADER ===\n",
                kind.as_str()
            ),
            5,
        ),
    }
}

#[cfg(test)]
mod tests;
