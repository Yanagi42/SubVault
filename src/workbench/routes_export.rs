use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::crypto::ProtectionMode;
use crate::engine::{self, Hooks};
use crate::model::EXIT_OK;

use super::helpers::{
    build_store_zip, csv_escape_excel, map_engine_error, path_is_inside_vault,
    reject_if_network_filesystem,
};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot;
use super::state::{with_active, ActiveVault, ServerState};

pub(super) fn api_export_csv(state: &ServerState) -> HttpResponse {
    with_active(state, |active| match build_excel_csv_bytes(active) {
        Ok(bytes) => HttpResponse::ok_bytes("text/csv; charset=utf-8", bytes).with_header(
            "Content-Disposition",
            "attachment; filename=\"subvault-ledger.csv\"",
        ),
        Err(resp) => resp,
    })
}

fn build_excel_csv_bytes(active: &ActiveVault) -> Result<Vec<u8>, HttpResponse> {
    let snap = build_workspace_snapshot(active, false)?;
    // Note: Raw license_key is deliberately omitted from plain Excel CSV exports for security.
    let mut out = String::from("\u{FEFF}资产类型,商家/服务,项目/套餐,归属账号,计费周期,分类,币种,金额,账单日期,服务开始,服务结束,保修截止,报销状态,授权范围,原件文件名,重复导入次数,原件SHA256,备注\n");
    if let Some(items) = snap["items"].as_array() {
        for item in items {
            let ann = &item["annotation"];
            let amt = &item["amount_fact"]["value"];
            let per = &item["period_fact"]["value"];
            let kind_zh = match ann["asset_kind"].as_str().unwrap_or("general") {
                "subscription" => "周期订阅",
                "license" => "买断授权",
                "hardware" => "硬件保修",
                "reimbursable" => "报销凭证",
                _ => "普通账单",
            };
            let cycle_zh = match ann["billing_cycle"].as_str().unwrap_or("unknown") {
                "monthly" => "月付",
                "yearly" => "年付",
                "quarterly" => "季付",
                "semi_annual" => "半年付",
                "biennial" => "两年付",
                "weekly" => "周付",
                "custom" => "自定义周期",
                "one_time" => "一次性",
                _ => "未标注",
            };
            let reimb_zh = match ann["reimburse_status"].as_str().unwrap_or("none") {
                "pending" => "待报销",
                "submitted" => "已提交",
                "reimbursed" => "已到账",
                _ => "",
            };
            let dup_str = item["duplicate_hits"].as_u64().unwrap_or(0).to_string();
            let cols: [(&str, bool); 18] = [
                (kind_zh, false),
                (ann["vendor"].as_str().unwrap_or(""), false),
                (ann["plan_name"].as_str().unwrap_or(""), false),
                (ann["account_label"].as_str().unwrap_or(""), false),
                (cycle_zh, false),
                (ann["category"].as_str().unwrap_or(""), false),
                (amt["currency"].as_str().unwrap_or(""), false),
                (amt["amount_text"].as_str().unwrap_or(""), true),
                (ann["bill_date"].as_str().unwrap_or(""), false),
                (per["period_start"].as_str().unwrap_or(""), false),
                (per["period_end"].as_str().unwrap_or(""), false),
                (ann["warranty_end"].as_str().unwrap_or(""), false),
                (reimb_zh, false),
                (ann["license_scope"].as_str().unwrap_or(""), false),
                (item["display_name"].as_str().unwrap_or(""), false),
                (&dup_str, true),
                (item["content_sha256"].as_str().unwrap_or(""), false),
                (ann["notes"].as_str().unwrap_or(""), false),
            ];
            let line = cols
                .iter()
                .map(|&(c, numeric)| csv_escape_excel(c, numeric))
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&line);
            out.push('\n');
        }
    }
    Ok(out.into_bytes())
}

