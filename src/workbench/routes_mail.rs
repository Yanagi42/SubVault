use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::crypto::ProtectionMode;
use crate::engine;

use super::helpers::{map_engine_error, resolve_today_days};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{get_active_vault, with_active, ServerState};

// --- Read-Only Mail Sync Loopback APIs (Format 6) ---

fn parse_u16_field(val: Option<&Value>) -> Option<u16> {
    let v = val?;
    if let Some(n) = v.as_u64() {
        return u16::try_from(n).ok();
    }
    if let Some(s) = v.as_str() {
        return s.trim().parse::<u16>().ok();
    }
    None
}

fn parse_u32_field(val: Option<&Value>) -> Option<u32> {
    let v = val?;
    if let Some(n) = v.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Some(0);
        }
        return trimmed.parse::<u32>().ok();
    }
    if v.is_null() {
        return Some(0);
    }
    None
}

fn parse_usize_field(val: Option<&Value>) -> Option<usize> {
    let v = val?;
    if let Some(n) = v.as_u64() {
        return usize::try_from(n).ok();
    }
    if let Some(s) = v.as_str() {
        return s.trim().parse::<usize>().ok();
    }
    None
}

fn mail_protection_label(protection: Option<ProtectionMode>) -> &'static str {
    match protection {
        Some(ProtectionMode::Passphrase) => "passphrase",
        _ => "os-disk",
    }
}

fn map_mail_imap_error(err: crate::mail_imap::MailError) -> HttpResponse {
    let status = match err.code {
        "mail_auth_failed" => 401,
        "mail_mailbox_not_found" => 404,
        "mail_too_large" => 413,
        "mail_bad_config" => 400,
        _ => 502,
    };
    HttpResponse::error(status, err.code, &err.message)
}

pub(super) fn api_mail_accounts(state: &ServerState) -> HttpResponse {
    with_active(state, |active| {
        match engine::list_mail_accounts(&active.path, &active.auth()) {
            Ok((accounts, protection)) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "accounts": accounts.iter().map(engine::MailAccountPublic::to_json).collect::<Vec<_>>(),
                    "presets": crate::mail_imap::provider_presets(),
                    "protection": mail_protection_label(protection),
                }),
            ),
            Err(fail) => map_engine_error(&fail.into_report()),
        }
    })
}

