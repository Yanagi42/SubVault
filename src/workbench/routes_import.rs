use std::fs;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::{json, Value};

use crate::engine::{self, Hooks};
use crate::ids;
use crate::model::EXIT_OK;

use super::helpers::{
    guess_media_type, map_engine_error, normalize_user_amount, sanitize_filename, PrivateTempDir,
    WORKBENCH_ACTOR_ID,
};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::state::{with_active, ActiveVault, ServerState};

const MAX_ZIP_IMPORT_ENTRIES: usize = 50;

fn import_single_bytes(
    active: &ActiveVault,
    filename: &str,
    bytes: &[u8],
    batch_id: Option<String>,
) -> Result<Value, HttpResponse> {
    if bytes.is_empty() {
        return Err(HttpResponse::error(400, "empty_file", "空文件无法导入"));
    }
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(HttpResponse::error(
            413,
            "file_too_large",
            "单个文件不能超过 8 MiB",
        ));
    }

    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".xls") || engine::csv_ingest::xlsx::has_ole2_signature(bytes) {
        return Err(HttpResponse::error(
            400,
            "encrypted_or_legacy_xls",
            "这是旧版 .xls 或带密码保护的 Excel 文件，请先用 Excel/WPS 另存为无密码的 .xlsx 或 .csv 后再导入",
        ));
    }

    let is_xlsx_ext = lower.ends_with(".xlsx");
    let is_xlsx_zip = !is_xlsx_ext
        && engine::csv_ingest::xlsx::has_zip_signature(bytes)
        && engine::csv_ingest::xlsx::inspect_zip(bytes).kind
            == engine::csv_ingest::xlsx::ZipKind::XlsxWorkbook;

    let tmp_guard = PrivateTempDir::create("wb").map_err(|err| {
        HttpResponse::error(500, "temp_failed", &format!("临时目录创建失败：{err}"))
    })?;
    let temp_file = tmp_guard.path().join(filename);
    if let Err(err) = fs::write(&temp_file, bytes) {
        return Err(HttpResponse::error(
            500,
            "temp_write_failed",
            &format!("写入失败：{err}"),
        ));
    }

    let cmd_id = ids::random_id("wb_").unwrap_or_else(|_| "wb_import".into());
    let auth = active.auth();

    let report = if is_xlsx_ext || is_xlsx_zip {
        engine::submit_xlsx(engine::CsvRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".pdf") || engine::has_pdf_magic(bytes) {
        engine::submit_pdf(engine::PdfRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".eml")
        || lower.ends_with(".mhtml")
        || lower.ends_with(".mht")
        || crate::mime::looks_like_eml_or_mhtml(bytes).is_some()
    {
        engine::submit_email(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        engine::submit_html(engine::HtmlRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".csv") {
        engine::submit_csv(engine::CsvRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".xml") {
        engine::submit_fapiao_xml(engine::RealTextRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else if lower.ends_with(".txt") {
        engine::submit_real_text(engine::RealTextRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            source: temp_file.clone(),
            batch_id,
            auth: auth.clone(),
            hooks: Hooks::default(),
        })
    } else {
        let media_type = guess_media_type(&lower, bytes);
        let req = engine::ImportRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            batch_id,
            media_type: media_type.to_string(),
            source: temp_file.clone(),
            display_name: Some(filename.to_string()),
            auth: auth.clone(),
            hooks: Hooks::default(),
        };
        if matches!(
            media_type,
            "image/png"
                | "image/jpeg"
                | "image/webp"
                | "image/bmp"
                | "image/gif"
                | "image/tiff"
        ) {
            engine::submit_real_image(req)
        } else {
            engine::import_file(req)
        }
    };

    drop(tmp_guard);

    if report.code != EXIT_OK {
        return Err(map_engine_error(&report));
    }

    let reused = report.body["storage_reused"].as_bool().unwrap_or(false)
        || report.body["source_reused"].as_bool().unwrap_or(false)
        || report.body["outcome"].as_str() == Some("AlreadyPreserved");
    let source_id = report.body["source_id"].as_str().map(str::to_string);
    let outdated_rules = if reused {
        source_id
            .as_deref()
            .is_some_and(|sid| engine::is_source_rules_outdated(&active.path, sid, &auth))
    } else {
        false
    };

    Ok(json!({
        "ok": true,
        "filename": filename,
        "source_id": source_id,
        "reused": reused,
        "outdated_rules": outdated_rules,
        "result": report.body,
    }))
}

pub(super) fn api_import_file(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let raw_name = body["filename"].as_str().unwrap_or("bill.bin").trim();
    let filename = sanitize_filename(raw_name);
    let content_b64 = body["content_base64"].as_str().unwrap_or("");
    let bytes = match B64.decode(content_b64) {
        Ok(b) => b,
        Err(_) => return HttpResponse::error(400, "bad_base64", "文件内容解码失败"),
    };
    if bytes.is_empty() {
        return HttpResponse::error(400, "empty_file", "空文件无法导入");
    }
    if bytes.len() > 8 * 1024 * 1024 {
        return HttpResponse::error(413, "file_too_large", "单个文件不能超过 8 MiB");
    }
    let batch_id = body["batch_id"]
        .as_str()
        .filter(|s| ids::is_command_id(s))
        .map(str::to_string);

    with_active(state, |active| {
        let lower = filename.to_ascii_lowercase();
        let looks_zip = lower.ends_with(".zip")
            || (!lower.ends_with(".xlsx") && engine::csv_ingest::xlsx::has_zip_signature(&bytes));
        if looks_zip {
            let insp = engine::csv_ingest::xlsx::inspect_zip(&bytes);
            match insp.kind {
                engine::csv_ingest::xlsx::ZipKind::XlsxWorkbook => {
                    return match import_single_bytes(active, &filename, &bytes, batch_id) {
                        Ok(val) => HttpResponse::json(200, val),
                        Err(resp) => resp,
                    };
                }
                engine::csv_ingest::xlsx::ZipKind::EncryptedArchive => {
                    return HttpResponse::error(
                        400,
                        "encrypted_zip",
                        "这是加密压缩包（如支付宝/微信导出的带密码 .zip），请先输入密码解压出其中的 .csv 或 .xlsx 文件，再直接拖入 SubVault",
                    );
                }
                engine::csv_ingest::xlsx::ZipKind::InvalidZip => {
                    return HttpResponse::error(
                        400,
                        "invalid_zip",
                        "该 ZIP 压缩包损坏或格式不支持，请先在系统里解压后再导入",
                    );
                }
                engine::csv_ingest::xlsx::ZipKind::NotAZip => {}
                engine::csv_ingest::xlsx::ZipKind::Archive => {
                    if insp.safe_bill_entries.is_empty() {
                        return HttpResponse::error(
                            400,
                            "zip_no_supported_files",
                            "该压缩包内未找到可识别的账单文件（支持 PDF / HTML / EML / MHTML / CSV / XLSX / XML / TXT / 图片）",
                        );
                    }
                    let mut remaining_budget = engine::csv_ingest::xlsx::MAX_TOTAL_DECOMPRESSED;
                    let mut entry_results = Vec::new();
                    let mut imported_count = 0usize;
                    let mut reused_count = 0usize;
                    let mut failed_count = 0usize;
                    let mut first_result: Option<Value> = None;
                    let mut first_source_id: Option<String> = None;
                    let mut any_outdated = false;
                    let skipped_overflow = insp
                        .safe_bill_entries
                        .len()
                        .saturating_sub(MAX_ZIP_IMPORT_ENTRIES);

                    for entry_name in insp.safe_bill_entries.iter().take(MAX_ZIP_IMPORT_ENTRIES) {
                        let cap = (8 * 1024 * 1024usize).min(remaining_budget);
                        let inner_bytes = match engine::csv_ingest::xlsx::extract_zip_entry(
                            &bytes, entry_name, cap,
                        ) {
                            Ok(b) => {
                                remaining_budget = remaining_budget.saturating_sub(b.len());
                                b
                            }
                            Err(reason) => {
                                failed_count += 1;
                                entry_results.push(json!({
                                    "filename": entry_name,
                                    "ok": false,
                                    "error": reason,
                                }));
                                continue;
                            }
                        };
                        let inner_name = sanitize_filename(entry_name);
                        match import_single_bytes(
                            active,
                            &inner_name,
                            &inner_bytes,
                            batch_id.clone(),
                        ) {
                            Ok(val) => {
                                let is_reused = val["reused"].as_bool().unwrap_or(false);
                                if is_reused {
                                    reused_count += 1;
                                } else {
                                    imported_count += 1;
                                }
                                if val["outdated_rules"].as_bool().unwrap_or(false) {
                                    any_outdated = true;
                                }
                                if first_source_id.is_none() {
                                    first_source_id = val["source_id"].as_str().map(str::to_string);
                                }
                                if first_result.is_none() {
                                    first_result = Some(val["result"].clone());
                                }
                                entry_results.push(val);
                            }
                            Err(resp) => {
                                failed_count += 1;
                                let err_json: Value = serde_json::from_slice(&resp.body)
                                    .unwrap_or_else(|_| json!({ "error": "import_failed" }));
                                entry_results.push(json!({
                                    "filename": inner_name,
                                    "ok": false,
                                    "error": err_json["error"],
                                    "message": err_json["message"],
                                }));
                            }
                        }
                    }

                    if imported_count == 0 && reused_count == 0 {
                        return HttpResponse::error(
                            400,
                            "zip_import_failed",
                            "压缩包内的账单文件均导入失败，请解压后逐个检查",
                        );
                    }

                    return HttpResponse::json(
                        200,
                        json!({
                            "ok": true,
                            "filename": filename,
                            "is_archive": true,
                            "imported_count": imported_count,
                            "reused_count": reused_count,
                            "failed_count": failed_count,
                            "skipped_count": skipped_overflow,
                            "reused": imported_count == 0 && reused_count > 0 && failed_count == 0,
                            "source_id": first_source_id,
                            "outdated_rules": any_outdated,
                            "result": first_result.unwrap_or_else(|| json!({})),
                            "entries": entry_results,
                        }),
                    );
                }
            }
        }

        match import_single_bytes(active, &filename, &bytes, batch_id) {
            Ok(val) => HttpResponse::json(200, val),
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_csv_promote(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let parent_source_id = body["parent_source_id"].as_str().unwrap_or("").trim();
    let row_number = body["row_number"].as_u64().unwrap_or(0);
    let merchant = body["merchant"].as_str().unwrap_or("").trim();
    let description = body["description"].as_str().unwrap_or("").trim();
    let date = body["date"].as_str().unwrap_or("").trim();
    let currency = body["currency"].as_str().unwrap_or("CNY").trim();
    let amount_text = body["amount_text"].as_str().unwrap_or("").trim();
    let billing_cycle = body["billing_cycle"].as_str().unwrap_or("unknown").trim();
    let account_label = body["account_label"].as_str().map(|s| s.trim().to_string());
    let category = body["category"].as_str().map(|s| s.trim().to_string());
    let raw_line = body["raw_line"].as_str().unwrap_or("").trim();
    let direction = body["direction"].as_str().unwrap_or("").trim();

    if parent_source_id.is_empty() || amount_text.is_empty() {
        return HttpResponse::error(400, "missing_fields", "缺少必填流水信息");
    }
    if matches!(
        direction,
        "income" | "refund" | "neutral" | "closed" | "failed" | "cancelled"
    ) {
        return HttpResponse::error(
            400,
            "csv_row_not_expense",
            "仅支出类流水可转为正式账单；退款、交易关闭、收入或中性交易不应计入实付支出",
        );
    }
    let Some(norm_amt) = normalize_user_amount(amount_text) else {
        return HttpResponse::error(400, "bad_amount", "该流水行金额格式无效，无法记为支出账单");
    };
    let Some(norm_cur) = crate::real_extract::normalize_currency(currency) else {
        return HttpResponse::error(400, "bad_currency", "该流水行币种不受支持");
    };
    if !matches!(
        billing_cycle,
        "monthly" | "yearly" | "quarterly" | "weekly" | "one_time" | "unknown"
    ) {
        return HttpResponse::error(400, "bad_billing_cycle", "计费周期选项无效");
    }
    let norm_bill_date = if date.is_empty() {
        None
    } else {
        crate::real_extract::parse_date_token(date)
    };

    let row_hints = engine::csv_ingest::statement::infer_csv_row_hints(
        merchant,
        description,
        category.as_deref(),
    );
    let effective_cycle = if billing_cycle.is_empty() || billing_cycle == "unknown" {
        row_hints
            .billing_cycle
            .unwrap_or_else(|| "unknown".to_string())
    } else {
        billing_cycle.to_string()
    };
    let effective_category = category.filter(|s| !s.is_empty()).or(row_hints.category);
    let effective_vendor = if merchant.is_empty() {
        row_hints.vendor
    } else {
        Some(merchant.to_string())
    };
    let effective_plan = if description.is_empty() {
        row_hints.plan_name
    } else {
        Some(description.to_string())
    };
    let effective_asset_kind = match effective_cycle.as_str() {
        "monthly" | "yearly" | "quarterly" | "weekly" => "subscription",
        "one_time" => "license",
        _ => "general",
    };

    with_active(state, |active| {
        let auth = active.auth();
        // Verify parent source exists and cite its SHA-256 verbatim (single-row lookup, no full open_vault)
        let parent_sha = match engine::source_sha256(&active.path, parent_source_id, &auth) {
            Ok(Some(sha)) => sha,
            Ok(None) => {
                return HttpResponse::error(404, "parent_not_found", "未找到对应的 CSV 源文件")
            }
            Err(fail) => return map_engine_error(&fail.into_report()),
        };

        let receipt_text = format!(
            "SubVault CSV Row Evidence\nParent CSV Source: {parent_source_id}\nParent CSV SHA-256: {parent_sha}\nCSV Row: {row_number}\nDate: {date}\nMerchant: {merchant}\nDescription: {description}\nCurrency: {norm_cur}\nAmount: {norm_amt}\nRaw CSV Line: {raw_line}\n"
        );
        let safe_merchant = if merchant.is_empty() {
            "csv-item"
        } else {
            merchant
        };
        let display_name =
            sanitize_filename(&format!("{safe_merchant}-{date}-row{row_number}.txt"));

        let tmp_guard = match PrivateTempDir::create("csvp") {
            Ok(d) => d,
            Err(err) => return HttpResponse::error(500, "temp_failed", &err.to_string()),
        };
        let temp_file = tmp_guard.path().join(&display_name);
        if let Err(err) = fs::write(&temp_file, receipt_text.as_bytes()) {
            return HttpResponse::error(500, "temp_write_failed", &err.to_string());
        }

        let imp_cmd = ids::random_id("csvp_").unwrap_or_else(|_| "csvp_1".into());
        let imp = engine::import_file(engine::ImportRequest {
            vault: active.path.clone(),
            command_id: imp_cmd,
            batch_id: None,
            media_type: "text/plain;charset=utf-8".into(),
            source: temp_file,
            display_name: Some(display_name),
            auth: auth.clone(),
            hooks: Hooks::default(),
        });
        drop(tmp_guard);
        if imp.code != EXIT_OK {
            return map_engine_error(&imp);
        }
        let new_source_id = imp.body["source_id"].as_str().unwrap_or("").to_string();
        let reused = imp.body["storage_reused"].as_bool().unwrap_or(false);

        if !reused {
            let fact_cmd = ids::random_id("csvf_").unwrap_or_else(|_| "csvf_1".into());
            let rec = engine::record_manual_fact(engine::ManualFactRequest {
                vault: active.path.clone(),
                command_id: fact_cmd,
                source_id: new_source_id.clone(),
                currency: Some(norm_cur.to_string()),
                amount_text: Some(norm_amt),
                period_start: None,
                period_end: None,
                actor_id: WORKBENCH_ACTOR_ID.into(),
                auth: auth.clone(),
            });
            if rec.code != EXIT_OK {
                return map_engine_error(&rec);
            }
            let ann = engine::annotate_source(engine::AnnotateRequest {
                vault: active.path.clone(),
                source_id: new_source_id.clone(),
                vendor: effective_vendor,
                plan_name: effective_plan,
                account_label,
                billing_cycle: Some(effective_cycle),
                category: effective_category,
                bill_date: norm_bill_date,
                notes: Some(format!(
                    "源自 CSV 流水第 {row_number} 行（{parent_source_id}）"
                )),
                asset_kind: Some(effective_asset_kind.into()),
                warranty_end: None,
                license_key: None,
                license_scope: None,
                reimburse_status: None,
                subscription_id: None,
                is_addon_or_prorated: None,
                auth,
            });
            if ann.code != EXIT_OK {
                return map_engine_error(&ann);
            }
        }

        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "source_id": new_source_id,
                "storage_reused": reused,
            }),
        )
    })
}
