use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::crypto::{AuthInput, CryptoError, VaultCipher};
use crate::ids::{self, canonical_object_relpath, hex_encode, is_command_id, is_display_name};
use crate::journal::{self, Journal};
use crate::model::{
    apply_format_honesty, cipher_tamper_fail, db_fail, honesty, io_fail, unseen_db, Fail, Report,
    EXIT_NOT_PRESERVED, EXIT_OK, EXIT_RECOVERY, EXIT_REJECTED, EXIT_USAGE, NOT_PRESERVED,
    PRESERVED,
};
use crate::pdf_parse::{
    self, PdfExtraction, EXTRACTOR, EXTRACTOR_VERSION, JOIN, MAX_PDF_BYTES, NORMALIZATION,
    OFFSET_UNIT, RULES_VERSION,
};
use crate::store::{self, CommandRow, ObjectRow, OccurrenceRow, SourceRow};

pub const MEDIA_TYPE: &str = "application/pdf";
pub const ROLE: &str = "user_provided_pdf";

pub struct PdfRequest {
    pub vault: PathBuf,
    pub command_id: String,
    pub source: PathBuf,
    pub batch_id: Option<String>,
    pub auth: AuthInput,
    pub hooks: super::Hooks,
}

pub fn submit_pdf(req: PdfRequest) -> Report {
    match submit_inner(req) {
        Ok(body) => as_pdf(Report {
            code: EXIT_OK,
            body,
        }),
        Err(fail) => as_pdf(super::note_uncommitted(fail).into_report()),
    }
}

fn as_pdf(mut report: Report) -> Report {
    if let Some(map) = report.body.as_object_mut() {
        if map.get("slice").and_then(Value::as_str) != Some("M4-real") {
            map.insert("slice".into(), json!("T5-pdf"));
        }
    }
    report
}

fn submit_inner(req: PdfRequest) -> Result<Value, Fail> {
    if req.hooks.stop_at.is_some() || req.hooks.inject_point.is_some() {
        return Err(
            Fail::new(EXIT_USAGE, "Usage", "pdf_has_no_hook").extra("new_effect", json!(false))
        );
    }
    if !is_command_id(&req.command_id) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_command_id"));
    }
    if let Some(batch) = &req.batch_id {
        if !is_command_id(batch) {
            return Err(Fail::new(EXIT_USAGE, "Usage", "bad_batch_id"));
        }
    }
    let session = super::open_pdf_session(&req.vault, &req.auth)?;
    if let Some(existing) =
        store::command_with_cipher(&session.conn, &req.command_id, &session.cipher)
            .map_err(|err| unseen_db(err, "command_lookup"))?
    {
        return replay(&session, &req, &existing);
    }
    super::decide::reject_if_t3_command(&session.conn, &req.command_id, &session.cipher)?;
    let bytes = read_pdf(&req.source)?;
    let hash = sha256_bytes(&bytes);
    if let Some(source) = store::source_by_hash_with_cipher(
        &session.conn,
        session.vault_format,
        &hash,
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "source_lookup"))?
    {
        confirm_object(&session.root, &source, &session.cipher)?;
        return persist_reuse(&session, &req, &source, &hash);
    }

    let mut journal = start_journal(&session.root, &req, &session.cipher)?;
    let key = logical_key(&hash);
    journal.content_sha256 = Some(hash.clone());
    journal.byte_length = Some(bytes.len() as i64);
    journal.payload_fingerprint = Some(key.clone());
    journal.media_type = Some(MEDIA_TYPE.into());
    journal::write_with_cipher(&session.root, &journal, &session.cipher)?;

    let object = match place_object(&session, &bytes, &hash, &mut journal) {
        Ok(object) => object,
        Err(fail) => {
            abort_journal(
                &session.root,
                &mut journal,
                "object_not_placed",
                &session.cipher,
            )?;
            return Err(fail.extra("preservation", json!(NOT_PRESERVED)));
        }
    };
    journal.state = "object_ready".into();
    journal::write_with_cipher(&session.root, &journal, &session.cipher)?;

    let (extracted, hints, meta) = extract_for_session(&bytes, session.vault_format);
    let committed = match commit(
        &session,
        &req,
        &mut journal,
        &object,
        &hash,
        &key,
        &extracted,
        &hints,
        &meta,
    ) {
        Ok(body) => body,
        Err(fail) => {
            let _ = abort_journal(
                &session.root,
                &mut journal,
                "commit_failed",
                &session.cipher,
            );
            return Err(fail.extra("preservation", json!(NOT_PRESERVED)));
        }
    };

    journal.state = "committed".into();
    journal.reason = None;
    match journal::write_with_cipher(&session.root, &journal, &session.cipher) {
        Ok(()) => Ok(committed),
        Err(fail) => {
            let mut body = committed;
            if let Some(map) = body.as_object_mut() {
                map.insert("post_commit_io".into(), json!(true));
                map.insert("journal_label_update".into(), json!("failed"));
                map.insert("new_effect".into(), json!(true));
                map.insert("preservation".into(), json!(PRESERVED));
                if let Some(during) = fail.extra.get("during") {
                    map.insert("during".into(), during.clone());
                }
            }
            Ok(body)
        }
    }
}

fn read_pdf(path: &Path) -> Result<Vec<u8>, Fail> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) => {
            return Err(io_fail(err, "pdf_stat").extra("preservation", json!(NOT_PRESERVED)))
        }
    };
    if !meta.is_file() {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "source_not_a_file")
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    if meta.len() == 0 {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "empty_pdf")
            .extra("bytes_read", json!(0))
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    if meta.len() > MAX_PDF_BYTES {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "over_input_budget")
            .extra("bytes_read", json!(0))
            .extra("stat_size", json!(meta.len()))
            .extra("limit", json!(MAX_PDF_BYTES))
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    let file = File::open(path)
        .map_err(|err| io_fail(err, "pdf_read").extra("preservation", json!(NOT_PRESERVED)))?;
    let mut bytes = Vec::new();
    file.take(MAX_PDF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| io_fail(err, "pdf_read").extra("preservation", json!(NOT_PRESERVED)))?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "over_input_budget")
            .extra("bytes_read", json!(bytes.len()))
            .extra("limit", json!(MAX_PDF_BYTES))
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    if !pdf_parse::has_valid_pdf_envelope(&bytes) {
        return Err(Fail::new(EXIT_REJECTED, "Rejected", "invalid_pdf_header")
            .extra("bytes_read", json!(bytes.len()))
            .extra("preservation", json!(NOT_PRESERVED))
            .extra("new_effect", json!(false)));
    }
    Ok(bytes)
}