pub(super) fn api_mail_account_save(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let account_id = body
        .get("account_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let provider = body["provider"]
        .as_str()
        .unwrap_or("custom")
        .trim()
        .to_string();
    let label = body["label"].as_str().unwrap_or("").trim().to_string();
    let default_account_label = body
        .get("default_account_label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let enabled = body.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    let allow_duplicate = body
        .get("allow_duplicate")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let host = body["host"].as_str().unwrap_or("").trim().to_string();
    let port = match body.get("port") {
        None | Some(Value::Null) => 993,
        other => match parse_u16_field(other) {
            Some(p) if p > 0 => p,
            _ => return HttpResponse::error(400, "bad_mail_port", "IMAP 端口无效（通常为 993）"),
        },
    };
    let username = body["username"].as_str().unwrap_or("").trim().to_string();
    let secret = body
        .get("secret")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| Zeroizing::new(s.to_string()));
    let save_secret = body["save_secret"].as_bool().unwrap_or(true);
    let mailbox = body["mailbox"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("INBOX")
        .to_string();
    let proxy_url = body
        .get("proxy_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let default_days = match body.get("default_days") {
        None => 90,
        other => match parse_u32_field(other) {
            Some(d) => d,
            None => return HttpResponse::error(400, "bad_default_days", "时间范围天数格式无效"),
        },
    };
    let search_query = body
        .get("search_query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let extract_pdf_attachments = body["extract_pdf_attachments"].as_bool().unwrap_or(true);

    if host.is_empty() {
        return HttpResponse::error(400, "bad_mail_host", "请填写 IMAP 服务器地址");
    }
    if username.is_empty() {
        return HttpResponse::error(400, "bad_mail_username", "请填写邮箱地址 / 用户名");
    }

    with_active(state, |active| {
        let auth = active.auth();
        let saved = match engine::save_mail_account(engine::SaveMailAccountRequest {
            vault: active.path.clone(),
            auth: auth.clone(),
            account_id,
            provider,
            label,
            default_account_label,
            enabled,
            allow_duplicate,
            host,
            port,
            username,
            secret,
            save_secret,
            mailbox,
            proxy_url,
            default_days,
            search_query,
            extract_pdf_attachments,
        }) {
            Ok(acc) => acc,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        let accounts = engine::list_mail_accounts(&active.path, &auth)
            .map(|(list, _)| {
                list.iter()
                    .map(engine::MailAccountPublic::to_json)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|_| vec![saved.to_json()]);
        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "account": saved.to_json(),
                "accounts": accounts,
            }),
        )
    })
}

pub(super) fn api_mail_account_delete(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let account_id = body["account_id"].as_str().unwrap_or("").trim().to_string();
    if account_id.is_empty() {
        return HttpResponse::error(400, "account_id_required", "缺少要删除的邮箱配置编号");
    }

    with_active(state, |active| {
        let auth = active.auth();
        let deleted = match engine::delete_mail_account(&active.path, &account_id, &auth) {
            Ok(d) => d,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        let accounts = engine::list_mail_accounts(&active.path, &auth)
            .map(|(list, _)| {
                list.iter()
                    .map(engine::MailAccountPublic::to_json)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "deleted": deleted,
                "account_id": account_id,
                "accounts": accounts,
            }),
        )
    })
}

pub(super) fn api_mail_test(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let active = match get_active_vault(state) {
        Ok(a) => a,
        Err(resp) => return resp,
    };

    let account_id = body
        .get("account_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let temp_secret = body
        .get("temp_secret")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            body.get("secret")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .map(|s| Zeroizing::new(s.to_string()));

    let cfg = if let Some(acc_id) = account_id {
        let provider_override = body
            .get("provider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let host_override = body
            .get("host")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let port_override = match body.get("port") {
            None | Some(Value::Null) => None,
            other => match parse_u16_field(other) {
                Some(p) if p > 0 => Some(p),
                _ => {
                    return HttpResponse::error(
                        400,
                        "bad_mail_port",
                        "IMAP 端口无效（通常为 993）",
                    );
                }
            },
        };
        let username_override = body
            .get("username")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let proxy_override = body.get("proxy_url").map(|v| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
        let _op_guard = active
            .op_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match engine::resolve_mail_test_config(engine::MailTestTarget::SavedAccount {
            vault: active.path.clone(),
            auth: active.auth(),
            account_id: acc_id,
            temp_secret,
            provider_override,
            host_override,
            port_override,
            username_override,
            proxy_override,
        }) {
            Ok(c) => c,
            Err(fail) => return map_engine_error(&fail.into_report()),
        }
    } else {
        let provider = body["provider"]
            .as_str()
            .unwrap_or("custom")
            .trim()
            .to_string();
        let host = body["host"].as_str().unwrap_or("").trim().to_string();
        let port = match body.get("port") {
            None | Some(Value::Null) => 993,
            other => match parse_u16_field(other) {
                Some(p) if p > 0 => p,
                _ => {
                    return HttpResponse::error(
                        400,
                        "bad_mail_port",
                        "IMAP 端口无效（通常为 993）",
                    );
                }
            },
        };
        let username = body["username"].as_str().unwrap_or("").trim().to_string();
        let proxy_url = body
            .get("proxy_url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let secret = temp_secret.unwrap_or_else(|| Zeroizing::new(String::new()));
        // Inline test runs with NO vault lock held
        return match engine::test_mail_connection(engine::MailTestTarget::Inline {
            provider,
            host,
            port,
            username,
            secret,
            proxy_url,
        }) {
            Ok(res) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "capabilities": res.capabilities,
                    "has_gmail_ext": res.has_gmail_ext,
                    "mailboxes": res.mailboxes.iter().map(|m| json!({
                        "name": m.name,
                        "selectable": m.selectable,
                        "is_gmail_all": m.is_gmail_all,
                    })).collect::<Vec<_>>(),
                }),
            ),
            Err(fail) => map_engine_error(&fail.into_report()),
        };
    };

    // Network I/O runs with NO vault lock held
    match crate::mail_imap::test_connection_and_list(&cfg) {
        Ok(res) => HttpResponse::json(
            200,
            json!({
                "ok": true,
                "capabilities": res.capabilities,
                "has_gmail_ext": res.has_gmail_ext,
                "mailboxes": res.mailboxes.iter().map(|m| json!({
                    "name": m.name,
                    "selectable": m.selectable,
                    "is_gmail_all": m.is_gmail_all,
                })).collect::<Vec<_>>(),
            }),
        ),
        Err(err) => map_mail_imap_error(err),
    }
}

pub(super) fn api_mail_preview(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let account_id = body["account_id"].as_str().unwrap_or("").trim().to_string();
    if account_id.is_empty() {
        return HttpResponse::error(400, "account_id_required", "请先选择要同步的邮箱配置");
    }
    let temp_secret = body
        .get("temp_secret")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            body.get("secret")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .map(|s| Zeroizing::new(s.to_string()));
    let mailbox = body
        .get("mailbox")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let days = match body.get("days") {
        None => None,
        other => match parse_u32_field(other) {
            Some(d) => Some(d),
            None => return HttpResponse::error(400, "bad_days", "时间范围天数格式无效"),
        },
    };
    let search_query = body
        .get("search_query")
        .map(|v| v.as_str().unwrap_or("").trim().to_string());
    let max_items = match body.get("max_items") {
        None | Some(Value::Null) => None,
        other => match parse_usize_field(other) {
            Some(m) if m > 0 => Some(m),
            _ => return HttpResponse::error(400, "bad_max_items", "预览数量上限无效"),
        },
    };

    let active = match get_active_vault(state) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let auth = active.auth();
    let params = engine::MailPreviewParams {
        vault: active.path.clone(),
        auth: auth.clone(),
        account_id: account_id.clone(),
        temp_secret,
        mailbox,
        days,
        search_query,
        max_items,
    };

    let (cfg, imap_req) = {
        let _op_guard = active
            .op_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match engine::prepare_mail_preview(&params) {
            Ok(pair) => pair,
            Err(fail) => return map_engine_error(&fail.into_report()),
        }
    };

    // Network I/O runs with NO vault lock held
    let raw = match crate::mail_imap::preview_messages(&cfg, &imap_req) {
        Ok(r) => r,
        Err(err) => return map_mail_imap_error(err),
    };

    let preview = {
        let _op_guard = active
            .op_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match engine::annotate_mail_preview_synced(&active.path, &auth, &account_id, raw) {
            Ok(p) => p,
            Err(fail) => return map_engine_error(&fail.into_report()),
        }
    };

    HttpResponse::json(
        200,
        json!({
            "ok": true,
            "mailbox": preview.mailbox,
            "uidvalidity": preview.uidvalidity,
            "total_matched": preview.total_matched,
            "items": preview.items.iter().map(engine::MailPreviewEntry::to_json).collect::<Vec<_>>(),
        }),
    )
}

pub(super) fn api_mail_sync(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let account_id = body["account_id"].as_str().unwrap_or("").trim().to_string();
    if account_id.is_empty() {
        return HttpResponse::error(400, "account_id_required", "请先选择要同步的邮箱配置");
    }
    let temp_secret = body
        .get("temp_secret")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            body.get("secret")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .map(|s| Zeroizing::new(s.to_string()));
    let mailbox = body
        .get("mailbox")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let uids: Vec<u32> = body
        .get("uids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u32>().ok()))
                })
                .filter(|&u| u > 0)
                .collect()
        })
        .unwrap_or_default();
    if uids.is_empty() {
        return HttpResponse::error(400, "uids_required", "请先勾选至少一封要同步的邮件");
    }
    let extract_pdf_attachments = body.get("extract_pdf_attachments").and_then(Value::as_bool);

    let active = match get_active_vault(state) {
        Ok(a) => a,
        Err(resp) => return resp,
    };
    let auth = active.auth();
    let params = engine::MailSyncParams {
        vault: active.path.clone(),
        auth: auth.clone(),
        account_id,
        temp_secret,
        mailbox,
        uids,
        extract_pdf_attachments,
    };

    let plan = {
        let _op_guard = active
            .op_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match engine::prepare_mail_sync_plan(&params) {
            Ok(p) => p,
            Err(fail) => return map_engine_error(&fail.into_report()),
        }
    };

    // Network IMAP fetch runs with NO vault lock held
    let (uidvalidity, fetched) =
        match crate::mail_imap::fetch_messages(&plan.connect_cfg, &plan.mailbox, &plan.uids) {
            Ok(pair) => pair,
            Err(err) => return map_mail_imap_error(err),
        };

    // Local ingestion & workspace snapshot run serialized under op_lock
    let _op_guard = active
        .op_lock
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let synced = match engine::ingest_fetched_mail_messages(
        &active.path,
        &auth,
        &plan,
        uidvalidity,
        fetched,
    ) {
        Ok(r) => r,
        Err(fail) => return map_engine_error(&fail.into_report()),
    };
    let today_days = resolve_today_days(Some(req), Some(&body));
    let workspace = match build_workspace_snapshot_for_today(&active, false, today_days) {
        Ok(snap) => snap,
        Err(resp) => return resp,
    };

    HttpResponse::json(
        200,
        json!({
            "ok": true,
            "mailbox": synced.mailbox,
            "uidvalidity": synced.uidvalidity,
            "synced_count": synced.synced_count,
            "pdf_attachment_count": synced.pdf_attachment_count,
            "reused_count": synced.reused_count,
            "skipped_count": synced.skipped_count,
            "failed_count": synced.failed_count,
            "entries": synced.entries,
            "workspace": workspace,
        }),
    )
}
