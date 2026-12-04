use std::fs;

use serde_json::{json, Value};

use crate::engine::{self, Hooks};
use crate::ids;
use crate::model::EXIT_OK;

use super::helpers::{
    map_engine_error, normalize_user_amount, parse_iso_days, parse_phases_json, resolve_today_days,
    sanitize_filename, PrivateTempDir, WORKBENCH_ACTOR_ID,
};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{with_active, ServerState};

pub(super) fn api_manual_entry(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let vendor = body["vendor"].as_str().unwrap_or("").trim();
    let plan_name = body["plan_name"].as_str().unwrap_or("").trim();
    let account_label = body["account_label"].as_str().unwrap_or("").trim();
    let billing_cycle = body["billing_cycle"].as_str().unwrap_or("monthly").trim();
    let category = body["category"].as_str().unwrap_or("").trim();
    let currency_raw = body["currency"].as_str().unwrap_or("CNY").trim();
    let amount_raw = body["amount_text"].as_str().unwrap_or("").trim();
    let bill_date = body["bill_date"].as_str().unwrap_or("").trim();
    let period_start = body["period_start"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let period_end = body["period_end"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let notes = body["notes"].as_str().unwrap_or("").trim();
    let incoming_phases = match body.get("phases") {
        None | Some(Value::Null) => None,
        Some(v) => match parse_phases_json(v) {
            Ok(ps) if !ps.is_empty() => Some(ps),
            Ok(_) => None,
            Err(resp) => return resp,
        },
    };
    let asset_kind_raw = body["asset_kind"].as_str().unwrap_or("").trim();
    let is_recurring_input = matches!(
        billing_cycle,
        "monthly" | "yearly" | "quarterly" | "semi_annual" | "biennial" | "weekly" | "custom"
    ) || incoming_phases.is_some();
    let asset_kind = if asset_kind_raw.is_empty() {
        if is_recurring_input {
            "subscription".to_string()
        } else {
            "general".to_string()
        }
    } else {
        asset_kind_raw.to_string()
    };
    let warranty_end = body
        .get("warranty_end")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let license_key = body
        .get("license_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let license_scope = body
        .get("license_scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let reimburse_status = body
        .get("reimburse_status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if asset_kind == "reimbursable" {
                Some("pending".to_string())
            } else {
                Some("none".to_string())
            }
        });

    let effective_amount_raw = if amount_raw.is_empty() {
        incoming_phases
            .as_ref()
            .and_then(|ps| ps.first())
            .map(|p| p.amount_text.as_str())
            .unwrap_or("")
    } else {
        amount_raw
    };

    if vendor.is_empty() {
        return HttpResponse::error(400, "vendor_required", "请填写商家或服务名称");
    }
    let Some(norm_amt) = normalize_user_amount(effective_amount_raw) else {
        return HttpResponse::error(400, "bad_amount", "请填写有效金额，例如 29.99 或 68");
    };
    let Some(norm_cur) = crate::real_extract::normalize_currency(currency_raw) else {
        return HttpResponse::error(400, "bad_currency", "不支持该币种");
    };
    if !matches!(
        billing_cycle,
        "monthly"
            | "yearly"
            | "quarterly"
            | "semi_annual"
            | "biennial"
            | "weekly"
            | "custom"
            | "one_time"
            | "unknown"
    ) {
        return HttpResponse::error(400, "bad_billing_cycle", "计费周期选项无效");
    }
    if !matches!(
        asset_kind.as_str(),
        "subscription" | "license" | "hardware" | "reimbursable" | "general"
    ) {
        return HttpResponse::error(400, "bad_asset_kind", "资产类型选项无效");
    }
    if let Some(ref reimb) = reimburse_status {
        if !matches!(
            reimb.as_str(),
            "none" | "pending" | "submitted" | "reimbursed"
        ) {
            return HttpResponse::error(400, "bad_reimburse_status", "报销状态选项无效");
        }
    }
    let norm_bill_date = if bill_date.is_empty() {
        None
    } else {
        let Some(d) = crate::real_extract::parse_date_token(bill_date) else {
            return HttpResponse::error(
                400,
                "bad_bill_date",
                "账单日期格式无效，请使用 YYYY-MM-DD",
            );
        };
        Some(d)
    };
    let norm_warranty_end = match warranty_end {
        None => None,
        Some(ref raw) => {
            let Some(d) = crate::real_extract::parse_date_token(raw) else {
                return HttpResponse::error(
                    400,
                    "bad_warranty_end",
                    "保修截止日期格式无效，请使用 YYYY-MM-DD",
                );
            };
            Some(d)
        }
    };
    let (norm_pstart, norm_pend) = match (period_start, period_end) {
        (Some(ps), Some(pe)) => {
            if parse_iso_days(&ps).is_none() || parse_iso_days(&pe).is_none() || ps > pe {
                return HttpResponse::error(
                    400,
                    "bad_period",
                    "服务周期日期无效或开始日期晚于结束日期",
                );
            }
            (Some(ps), Some(pe))
        }
        (None, None) => (None, None),
        _ => {
            return HttpResponse::error(
                400,
                "period_requires_both_bounds",
                "服务周期需同时填写开始日期与结束日期",
            );
        }
    };

    let (default_unit, default_count) =
        crate::subscriptions::cadence_from_billing_cycle(billing_cycle);
    let sub_cadence_unit = body
        .get("cadence_unit")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_unit)
        .to_string();
    let sub_cadence_count = match body.get("cadence_count") {
        None | Some(Value::Null) => default_count,
        Some(v) => match v
            .as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        {
            Some(n) => n,
            None => return HttpResponse::error(400, "bad_cadence_count", "计费周期数格式无效"),
        },
    };
    let sub_auto_renew = body
        .get("auto_renew")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let default_lifecycle = if incoming_phases
        .as_ref()
        .and_then(|ps| ps.first())
        .is_some_and(|p| p.phase_kind.eq_ignore_ascii_case("trial"))
    {
        "trial"
    } else {
        "active"
    };
    let sub_lifecycle_status = body
        .get("lifecycle_status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_lifecycle)
        .to_string();
    let sub_next_billing = body
        .get("next_billing_date_override")
        .or_else(|| body.get("next_billing_date"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let sub_cancel_effective = body
        .get("cancel_effective_date")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let sub_commitment_end = body
        .get("commitment_end_date")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let sub_share_ratio = match body.get("personal_share_ratio") {
        None | Some(Value::Null) => 1.0,
        Some(v) => match v
            .as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        {
            Some(r) => r,
            None => {
                return HttpResponse::error(
                    400,
                    "bad_personal_share_ratio",
                    "个人分摊比例格式无效",
                )
            }
        },
    };
    let should_create_subscription = asset_kind == "subscription"
        && (is_recurring_input || body.get("cadence_unit").is_some());
    if should_create_subscription {
        if !crate::subscriptions::is_valid_cadence_unit(&sub_cadence_unit.to_ascii_lowercase()) {
            return HttpResponse::error(400, "bad_cadence_unit", "计费周期单位无效");
        }
        if !(1..=120).contains(&sub_cadence_count) {
            return HttpResponse::error(400, "bad_cadence_count", "计费周期数须在 1 到 120 之间");
        }
        if !crate::subscriptions::is_valid_lifecycle_status(
            &sub_lifecycle_status.to_ascii_lowercase(),
        ) {
            return HttpResponse::error(400, "bad_lifecycle_status", "订阅状态选项无效");
        }
        if !sub_share_ratio.is_finite() || sub_share_ratio <= 0.0 || sub_share_ratio > 1.0 {
            return HttpResponse::error(
                400,
                "bad_personal_share_ratio",
                "个人分摊比例须在 (0, 1] 之间",
            );
        }
        for (opt_date, code) in [
            (&sub_next_billing, "bad_next_billing_date"),
            (&sub_cancel_effective, "bad_cancel_effective_date"),
            (&sub_commitment_end, "bad_commitment_end_date"),
        ] {
            if let Some(d) = opt_date.as_deref() {
                if crate::subscriptions::parse_iso_days(d).is_none() {
                    return HttpResponse::error(400, code, "日期格式无效，请使用 YYYY-MM-DD");
                }
            }
        }
        if let Some(ref ps) = incoming_phases {
            for p in ps {
                if !crate::subscriptions::is_valid_phase_kind(&p.phase_kind.trim().to_ascii_lowercase()) {
                    return HttpResponse::error(400, "bad_phase_kind", "价格阶段类型无效");
                }
                match crate::subscriptions::amount_to_cents(&p.amount_text) {
                    Some(c) if c >= 0 => {}
                    _ => return HttpResponse::error(400, "bad_amount", "价格阶段金额格式无效"),
                }
                if let Some(cur) = p.currency.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if cur.len() != 3 || !cur.bytes().all(|b| b.is_ascii_alphabetic()) {
                        return HttpResponse::error(400, "bad_currency", "价格阶段币种代码无效");
                    }
                }
                if let Some(d) = p.cycle_count {
                    if !(1..=600).contains(&d) {
                        return HttpResponse::error(
                            400,
                            "bad_duration_cycles",
                            "价格阶段期数须在 1 到 600 之间",
                        );
                    }
                }
                for d_opt in [p.starts_on.as_deref(), p.ends_on.as_deref()] {
                    if let Some(d) = d_opt.map(str::trim).filter(|s| !s.is_empty()) {
                        if crate::subscriptions::parse_iso_days(d).is_none() {
                            return HttpResponse::error(
                                400,
                                "bad_phase_date",
                                "价格阶段日期格式无效，请使用 YYYY-MM-DD",
                            );
                        }
                    }
                }
            }
        }
    }
    let today_days = resolve_today_days(Some(req), Some(&body));

    with_active(state, |active| {
        let auth = active.auth();
        let entry_id = ids::random_id("man_").unwrap_or_else(|_| "man_1".into());
        let note_text = format!(
            "SubVault Self-Declared Entry (No Original Vendor File)\nEntry ID: {entry_id}\nVendor: {vendor}\nPlan: {plan_name}\nAccount: {account_label}\nBilling cycle: {billing_cycle}\nCategory: {category}\nCurrency: {norm_cur}\nAmount: {norm_amt}\nBill date: {bill_date}\nNotes: {notes}\nHonesty notice: Recorded directly by user without an attached vendor invoice.\n"
        );
        let display_name = sanitize_filename(&format!(
            "自录-{}-{}.txt",
            vendor,
            norm_bill_date.as_deref().unwrap_or("记录")
        ));
        let tmp_guard = match PrivateTempDir::create("man") {
            Ok(d) => d,
            Err(err) => return HttpResponse::error(500, "temp_failed", &err.to_string()),
        };
        let temp_file = tmp_guard.path().join(&display_name);
        if let Err(err) = fs::write(&temp_file, note_text.as_bytes()) {
            return HttpResponse::error(500, "temp_write_failed", &err.to_string());
        }
        let imp = engine::import_file(engine::ImportRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("me_").unwrap_or_else(|_| "me_1".into()),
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
        let source_id = imp.body["source_id"].as_str().unwrap_or("").to_string();

        let rec = engine::record_manual_fact(engine::ManualFactRequest {
            vault: active.path.clone(),
            command_id: ids::random_id("mf_").unwrap_or_else(|_| "mf_1".into()),
            source_id: source_id.clone(),
            currency: Some(norm_cur.to_string()),
            amount_text: Some(norm_amt.clone()),
            period_start: norm_pstart.clone(),
            period_end: norm_pend,
            actor_id: WORKBENCH_ACTOR_ID.into(),
            auth: auth.clone(),
        });
        if rec.code != EXIT_OK {
            return map_engine_error(&rec);
        }

        let ann = engine::annotate_source(engine::AnnotateRequest {
            vault: active.path.clone(),
            source_id: source_id.clone(),
            vendor: Some(vendor.to_string()),
            plan_name: if plan_name.is_empty() {
                None
            } else {
                Some(plan_name.to_string())
            },
            account_label: if account_label.is_empty() {
                None
            } else {
                Some(account_label.to_string())
            },
            billing_cycle: Some(billing_cycle.to_string()),
            category: if category.is_empty() {
                None
            } else {
                Some(category.to_string())
            },
            bill_date: norm_bill_date.clone(),
            notes: if notes.is_empty() {
                Some("用户手动直录（暂无商家原件）".into())
            } else {
                Some(notes.to_string())
            },
            asset_kind: Some(asset_kind),
            warranty_end: norm_warranty_end,
            license_key,
            license_scope,
            reimburse_status,
            subscription_id: None,
            is_addon_or_prorated: None,
            auth: auth.clone(),
        });
        if ann.code != EXIT_OK {
            return map_engine_error(&ann);
        }

        let mut created_sub_id: Option<String> = None;
        if should_create_subscription {
            let phases_for_sub = incoming_phases.unwrap_or_else(|| {
                vec![engine::PhaseInput {
                    phase_id: None,
                    phase_kind: "regular".to_string(),
                    amount_text: norm_amt.clone(),
                    currency: Some(norm_cur.to_string()),
                    cycle_count: None,
                    starts_on: None,
                    ends_on: None,
                }]
            });
            match engine::save_subscription(engine::SaveSubscriptionRequest {
                vault: active.path.clone(),
                auth,
                subscription_id: None,
                vendor: vendor.to_string(),
                plan_name: if plan_name.is_empty() {
                    None
                } else {
                    Some(plan_name.to_string())
                },
                account_label: if account_label.is_empty() {
                    None
                } else {
                    Some(account_label.to_string())
                },
                category: if category.is_empty() {
                    None
                } else {
                    Some(category.to_string())
                },
                currency: norm_cur.to_string(),
                cadence_unit: sub_cadence_unit,
                cadence_count: sub_cadence_count,
                auto_renew: sub_auto_renew,
                lifecycle_status: sub_lifecycle_status,
                anchor_date: norm_bill_date.or(norm_pstart),
                next_billing_date_override: sub_next_billing,
                cancel_effective_date: sub_cancel_effective,
                commitment_end_date: sub_commitment_end,
                personal_share_ratio: sub_share_ratio,
                notes: if notes.is_empty() {
                    None
                } else {
                    Some(notes.to_string())
                },
                phases: Some(phases_for_sub),
                link_source_ids: vec![source_id.clone()],
                sync_linked_annotations: false,
            }) {
                Ok((sub_row, _)) => {
                    created_sub_id = Some(sub_row.subscription_id);
                }
                Err(fail) => return map_engine_error(&fail.into_report()),
            }
        }

        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut snap) => {
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("created_source_id".into(), json!(source_id));
                    if let Some(sub_id) = created_sub_id {
                        obj.insert("created_subscription_id".into(), json!(sub_id));
                    }
                }
                HttpResponse::json(200, snap)
            }
            Err(resp) => resp,
        }
    })
}