fn start_journal(root: &Path, req: &PdfRequest, cipher: &VaultCipher) -> Result<Journal, Fail> {
    let display = req
        .source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("source.pdf")
        .to_string();
    if !is_display_name(&display) {
        return Err(Fail::new(EXIT_USAGE, "Usage", "bad_display_name"));
    }
    let journal = Journal {
        command_id: req.command_id.clone(),
        kind: "pdf".into(),
        generation: 1,
        state: "started".into(),
        batch_id: Some(match &req.batch_id {
            Some(id) => id.clone(),
            None => ids::random_id("b_").map_err(|err| io_fail(err, "random"))?,
        }),
        display_name: Some(display),
        external_path: Some(req.source.display().to_string()),
        media_type: Some(MEDIA_TYPE.into()),
        occurrence_id: Some(ids::random_id("occ_").map_err(|err| io_fail(err, "random"))?),
        object_id: None,
        content_sha256: None,
        byte_length: None,
        payload_fingerprint: None,
        storage_reused: None,
        reason: None,
        marker_value: None,
        source_id: None,
    };
    journal::write_with_cipher(root, &journal, cipher)?;
    Ok(journal)
}

fn abort_journal(
    root: &Path,
    journal: &mut Journal,
    reason: &str,
    cipher: &VaultCipher,
) -> Result<(), Fail> {
    journal.state = "aborted".into();
    journal.reason = Some(reason.into());
    journal::write_with_cipher(root, journal, cipher)
}

fn place_object(
    session: &super::Session,
    bytes: &[u8],
    hash: &str,
    journal: &mut Journal,
) -> Result<ObjectRow, Fail> {
    if let Some(object) = store::object_by_hash_with_cipher(
        &session.conn,
        session.vault_format,
        hash,
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "object_lookup"))?
    {
        confirm_hosted(
            &session.root,
            &object,
            hash,
            bytes.len() as i64,
            &session.cipher,
        )?;
        journal.storage_reused = Some(true);
        journal.object_id = Some(object.object_id.clone());
        return Ok(object);
    }
    let object_id = ids::random_id("obj_").map_err(|err| io_fail(err, "random"))?;
    let staging = journal::staging_path(&session.root, &journal.command_id);
    let disk_bytes = session
        .cipher
        .encrypt_object_bytes(&object_id, bytes)
        .map_err(|err| cipher_tamper_fail(err, "encrypt_object"))?;
    crate::fsutil::atomic_write(&staging, &disk_bytes)
        .map_err(|err| io_fail(err, "write_staging"))?;
    let dest = session.root.join("objects").join(&object_id);
    if let Err(err) = fs::hard_link(&staging, &dest) {
        return Err(io_fail(err, "publish_object"));
    }
    crate::platform::sync_file(&dest).map_err(|err| io_fail(err, "object_fsync"))?;
    crate::fsutil::fsync_dir(dest.parent().unwrap_or(&session.root))
        .map_err(|err| io_fail(err, "object_dir_fsync"))?;
    let _ = fs::remove_file(&staging);
    journal.storage_reused = Some(false);
    journal.object_id = Some(object_id.clone());
    let relpath = canonical_object_relpath(&object_id).ok_or_else(|| {
        Fail::new(EXIT_REJECTED, "Rejected", "bad_object_id").extra("new_effect", json!(false))
    })?;
    Ok(ObjectRow {
        object_id,
        content_sha256: hash.into(),
        byte_length: bytes.len() as i64,
        relpath,
    })
}

fn confirm_object(root: &Path, source: &SourceRow, cipher: &VaultCipher) -> Result<(), Fail> {
    let object = ObjectRow {
        object_id: source.object_id.clone(),
        content_sha256: source.content_sha256.clone(),
        byte_length: source.byte_length,
        relpath: canonical_object_relpath(&source.object_id).unwrap_or_default(),
    };
    confirm_hosted(
        root,
        &object,
        &source.content_sha256,
        source.byte_length,
        cipher,
    )
}

fn confirm_hosted(
    root: &Path,
    object: &ObjectRow,
    hash: &str,
    len: i64,
    cipher: &VaultCipher,
) -> Result<(), Fail> {
    let path = root.join("objects").join(&object.object_id);
    let (actual_hash, actual_len) = match cipher.verify_object_file(&object.object_id, &path) {
        Ok(pair) => pair,
        Err(CryptoError::Io(err)) => {
            return Err(
                Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_unreadable")
                    .extra("during", json!("hash_object"))
                    .extra("os_error", json!(err.to_string()))
                    .extra("new_effect", json!(false)),
            );
        }
        Err(err) => return Err(cipher_tamper_fail(err, "hash_object")),
    };
    if actual_hash != hash || actual_len as i64 != len {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "object_mismatch")
                .extra("new_effect", json!(false)),
        );
    }
    Ok(())
}

