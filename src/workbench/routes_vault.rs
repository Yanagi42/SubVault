use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::crypto::{AuthInput, NewPassphraseInput, ProtectionMode};
use crate::engine::{self, Hooks};
use crate::model::EXIT_OK;

use super::helpers::{map_engine_error, reject_if_network_filesystem, resolve_today_days};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{
    clear_active_vault, default_vault_path, load_recent_vaults, probe_vault_info,
    remember_recent_vault, set_active_vault, with_active, ActiveVault, ServerState,
};

// --- API Handlers ---

pub(super) fn api_pick_folder(req: &HttpRequest) -> HttpResponse {
    let body = parse_json_body(req).unwrap_or_else(|_| json!({}));
    let title: String = body["title"]
        .as_str()
        .unwrap_or("选择文件夹")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let title = if title.trim().is_empty() {
        "选择文件夹".to_string()
    } else {
        title.trim().to_string()
    };

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const SCRIPT: &str = "\
            [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
            Add-Type -AssemblyName System.Windows.Forms; \
            $f = New-Object System.Windows.Forms.Form; $f.TopMost = $true; \
            $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
            $d.Description = $env:SUBVAULT_PICKER_TITLE; $d.ShowNewFolderButton = $true; \
            if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.SelectedPath }";
        match std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT])
            .env("SUBVAULT_PICKER_TITLE", &title)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(out) if out.status.success() => {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if picked.is_empty() {
                    HttpResponse::json(200, json!({ "ok": true, "cancelled": true, "path": null }))
                } else {
                    HttpResponse::json(
                        200,
                        json!({ "ok": true, "cancelled": false, "path": picked }),
                    )
                }
            }
            _ => HttpResponse::error(
                400,
                "picker_unavailable",
                "无法调起系统文件夹选择框，请直接手动输入或粘贴路径",
            ),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let title_arg = format!("--title={title}");
        let zenity = std::process::Command::new("zenity")
            .args(["--file-selection", "--directory", &title_arg])
            .output();
        if let Ok(out) = zenity {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return HttpResponse::json(
                    200,
                    json!({ "ok": true, "cancelled": picked.is_empty(), "path": if picked.is_empty() { Value::Null } else { json!(picked) } }),
                );
            }
            return HttpResponse::json(200, json!({ "ok": true, "cancelled": true, "path": null }));
        }
        let kdialog = std::process::Command::new("kdialog")
            .args(["--getexistingdirectory", ".", "--title", &title])
            .output();
        if let Ok(out) = kdialog {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return HttpResponse::json(
                    200,
                    json!({ "ok": true, "cancelled": picked.is_empty(), "path": if picked.is_empty() { Value::Null } else { json!(picked) } }),
                );
            }
            return HttpResponse::json(200, json!({ "ok": true, "cancelled": true, "path": null }));
        }
        HttpResponse::error(
            400,
            "picker_unavailable",
            "当前桌面环境未安装文件夹选择器，请直接手动输入或粘贴路径",
        )
    }
}

pub(super) fn api_bootstrap(state: &ServerState) -> HttpResponse {
    let mut recent: Vec<Value> = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(ref init_p) = state.initial_vault {
        let s = init_p.display().to_string();
        if seen.insert(s) {
            recent.push(probe_vault_info(init_p));
        }
    }
    for raw in load_recent_vaults() {
        if seen.insert(raw.clone()) {
            let info = probe_vault_info(Path::new(&raw));
            if info["exists"] == json!(true) {
                recent.push(info);
            }
        }
    }
    let default_path = state
        .initial_vault
        .clone()
        .unwrap_or_else(default_vault_path);

    let active_info = state.active.lock().ok().and_then(|guard| {
        guard.as_ref().map(|a| {
            json!({
                "path": a.path.display().to_string(),
                "vault_id": a.vault_id,
                "vault_format": a.vault_format,
                "protection": a.protection.map(ProtectionMode::as_meta),
            })
        })
    });

    HttpResponse::json(
        200,
        json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "default_vault_path": default_path.display().to_string(),
            "recent_vaults": recent,
            "active_vault": active_info,
            "currencies": crate::real_extract::SUPPORTED_CURRENCIES,
            "features": {
                "reextract": true,
                "mail_sync": true,
                "ocr_available": crate::ocr::is_available(),
                "ocr_languages": crate::ocr::available_languages(),
                "ai_assist": true,
            },
        }),
    )
}