pub(super) fn api_export_package(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let out_str = body["out_dir"].as_str().unwrap_or("").trim();
    if out_str.is_empty() {
        return HttpResponse::error(400, "out_dir_required", "请填写备份包导出路径");
    }
    let ack = body["acknowledge_plaintext"].as_bool().unwrap_or(false);
    let out_dir = PathBuf::from(out_str);

    with_active(state, |active| {
        if path_is_inside_vault(&active.path, &out_dir) {
            return HttpResponse::error(
                400,
                "output_inside_vault",
                "导出位置不能放在账本文件夹内部，请选其他目录",
            );
        }
        if let Some(resp) = reject_if_network_filesystem(&out_dir) {
            return resp;
        }
        if let Some(parent) = out_dir.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                if let Err(err) = fs::create_dir_all(parent) {
                    return HttpResponse::error(
                        400,
                        "parent_create_failed",
                        &format!("无法创建导出上级目录：{err}"),
                    );
                }
            }
        }
        let rep = engine::export_copy(engine::ExportRequest {
            vault: active.path.clone(),
            out: out_dir.clone(),
            allow_partial: false,
            acknowledge_plaintext: ack,
            auth: active.auth(),
            hooks: Hooks::default(),
        });
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        let verify = crate::verify_package::verify_package(&out_dir);
        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "export": rep.body,
                "verification": verify.body,
                "verified": verify.code == EXIT_OK,
            }),
        )
    })
}

pub(super) fn api_export_zip(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let ack = req
        .query
        .get("acknowledge_plaintext")
        .is_some_and(|v| v == "yes" || v == "true" || v == "1");
    with_active(state, |active| {
        if active.protection == Some(ProtectionMode::Passphrase) && !ack {
            return HttpResponse::error(
                400,
                "plaintext_export_ack_required",
                "加密账本导出明文备份包前需要明确确认风险",
            );
        }
        let pkg_files =
            match engine::export_package_in_memory(&active.path, false, ack, &active.auth()) {
                Ok(files) => files,
                Err(fail) => return map_engine_error(&fail.into_report()),
            };
        let review_text = match engine::review_sheet_in_memory(&active.path, active.auth()) {
            Ok(text) => text,
            Err(rep) => return map_engine_error(&rep),
        };
        let csv_bytes = match build_excel_csv_bytes(active) {
            Ok(bytes) => bytes,
            Err(resp) => return resp,
        };

        let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(pkg_files.len() + 3);
        for file in pkg_files {
            entries.push((format!("package/{}", file.path), file.bytes));
        }
        entries.push(("ledger-excel.csv".into(), csv_bytes));
        entries.push(("review-sheet.txt".into(), review_text.into_bytes()));
        entries.push((
            "README.txt".into(),
            concat!(
                "SubVault 离线退出备份包说明\n",
                "============================\n\n",
                "1. package/        标准可独立校验的 offline-exit-1 退出包（含 manifest.json、records.json、facts.csv 与全部 originals/ 原件）。\n",
                "                   解压后可脱离 SubVault 数据库运行以下校验命令：\n",
                "                     subvault verify-package --package ./package\n",
                "                   或在 SubVault「备份与核对」中选择解压后的 package 目录校验。\n",
                "2. ledger-excel.csv 含 UTF-8 BOM 的中文账单汇总表，可直接用 Excel 打开（不含明文软件密钥）。\n",
                "3. review-sheet.txt 纯文本审阅单，记录所有来源、事实与修订历史。\n\n",
                "安全提醒：本备份包内文件为明文格式，请妥善保管，勿上传至不受信任的云盘。\n"
            )
            .as_bytes()
            .to_vec(),
        ));

        let zip_bytes = match build_store_zip(&entries) {
            Ok(bytes) => bytes,
            Err(resp) => return resp,
        };
        HttpResponse::ok_bytes("application/zip", zip_bytes).with_header(
            "Content-Disposition",
            "attachment; filename=\"subvault-exit-pack.zip\"",
        )
    })
}

pub(super) fn api_verify_package(req: &HttpRequest) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let path_str = body["package_dir"].as_str().unwrap_or("").trim();
    if path_str.is_empty() {
        return HttpResponse::error(400, "package_dir_required", "请填写要校验的备份包路径");
    }
    let rep = crate::verify_package::verify_package(Path::new(path_str));
    HttpResponse::json(
        200,
        json!({
            "ok": true,
            "verified": rep.code == EXIT_OK,
            "report": rep.body,
        }),
    )
}