fn persist_reuse(
    session: &super::Session,
    req: &PdfRequest,
    source: &SourceRow,
    hash: &str,
) -> Result<Value, Fail> {
    let key = logical_key(hash);
    let mut journal = start_journal(&session.root, req, &session.cipher)?;
    journal.content_sha256 = Some(hash.to_string());
    journal.byte_length = Some(source.byte_length);
    journal.payload_fingerprint = Some(key.clone());
    journal.object_id = Some(source.object_id.clone());
    journal.source_id = Some(source.source_id.clone());
    journal.storage_reused = Some(true);
    journal.media_type = Some(source.media_type.clone());
    journal::write_with_cipher(&session.root, &journal, &session.cipher)?;

    let result = (|| -> Result<Value, Fail> {
        let tx = session
            .conn
            .unchecked_transaction()
            .map_err(|err| db_fail(err, "begin"))?;
        if store::command_with_cipher(&tx, &req.command_id, &session.cipher)
            .map_err(|err| db_fail(err, "command_recheck"))?
            .is_some()
        {
            return Err(
                Fail::new(EXIT_REJECTED, "Rejected", "command_kind_conflict")
                    .extra("new_effect", json!(false))
                    .extra("facts_created", json!(false)),
            );
        }
        super::decide::reject_if_t3_command(&tx, &req.command_id, &session.cipher)?;
        let current =
            store::source_by_hash_with_cipher(&tx, session.vault_format, hash, &session.cipher)
                .map_err(|err| db_fail(err, "source_recheck"))?;
        let Some(current) = current else {
            return Err(
                Fail::new(EXIT_RECOVERY, "RecoveryRequired", "source_missing")
                    .extra("new_effect", json!(false))
                    .extra("facts_created", json!(false)),
            );
        };
        if current.source_id != source.source_id || current.object_id != source.object_id {
            return Err(
                Fail::new(EXIT_RECOVERY, "RecoveryRequired", "source_missing")
                    .extra("new_effect", json!(false))
                    .extra("facts_created", json!(false)),
            );
        }
        let occurrence_id = journal.occurrence_id.clone().ok_or_else(|| {
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "occurrence_missing")
                .extra("new_effect", json!(false))
                .extra("facts_created", json!(false))
        })?;
        store::insert_occurrence_with_cipher(
            &tx,
            &OccurrenceRow {
                occurrence_id,
                source_id: source.source_id.clone(),
                command_id: req.command_id.clone(),
                batch_id: journal.batch_id.clone().unwrap_or_default(),
                display_name: journal
                    .display_name
                    .clone()
                    .unwrap_or_else(|| "source.pdf".into()),
                external_path: journal.external_path.clone(),
                storage_reused: true,
                recorded_at: super::now_ms(),
            },
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "insert_occurrence"))?;

        let mut body = reuse_body(session, req, source, hash, &key);
        let encoded = serde_json::to_string(&body)
            .map_err(|_| Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "result_encode"))?;
        store::insert_command_with_cipher(
            &tx,
            &CommandRow {
                command_id: req.command_id.clone(),
                kind: "pdf".into(),
                payload_fingerprint: key.clone(),
                result_json: encoded.clone(),
                outcome: "AlreadyPreserved".into(),
            },
            super::now_ms(),
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "insert_command"))?;
        let canonical = pdf_canonical(hash, &key, "reused");
        super::decide::insert_receipt(&tx, &req.command_id, &canonical, &encoded, &session.cipher)?;
        tx.commit().map_err(|err| db_fail(err, "commit"))?;
        if let Some(map) = body.as_object_mut() {
            map.insert("db_committed".into(), json!(true));
        }
        Ok(body)
    })();

    match result {
        Ok(body) => {
            journal.state = "committed".into();
            journal.reason = None;
            match journal::write_with_cipher(&session.root, &journal, &session.cipher) {
                Ok(()) => Ok(body),
                Err(fail) => {
                    let mut body = body;
                    if let Some(map) = body.as_object_mut() {
                        map.insert("post_commit_io".into(), json!(true));
                        map.insert("journal_label_update".into(), json!("failed"));
                        map.insert("new_effect".into(), json!(false));
                        map.insert("facts_created".into(), json!(false));
                        map.insert("preservation".into(), json!(PRESERVED));
                        if let Some(during) = fail.extra.get("during") {
                            map.insert("during".into(), during.clone());
                        }
                    }
                    Ok(body)
                }
            }
        }
        Err(fail) => {
            let _ = abort_journal(
                &session.root,
                &mut journal,
                "reuse_not_committed",
                &session.cipher,
            );
            Err(fail.extra("facts_created", json!(false)))
        }
    }
}

fn reuse_body(
    session: &super::Session,
    req: &PdfRequest,
    source: &SourceRow,
    hash: &str,
    key: &str,
) -> Value {
    let mut body = honesty("AlreadyPreserved");
    body.insert("new_effect".into(), json!(false));
    body.insert("facts_created".into(), json!(false));
    body.insert("preservation".into(), json!(PRESERVED));
    body.insert("object_intact".into(), json!(true));
    body.insert("content_identity".into(), json!("same_bytes"));
    body.insert("command_id".into(), json!(req.command_id));
    body.insert("source_id".into(), json!(source.source_id));
    body.insert("object_id".into(), json!(source.object_id));
    body.insert("content_sha256".into(), json!(hash));
    body.insert("byte_length".into(), json!(source.byte_length));
    body.insert("media_type".into(), json!(source.media_type));
    body.insert("logical_key".into(), json!(key));
    body.insert("ocr".into(), json!("not_available"));
    if session.vault_format >= 6 {
        body.insert("slice".into(), json!("M4-real"));
        apply_format_honesty(&mut body, session.vault_format, session.protection);
    }
    Value::Object(body)
}