pub(super) fn api_vault_init(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let path_str = body["path"].as_str().unwrap_or("").trim();
    if path_str.is_empty() {
        return HttpResponse::error(400, "path_required", "请填写账本保存路径");
    }
    let prot_str = body["protection"].as_str().unwrap_or("passphrase");
    let Some(protection) = ProtectionMode::from_flag(prot_str) else {
        return HttpResponse::error(400, "bad_protection", "保护模式只能选密码加密或系统盘模式");
    };
    let passphrase = Zeroizing::new(body["passphrase"].as_str().unwrap_or("").to_string());
    if protection == ProtectionMode::Passphrase && passphrase.chars().count() < 6 {
        return HttpResponse::error(
            400,
            "weak_passphrase",
            "为保护您的真实账单，密码至少需要 6 位字符",
        );
    }

    let vault_path = PathBuf::from(path_str);
    if let Some(resp) = reject_if_network_filesystem(&vault_path) {
        return resp;
    }
    if vault_path.exists() {
        return HttpResponse::error(
            409,
            "vault_path_exists",
            "目标文件夹或文件已存在，请换一个新名称",
        );
    }
    if let Some(parent) = vault_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            if let Err(err) = fs::create_dir_all(parent) {
                return HttpResponse::error(
                    400,
                    "parent_create_failed",
                    &format!("无法创建上级文件夹：{err}"),
                );
            }
        }
    }

    let auth = if protection == ProtectionMode::Passphrase {
        AuthInput::from_direct_passphrase((*passphrase).clone())
    } else {
        AuthInput::default()
    };

    let init_report = engine::init_vault(engine::InitRequest {
        vault: vault_path.clone(),
        format: 6,
        protection: Some(protection),
        auth: auth.clone(),
        recovery_key_out: None,
        hooks: Hooks::default(),
    });
    if init_report.code != EXIT_OK {
        return map_engine_error(&init_report);
    }

    let unlocked = match engine::unlock_vault_session(&vault_path, &auth) {
        Ok(u) => u,
        Err(fail) => return map_engine_error(&fail.into_report()),
    };

    set_active_vault(
        state,
        ActiveVault {
            path: vault_path.clone(),
            vault_id: unlocked.vault_id.clone(),
            vault_format: unlocked.vault_format,
            protection: unlocked.protection,
            cipher: unlocked.cipher,
            op_lock: Mutex::new(()),
        },
    );
    remember_recent_vault(&vault_path);

    HttpResponse::json(
        200,
        json!({
            "ok": true,
            "vault_id": unlocked.vault_id,
            "path": vault_path.display().to_string(),
            "protection": protection.as_meta(),
            "recovery_key": init_report.body.get("recovery_key").cloned().unwrap_or(Value::Null),
        }),
    )
}