fn replay(
    session: &super::Session,
    req: &PdfRequest,
    existing: &CommandRow,
) -> Result<Value, Fail> {
    if existing.kind != "pdf" {
        return Err(
            Fail::new(EXIT_REJECTED, "Rejected", "command_kind_conflict")
                .extra("new_effect", json!(false)),
        );
    }
    let mut body: Value = serde_json::from_str(&existing.result_json).map_err(|_| {
        Fail::new(EXIT_RECOVERY, "RecoveryRequired", "result_unreadable")
            .extra("new_effect", json!(false))
    })?;
    let hash = body
        .get("content_sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let object_id = body
        .get("object_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !hash.is_empty() {
        let object = ObjectRow {
            object_id,
            content_sha256: hash.clone(),
            byte_length: body.get("byte_length").and_then(Value::as_i64).unwrap_or(0),
            relpath: String::new(),
        };
        confirm_hosted(
            &session.root,
            &object,
            &hash,
            object.byte_length,
            &session.cipher,
        )?;
    }
    let Some(map) = body.as_object_mut() else {
        return Err(
            Fail::new(EXIT_RECOVERY, "RecoveryRequired", "result_unreadable")
                .extra("new_effect", json!(false)),
        );
    };
    map.insert("new_effect".into(), json!(false));
    map.insert("command_id".into(), json!(req.command_id));
    match crate::fsutil::sha256_file(&req.source) {
        Ok((actual_hash, _)) if actual_hash == hash => {
            map.insert("payload_matches".into(), json!(true));
            map.insert("external_reread".into(), json!(true));
        }
        Ok(_) => {
            return Err(Fail::new(EXIT_REJECTED, "Rejected", "payload_conflict")
                .extra("new_effect", json!(false))
                .extra("preservation", json!(PRESERVED))
                .extra("payload_matches", json!(false))
                .extra("external_reread", json!(true))
                .extra("content_sha256", json!(hash)));
        }
        Err(_) => {
            map.insert("payload_matches".into(), Value::Null);
            map.insert("external_reread".into(), json!(false));
        }
    }
    Ok(body)
}

fn extract_for_session(
    bytes: &[u8],
    vault_format: i64,
) -> (
    PdfExtraction,
    crate::real_extract::ExtractedHints,
    pdf_parse::PdfExtractionMeta,
) {
    if vault_format < 6 {
        return (
            pdf_parse::extract(bytes),
            crate::real_extract::ExtractedHints::default(),
            pdf_parse::PdfExtractionMeta::default(),
        );
    }
    let (mut strict, pages_res) = pdf_parse::extract_strict_and_pages_with_meta(bytes);
    let (mut real, mut meta) = match pages_res {
        Ok((pages, mut meta)) => {
            let mut real = crate::real_extract::extract_real_pdf_from_pages(pages);
            if meta.extracted_chars == 0
                && (meta.has_image_xobjects || meta.unmapped_glyph_runs > 0)
                && crate::ocr::is_available()
            {
                if let Ok((ocr_pages, ocr_lang)) =
                    crate::ocr::ocr_scanned_pdf_bytes(bytes, crate::ocr::DEFAULT_MAX_OCR_PDF_PAGES)
                {
                    let ocr_chars: usize = ocr_pages
                        .iter()
                        .flat_map(|(_, ls)| ls.iter())
                        .map(|l| l.chars().count())
                        .sum();
                    if ocr_chars > 0 {
                        let ocr_joined: String = ocr_pages
                            .iter()
                            .map(|(p, ls)| format!("--- 第 {p} 页 (OCR) ---\n{}", ls.join("\n")))
                            .collect::<Vec<_>>()
                            .join("\n\n")
                            .chars()
                            .take(16_000)
                            .collect();
                        let ocr_real = crate::real_extract::extract_real_pdf_from_pages(ocr_pages);
                        let ocr_found_fact = ocr_real.adopt_amount_idx.is_some()
                            || ocr_real.adopt_period_idx.is_some()
                            || !ocr_real.candidates.is_empty();
                        meta.ocr_used = true;
                        meta.ocr_language = Some(ocr_lang);
                        meta.ocr_text = Some(ocr_joined);
                        // For unmapped custom-font PDFs, only override the honest
                        // `unmapped_font_encoding` refusal when OCR actually matched facts/candidates.
                        if ocr_found_fact || meta.unmapped_glyph_runs == 0 {
                            real = ocr_real;
                            meta.extracted_chars = ocr_chars;
                        }
                    }
                }
            }
            (real, meta)
        }
        Err(reason) => {
            let m = pdf_parse::PdfExtractionMeta {
                diagnostic_reason: Some(reason),
                ..Default::default()
            };
            (
                crate::real_extract::RealBillExtraction {
                    status: "unsupported",
                    reason: Some(reason),
                    page_count: 0,
                    candidates: Vec::new(),
                    adopt_amount_idx: None,
                    adopt_period_idx: None,
                    hints: crate::real_extract::ExtractedHints::default(),
                },
                m,
            )
        }
    };
    let hints = std::mem::take(&mut real.hints);

    let convert_real = |real: crate::real_extract::RealBillExtraction| PdfExtraction {
        status: real.status,
        reason: real.reason,
        page_count: real.page_count,
        candidates: real
            .candidates
            .into_iter()
            .map(|c| pdf_parse::PdfCandidate {
                kind: c.kind,
                usable: c.usable,
                excerpt: c.excerpt,
                value: c.value,
                locator: c.locator,
            })
            .collect(),
        adopt_amount_idx: real.adopt_amount_idx,
        adopt_period_idx: real.adopt_period_idx,
    };

    // Never let `strict` hide a real-world conflict or an explicit credit-note / unpaid-order refusal
    let real_refuses_paid = real.adopt_amount_idx.is_none()
        && real.candidates.iter().any(|c| {
            matches!(
                c.kind.as_str(),
                "credit_note_total" | "unjudged_order_total"
            )
        });
    if real.status == "conflict" || real_refuses_paid {
        meta.diagnostic_reason = real.reason;
        return (convert_real(real), hints, meta);
    }

    if strict.status == "conflict" {
        meta.diagnostic_reason = strict.reason;
        return (strict, hints, meta);
    }
    let strict_has_amt = strict.adopt_amount_idx.is_some();
    let strict_has_per = strict.adopt_period_idx.is_some();
    if strict_has_amt || strict_has_per {
        if !strict_has_amt {
            if let Some(idx) = real.adopt_amount_idx {
                let c = &real.candidates[idx];
                strict.adopt_amount_idx = Some(strict.candidates.len());
                strict.candidates.push(pdf_parse::PdfCandidate {
                    kind: c.kind.clone(),
                    usable: true,
                    excerpt: c.excerpt.clone(),
                    value: c.value.clone(),
                    locator: c.locator.clone(),
                });
                strict.status = "matched";
                strict.reason = None;
            }
        }
        if !strict_has_per {
            if let Some(idx) = real.adopt_period_idx {
                let c = &real.candidates[idx];
                strict.adopt_period_idx = Some(strict.candidates.len());
                strict.candidates.push(pdf_parse::PdfCandidate {
                    kind: c.kind.clone(),
                    usable: true,
                    excerpt: c.excerpt.clone(),
                    value: c.value.clone(),
                    locator: c.locator.clone(),
                });
                strict.status = "matched";
                strict.reason = None;
            }
        }
        return (strict, hints, meta);
    }
    if real.adopt_amount_idx.is_some()
        || real.adopt_period_idx.is_some()
        || !real.candidates.is_empty()
    {
        return (convert_real(real), hints, meta);
    }

    if real.status == "unsupported" {
        return (convert_real(real), hints, meta);
    }

    // Honest diagnostic reason when nothing matched in Format 6
    if meta.extracted_chars == 0 {
        let (status, reason) = if meta.unmapped_glyph_runs > 0 {
            ("unsupported", Some("unmapped_font_encoding"))
        } else if meta.has_image_xobjects {
            ("no_match", Some("scanned_pdf_no_text"))
        } else {
            ("no_match", Some("no_extractable_text"))
        };
        meta.diagnostic_reason = reason;
        return (
            PdfExtraction {
                status,
                reason,
                page_count: meta.page_count,
                candidates: Vec::new(),
                adopt_amount_idx: None,
                adopt_period_idx: None,
            },
            hints,
            meta,
        );
    }

    meta.diagnostic_reason = Some("no_matching_lines");
    (
        PdfExtraction {
            status: "no_match",
            reason: Some("no_matching_lines"),
            page_count: meta.page_count,
            candidates: Vec::new(),
            adopt_amount_idx: None,
            adopt_period_idx: None,
        },
        hints,
        meta,
    )
}

#[allow(clippy::too_many_arguments)]
fn commit(
    session: &super::Session,
    req: &PdfRequest,
    journal: &mut Journal,
    object: &ObjectRow,
    hash: &str,
    key: &str,
    extracted: &PdfExtraction,
    hints: &crate::real_extract::ExtractedHints,
    meta: &pdf_parse::PdfExtractionMeta,
) -> Result<Value, Fail> {
    let tx = session
        .conn
        .unchecked_transaction()
        .map_err(|err| db_fail(err, "begin"))?;
    if store::object_by_hash_with_cipher(&tx, session.vault_format, hash, &session.cipher)
        .map_err(|err| db_fail(err, "object_recheck"))?
        .is_none()
    {
        store::insert_object_with_cipher(&tx, session.vault_format, object, &session.cipher)
            .map_err(|err| db_fail(err, "insert_object"))?;
    }
    let source_id = ids::random_id("src_").map_err(|err| io_fail(err, "random"))?;
    store::insert_source_with_cipher(
        &tx,
        session.vault_format,
        &SourceRow {
            source_id: source_id.clone(),
            object_id: object.object_id.clone(),
            content_sha256: hash.into(),
            byte_length: object.byte_length,
            media_type: MEDIA_TYPE.into(),
            user_marker: None,
        },
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "insert_source"))?;
    let occurrence_id = journal
        .occurrence_id
        .clone()
        .ok_or_else(|| Fail::new(EXIT_RECOVERY, "RecoveryRequired", "occurrence_missing"))?;
    store::insert_occurrence_with_cipher(
        &tx,
        &OccurrenceRow {
            occurrence_id,
            source_id: source_id.clone(),
            command_id: req.command_id.clone(),
            batch_id: journal.batch_id.clone().unwrap_or_default(),
            display_name: journal
                .display_name
                .clone()
                .unwrap_or_else(|| "source.pdf".into()),
            external_path: journal.external_path.clone(),
            storage_reused: journal.storage_reused.unwrap_or(false),
            recorded_at: super::now_ms(),
        },
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "insert_occurrence"))?;

    let source_version_id = ids::random_id("sv_").map_err(|err| io_fail(err, "random"))?;
    let stored_sv_hash = session
        .cipher
        .encrypt_field(
            "source_versions",
            &source_version_id,
            "content_sha256",
            hash,
        )
        .map_err(|err| cipher_tamper_fail(err, "encrypt_version"))?;
    tx.execute(
        "INSERT INTO source_versions(source_version_id, source_id, object_id, content_sha256, byte_length, media_type, role, eml) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
        params![
            source_version_id,
            source_id,
            object.object_id,
            stored_sv_hash,
            object.byte_length,
            MEDIA_TYPE,
            ROLE
        ],
    )
    .map_err(|err| db_fail(err, "insert_version"))?;

    let run_id = ids::random_id("run_").map_err(|err| io_fail(err, "random"))?;
    let attempt_id = ids::random_id("att_").map_err(|err| io_fail(err, "random"))?;
    let stored_logical_key = session.cipher.dedup_key("logical_key", key);
    tx.execute(
        "INSERT INTO extraction_runs(run_id, logical_key, source_version_id, source_id, extractor, extractor_version, normalization, join_version, rules_version, config_json, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'succeeded')",
        params![
            run_id,
            stored_logical_key,
            source_version_id,
            source_id,
            EXTRACTOR,
            EXTRACTOR_VERSION,
            NORMALIZATION,
            JOIN,
            RULES_VERSION,
            config_json().to_string(),
        ],
    )
    .map_err(|err| db_fail(err, "insert_run"))?;
    let detail_plain = if session.vault_format >= 6 {
        let mut detail_obj = json!({
            "extraction": extracted.status,
            "reason": extracted.reason,
            "page_count": extracted.page_count,
            "extracted_chars": meta.extracted_chars,
            "has_image_xobjects": meta.has_image_xobjects,
            "unmapped_glyph_runs": meta.unmapped_glyph_runs,
            "decrypted_empty_password": meta.decrypted_empty_password,
            "skipped_bad_xobjects": meta.skipped_bad_xobjects
        });
        if meta.ocr_used {
            if let Some(map) = detail_obj.as_object_mut() {
                map.insert("ocr_used".into(), json!(true));
                map.insert("ocr_engine".into(), json!("windows-winrt-ocr"));
                if let Some(ref lang) = meta.ocr_language {
                    map.insert("ocr_language".into(), json!(lang));
                }
                if let Some(ref txt) = meta.ocr_text {
                    map.insert("ocr_text".into(), json!(txt));
                }
            }
        }
        if let Some(ref promo) = hints.promo_schedule {
            if let Some(map) = detail_obj.as_object_mut() {
                map.insert("promo_schedule".into(), promo.to_json());
            }
        }
        detail_obj.to_string()
    } else {
        json!({
            "extraction": extracted.status,
            "reason": extracted.reason,
            "page_count": extracted.page_count
        })
        .to_string()
    };
    let detail_stored = session
        .cipher
        .encrypt_field(
            "extraction_attempts",
            &attempt_id,
            "detail_json",
            &detail_plain,
        )
        .map_err(|err| cipher_tamper_fail(err, "encrypt_attempt"))?;
    tx.execute(
        "INSERT INTO extraction_attempts(attempt_id, run_id, attempt_no, command_id, status, published, detail_json) VALUES (?1, ?2, 1, ?3, 'succeeded', 1, ?4)",
        params![attempt_id, run_id, req.command_id, detail_stored],
    )
    .map_err(|err| db_fail(err, "insert_attempt"))?;

    let mut candidate_ids = Vec::new();
    for (ordinal, cand) in extracted.candidates.iter().enumerate() {
        let candidate_id = ids::random_id("cand_").map_err(|err| io_fail(err, "random"))?;
        let mut locator = cand.locator.clone();
        if let Some(map) = locator.as_object_mut() {
            map.insert("source_version_id".into(), json!(source_version_id));
            map.insert("content_sha256".into(), json!(hash));
        }
        let enc_excerpt = session
            .cipher
            .encrypt_field("candidates", &candidate_id, "excerpt", &cand.excerpt)
            .map_err(|err| cipher_tamper_fail(err, "encrypt_candidate"))?;
        let enc_value = session
            .cipher
            .encrypt_field(
                "candidates",
                &candidate_id,
                "value_json",
                &Value::Object(cand.value.clone()).to_string(),
            )
            .map_err(|err| cipher_tamper_fail(err, "encrypt_candidate"))?;
        let enc_locator = session
            .cipher
            .encrypt_field(
                "candidates",
                &candidate_id,
                "locator_json",
                &locator.to_string(),
            )
            .map_err(|err| cipher_tamper_fail(err, "encrypt_candidate"))?;
        tx.execute(
            "INSERT INTO candidates(candidate_id, run_id, attempt_id, source_version_id, ordinal, kind, usable, excerpt, value_json, locator_json, adopted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            params![
                candidate_id,
                run_id,
                attempt_id,
                source_version_id,
                ordinal as i64,
                cand.kind,
                if cand.usable { 1 } else { 0 },
                enc_excerpt,
                enc_value,
                enc_locator
            ],
        )
        .map_err(|err| db_fail(err, "insert_candidate"))?;
        candidate_ids.push(candidate_id);
    }

    let mut drafts = Vec::new();
    if let Some(idx) = extracted.adopt_amount_idx {
        drafts.push(super::decide::StatedDraft {
            candidate_id: &candidate_ids[idx],
            kind: &extracted.candidates[idx].kind,
            value: &extracted.candidates[idx].value,
        });
    }
    if let Some(idx) = extracted.adopt_period_idx {
        drafts.push(super::decide::StatedDraft {
            candidate_id: &candidate_ids[idx],
            kind: &extracted.candidates[idx].kind,
            value: &extracted.candidates[idx].value,
        });
    }
    let adopted = super::decide::adopt_statements(
        &tx,
        &req.command_id,
        &source_id,
        &source_version_id,
        &run_id,
        RULES_VERSION,
        &drafts,
        &session.cipher,
    )?;

    if session.vault_format >= 6 {
        store::seed_annotation_hints_with_cipher(
            &tx,
            &source_id,
            hints,
            super::now_ms(),
            &session.cipher,
        )
        .map_err(|err| db_fail(err, "seed_annotation"))?;
    }

    let mut body = receipt(
        session,
        req,
        journal,
        &source_id,
        &source_version_id,
        &object.object_id,
        hash,
        key,
        &run_id,
        extracted,
        &candidate_ids,
        &adopted,
    );
    let encoded = serde_json::to_string(&body)
        .map_err(|_| Fail::new(EXIT_NOT_PRESERVED, "NotPreserved", "result_encode"))?;
    store::insert_command_with_cipher(
        &tx,
        &CommandRow {
            command_id: req.command_id.clone(),
            kind: "pdf".into(),
            payload_fingerprint: key.into(),
            result_json: encoded.clone(),
            outcome: "Committed".into(),
        },
        super::now_ms(),
        &session.cipher,
    )
    .map_err(|err| db_fail(err, "insert_command"))?;
    let canonical = pdf_canonical(hash, key, extracted.status);
    super::decide::insert_receipt(&tx, &req.command_id, &canonical, &encoded, &session.cipher)?;
    tx.commit().map_err(|err| db_fail(err, "commit"))?;
    if let Some(map) = body.as_object_mut() {
        map.insert("db_committed".into(), json!(true));
    }
    Ok(body)
}

#[allow(clippy::too_many_arguments)]
fn receipt(
    session: &super::Session,
    req: &PdfRequest,
    journal: &Journal,
    source_id: &str,
    source_version_id: &str,
    object_id: &str,
    hash: &str,
    key: &str,
    run_id: &str,
    extracted: &PdfExtraction,
    candidate_ids: &[String],
    adopted: &[super::decide::Adopted],
) -> Value {
    let mut body = honesty("Committed");
    body.insert("new_effect".into(), json!(true));
    body.insert("preservation".into(), json!(PRESERVED));
    body.insert("arrangement".into(), json!("not_arranged"));
    body.insert("searchability".into(), json!("not_searchable"));
    body.insert("command_id".into(), json!(req.command_id));
    body.insert("batch_id".into(), json!(journal.batch_id));
    body.insert("source_id".into(), json!(source_id));
    body.insert("source_version_id".into(), json!(source_version_id));
    body.insert("object_id".into(), json!(object_id));
    body.insert("content_sha256".into(), json!(hash));
    body.insert("hash_alg".into(), json!("sha256"));
    body.insert("byte_length".into(), json!(journal.byte_length));
    body.insert("media_type".into(), json!(MEDIA_TYPE));
    body.insert("role".into(), json!(ROLE));
    body.insert("run_id".into(), json!(run_id));
    body.insert("logical_key".into(), json!(key));
    body.insert("extraction".into(), json!(extracted.status));
    body.insert("extraction_reason".into(), json!(extracted.reason));
    body.insert("page_count".into(), json!(extracted.page_count));
    body.insert("candidates_published".into(), json!(true));
    body.insert("candidate_ids".into(), json!(candidate_ids));
    body.insert(
        "facts".into(),
        Value::Array(
            adopted
                .iter()
                .map(|row| {
                    json!({
                        "fact_id": row.fact_id,
                        "decision_id": row.decision_id,
                        "candidate_id": row.candidate_id,
                        "fact_type": row.fact_type,
                        "revision": 1
                    })
                })
                .collect(),
        ),
    );
    body.insert("payment_verified".into(), json!(false));
    body.insert("ocr".into(), json!("not_available"));
    body.insert("network".into(), json!(false));
    body.insert("mailbox".into(), json!(false));
    body.insert("clipboard".into(), json!(false));
    if session.vault_format >= 6 {
        body.insert("slice".into(), json!("M4-real"));
        apply_format_honesty(&mut body, session.vault_format, session.protection);
    }
    Value::Object(body)
}