pub(super) fn api_vault_unlock(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let path_str = body["path"].as_str().unwrap_or("").trim();
    if path_str.is_empty() {
        return HttpResponse::error(400, "path_required", "请填写要打开的账本路径");
    }
    let vault_path = PathBuf::from(path_str);
    let pass = body["passphrase"]
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.is_empty());
    let recovery = body["recovery_key"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let auth = if let Some(r) = recovery {
        AuthInput::from_direct_recovery_key(r)
    } else if let Some(p) = pass {
        AuthInput::from_direct_passphrase(p)
    } else {
        AuthInput::default()
    };

    let unlocked = match engine::unlock_vault_session(&vault_path, &auth) {
        Ok(u) => u,
        Err(fail) => return map_engine_error(&fail.into_report()),
    };

    set_active_vault(
        state,
        ActiveVault {
            path: vault_path.clone(),
            vault_id: unlocked.vault_id.clone(),
            vault_format: unlocked.vault_format,
            protection: unlocked.protection,
            cipher: unlocked.cipher,
            op_lock: Mutex::new(()),
        },
    );
    remember_recent_vault(&vault_path);

    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        match build_workspace_snapshot_for_today(active, true, today_days) {
            Ok(snapshot) => HttpResponse::json(200, snapshot),
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_vault_lock(state: &ServerState) -> HttpResponse {
    clear_active_vault(state);
    HttpResponse::json(200, json!({ "ok": true, "locked": true }))
}

pub(super) fn api_rotate_passphrase(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let new_pass = Zeroizing::new(body["new_passphrase"].as_str().unwrap_or("").to_string());
    if new_pass.chars().count() < 6 {
        return HttpResponse::error(400, "weak_passphrase", "新密码至少需要 6 位字符");
    }
    let rotate_recovery = body["rotate_recovery_key"].as_bool().unwrap_or(false);
    let current_pass = body["current_passphrase"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| Zeroizing::new(s.to_string()));
    let recovery_key = body["recovery_key"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| Zeroizing::new(s.to_string()));

    with_active(state, |active| {
        let auth = if let Some(r) = recovery_key {
            AuthInput::from_direct_recovery_key((*r).clone())
        } else if let Some(p) = current_pass {
            AuthInput::from_direct_passphrase((*p).clone())
        } else {
            return HttpResponse::error(
                400,
                "current_credential_required",
                "修改主密码前请输入当前主密码或离线恢复密钥进行身份验证",
            );
        };
        let rep = engine::rotate_passphrase(engine::RotatePassphraseRequest {
            vault: active.path.clone(),
            auth,
            new_passphrase: NewPassphraseInput::from_direct((*new_pass).clone()),
            rotate_recovery_key: rotate_recovery,
            recovery_key_out: None,
        });
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "recovery_key_rotated": rotate_recovery,
                "recovery_key": rep.body.get("recovery_key").cloned().unwrap_or(Value::Null),
            }),
        )
    })
}

pub(super) fn api_preferences_get(state: &ServerState) -> HttpResponse {
    with_active(state, |active| {
        match engine::get_vault_preferences(&active.path, &active.auth()) {
            Ok(prefs) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "preferences": prefs.to_json(),
                }),
            ),
            Err(fail) => map_engine_error(&fail.into_report()),
        }
    })
}

pub(super) fn api_preferences_save(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let base_currency = body
        .get("base_currency")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let fx_reference_date = body
        .get("fx_reference_date")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let insights_default_scope = body
        .get("insights_default_scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let reset_fx_rates = body
        .get("reset_fx_rates")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fx_rates = match body.get("fx_rates") {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => {
            let mut parsed = BTreeMap::new();
            for (k, v) in map {
                let num = v
                    .as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()));
                let Some(rate) = num else {
                    return HttpResponse::error(400, "bad_fx_rate", "汇率必须为大于 0 的有效数字");
                };
                parsed.insert(k.clone(), rate);
            }
            Some(parsed)
        }
        _ => return HttpResponse::error(400, "bad_fx_rate", "汇率配置格式无效"),
    };

    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        if let Err(fail) = engine::save_vault_preferences(engine::SavePreferencesRequest {
            vault: active.path.clone(),
            auth: active.auth(),
            base_currency,
            fx_rates,
            fx_reference_date,
            insights_default_scope,
            reset_fx_rates,
        }) {
            return map_engine_error(&fail.into_report());
        }
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(snap) => HttpResponse::json(200, snap),
            Err(resp) => resp,
        }
    })
}