fn config_json() -> Value {
    json!({
        "extractor": EXTRACTOR,
        "extractor_version": EXTRACTOR_VERSION,
        "normalization": NORMALIZATION,
        "join": JOIN,
        "rules_version": RULES_VERSION,
        "media_type": MEDIA_TYPE,
        "role": ROLE,
        "offset_unit": OFFSET_UNIT,
        "max_pdf_bytes": MAX_PDF_BYTES,
        "flate_decoder": "miniz_oxide",
        "flate_decoder_version": "0.8.8",
        "ocr": "not_available"
    })
}

fn logical_key(content_sha256: &str) -> String {
    let parts = [
        EXTRACTOR,
        EXTRACTOR_VERSION,
        NORMALIZATION,
        JOIN,
        RULES_VERSION,
        MEDIA_TYPE,
        ROLE,
        OFFSET_UNIT,
        &MAX_PDF_BYTES.to_string(),
        content_sha256,
    ];
    let mut hasher = Sha256::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            hasher.update([0xff]);
        }
        hasher.update(part.as_bytes());
    }
    hex_encode(&hasher.finalize())
}

fn pdf_canonical(hash: &str, logical_key: &str, status: &str) -> String {
    format!(
        "{}\npdf\ncontent_sha256={hash}\nmedia_type={MEDIA_TYPE}\nrules_version={RULES_VERSION}\nlogical_key={logical_key}\nstatus={status}\n",
        super::decide::PAYLOAD_VERSION
    )
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_pdf(objs: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"%PDF-1.5\n".to_vec();
        for (num, body) in objs {
            out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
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

    fn utf16be_raw_hex(text: &str) -> String {
        let mut s = String::from("<");
        for u in text.encode_utf16() {
            s.push_str(&format!("{u:04X}"));
        }
        s.push('>');
        s
    }

    #[test]
    fn format6_extract_for_session_handles_fapiao_saas_scanned_unmapped_and_refusals() {
        // 1. Two-column Chinese 数电票 via /UniGB-UTF16-H (no /ToUnicode)
        let fapiao_stream = format!(
            "BT /F1 10 Tf\n\
             1 0 0 1 180 790 Tm {} Tj\n\
             1 0 0 1 400 775 Tm {} Tj\n\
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
             1 0 0 1 50 630 Tm {} Tj\n\
             1 0 0 1 360 630 Tm {} Tj\n\
             1 0 0 1 440 630 Tm {} Tj\n\
             1 0 0 1 50 605 Tm {} Tj\n\
             1 0 0 1 380 605 Tm {} Tj\n\
             ET\n",
            utf16be_raw_hex("电子发票（普通发票）"),
            utf16be_raw_hex("开票日期：2026年03月15日"),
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
            utf16be_raw_hex("合计"),
            utf16be_raw_hex("¥92.45"),
            utf16be_raw_hex("¥5.55"),
            utf16be_raw_hex("价税合计（大写）玖拾捌圆整"),
            utf16be_raw_hex("（小写）¥98.00"),
        );
        let fapiao_pdf = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                    .to_vec(),
            ),
            (4, stream_obj("", fapiao_stream.as_bytes())),
            (
                5,
                b"<< /Type /Font /Subtype /Type0 /Encoding /UniGB-UTF16-H >>".to_vec(),
            ),
        ]);
        let (ext, hints, meta) = extract_for_session(&fapiao_pdf, 6);
        assert_eq!(ext.status, "matched");
        let amt = &ext.candidates[ext.adopt_amount_idx.unwrap()];
        assert_eq!(amt.value["currency"], "CNY");
        assert_eq!(amt.value["amount_text"], "98.00");
        assert_eq!(hints.bill_date.as_deref(), Some("2026-03-15"));
        assert_eq!(hints.vendor.as_deref(), Some("星澜算力科技有限公司"));
        assert_eq!(hints.plan_name.as_deref(), Some("*信息技术服务*星澜云年卡"));
        assert_eq!(meta.unmapped_glyph_runs, 0);

        // 1b. Two-column unseen SaaS PDF (sender vs Bill to, $0.00 amount due vs $20.00 paid, watermark)
        let saas_stream = b"BT /F1 16 Tf 1 0 0 1 50 780 Tm (Receipt) Tj\n\
            /F1 10 Tf\n\
            1 0 0 1 50 755 Tm (Invoice number: NS-2026-0042) Tj\n\
            1 0 0 1 50 740 Tm (Date paid: March 1, 2026) Tj\n\
            1 0 0 1 50 710 Tm (From) Tj\n\
            1 0 0 1 320 710 Tm (Bill to) Tj\n\
            1 0 0 1 50 695 Tm (Northstar Compute Labs) Tj\n\
            1 0 0 1 320 695 Tm (Alex Chen) Tj\n\
            1 0 0 1 50 680 Tm (billing@northstar.example) Tj\n\
            1 0 0 1 320 680 Tm (alex@example.test) Tj\n\
            1 0 0 1 50 630 Tm (Description) Tj\n\
            1 0 0 1 320 630 Tm (Qty) Tj\n\
            1 0 0 1 390 630 Tm (Unit price) Tj\n\
            1 0 0 1 480 630 Tm (Amount) Tj\n\
            1 0 0 1 50 610 Tm (Compute Pro Plan) Tj\n\
            1 0 0 1 320 610 Tm (1) Tj\n\
            1 0 0 1 390 610 Tm ($20.00) Tj\n\
            1 0 0 1 480 610 Tm ($20.00) Tj\n\
            1 0 0 1 50 595 Tm (Mar 1 - Apr 1, 2026) Tj\n\
            1 0 0 1 360 560 Tm (Amount due) Tj\n\
            1 0 0 1 480 560 Tm ($0.00) Tj\n\
            1 0 0 1 360 542 Tm (Amount paid) Tj\n\
            1 0 0 1 480 542 Tm ($20.00) Tj\n\
            0.7 0.7 -0.7 0.7 200 400 Tm (PAID WATERMARK) Tj\n\
            ET\n";
        let saas_pdf = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
            ),
            (4, stream_obj("", saas_stream)),
        ]);
        let (ext_saas, hints_saas, meta_saas) = extract_for_session(&saas_pdf, 6);
        assert_eq!(ext_saas.status, "matched");
        let amt_saas = &ext_saas.candidates[ext_saas.adopt_amount_idx.unwrap()];
        assert_eq!(amt_saas.value["currency"], "USD");
        assert_eq!(amt_saas.value["amount_text"], "20.00");
        assert_eq!(hints_saas.bill_date.as_deref(), Some("2026-03-01"));
        assert_eq!(hints_saas.vendor.as_deref(), Some("Northstar Compute Labs"));
        assert_eq!(
            hints_saas.account_label.as_deref(),
            Some("alex@example.test")
        );
        assert!(meta_saas.extracted_chars > 0);

        // 2. Scanned image-only PDF -> honest `scanned_pdf_no_text`
        let scanned = build_pdf(&[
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
        ]);
        let (ext_sc, _, meta_sc) = extract_for_session(&scanned, 6);
        assert_eq!(ext_sc.status, "no_match");
        assert_eq!(ext_sc.reason, Some("scanned_pdf_no_text"));
        assert!(ext_sc.adopt_amount_idx.is_none());
        assert!(meta_sc.has_image_xobjects);

        // 3. Unmapped /Identity-H PDF -> honest `unmapped_font_encoding`
        let unmapped = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
                    .to_vec(),
            ),
            (4, stream_obj("", b"BT /F1 10 Tf 50 700 Td <01A203B4> Tj ET")),
            (
                5,
                b"<< /Type /Font /Subtype /Type0 /Encoding /Identity-H >>".to_vec(),
            ),
        ]);
        let (ext_un, _, meta_un) = extract_for_session(&unmapped, 6);
        assert_eq!(ext_un.status, "unsupported");
        assert_eq!(ext_un.reason, Some("unmapped_font_encoding"));
        assert!(meta_un.unmapped_glyph_runs > 0);

        // 4. Strict period + conflicting real amounts MUST NOT hide real conflict
        let conflict_pdf = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec()),
            (
                4,
                stream_obj(
                    "",
                    b"BT (Service period: 2026-01-01 through 2026-01-31) Tj T* (Amount paid: $20.00) Tj T* (Total paid: $25.00) Tj ET",
                ),
            ),
        ]);
        let (ext_cf, _, _) = extract_for_session(&conflict_pdf, 6);
        assert_eq!(ext_cf.status, "conflict");
        assert!(ext_cf.adopt_amount_idx.is_none());

        // 5. Strict period + credit note total MUST NOT hide refusal
        let credit_pdf = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec()),
            (
                4,
                stream_obj(
                    "",
                    b"BT (Credit Note) Tj T* (Service period: 2026-01-01 through 2026-01-31) Tj T* (Amount paid: $20.00) Tj ET",
                ),
            ),
        ]);
        let (ext_cn, _, _) = extract_for_session(&credit_pdf, 6);
        assert!(ext_cn.adopt_amount_idx.is_none());
        assert!(ext_cn
            .candidates
            .iter()
            .any(|c| c.kind == "credit_note_total"));

        // 6. Readable non-bill text PDF -> `no_matching_lines` (not `no_extractable_text`)
        let plain_pdf = build_pdf(&[
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
            ),
            (
                4,
                stream_obj(
                    "",
                    b"BT /F1 10 Tf 50 700 Td (Meeting notes for Tuesday) Tj ET",
                ),
            ),
        ]);
        let (ext_pl, _, meta_pl) = extract_for_session(&plain_pdf, 6);
        assert_eq!(ext_pl.status, "no_match");
        assert_eq!(ext_pl.reason, Some("no_matching_lines"));
        assert!(meta_pl.extracted_chars > 0);
    }
}
