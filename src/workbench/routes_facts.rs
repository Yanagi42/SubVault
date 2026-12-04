use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::engine::{self, Hooks};
use crate::ids;
use crate::model::EXIT_OK;

use super::helpers::{
    map_engine_error, normalize_user_amount, parse_iso_days, resolve_today_days, WORKBENCH_ACTOR_ID,
};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{with_active, ServerState};

pub(super) fn api_source_save(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
    if source_id.is_empty() {
        return HttpResponse::error(400, "source_id_required", "缺少账单编号");
    }

    // Validate amount, currency, and service period upfront before mutating annotations
    let incoming_amt = body
        .get("amount_text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let incoming_cur = body
        .get("currency")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let incoming_pstart = body
        .get("period_start")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let incoming_pend = body
        .get("period_end")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let validated_amount = if let Some(raw_amt) = incoming_amt {
        let Some(norm_amt) = normalize_user_amount(raw_amt) else {
            return HttpResponse::error(400, "bad_amount", "金额格式不正确，例如 29.99 或 98");
        };
        let norm_cur = match incoming_cur {
            Some(raw_cur) => match crate::real_extract::normalize_currency(raw_cur) {
                Some(c) => Some(c),
                None => return HttpResponse::error(400, "bad_currency", "不支持的币种代码"),
            },
            None => None,
        };
        Some((norm_cur, norm_amt))
    } else {
        None
    };

    let validated_period = match (incoming_pstart, incoming_pend) {
        (Some(ps), Some(pe)) => {
            if parse_iso_days(&ps).is_none() || parse_iso_days(&pe).is_none() || ps > pe {
                return HttpResponse::error(
                    400,
                    "bad_period",
                    "服务周期日期无效或开始日期晚于结束日期",
                );
            }
            Some((ps, pe))
        }
        (None, None) => None,
        _ => {
            return HttpResponse::error(
                400,
                "period_requires_both_bounds",
                "服务周期需同时填写开始日期与结束日期",
            );
        }
    };

    let clear_period = body
        .get("clear_period")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let subscription_id_update = body
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let is_addon_update = body.get("is_addon_or_prorated").and_then(Value::as_bool);
    let today_days = resolve_today_days(Some(req), Some(&body));

    with_active(state, |active| {
        let auth = active.auth();

        // 1. Save encrypted user annotation metadata
        let ann_rep = engine::annotate_source(engine::AnnotateRequest {
            vault: active.path.clone(),
            source_id: source_id.clone(),
            vendor: body
                .get("vendor")
                .and_then(Value::as_str)
                .map(str::to_string),
            plan_name: body
                .get("plan_name")
                .and_then(Value::as_str)
                .map(str::to_string),
            account_label: body
                .get("account_label")
                .and_then(Value::as_str)
                .map(str::to_string),
            billing_cycle: body
                .get("billing_cycle")
                .and_then(Value::as_str)
                .map(str::to_string),
            category: body
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_string),
            bill_date: body
                .get("bill_date")
                .and_then(Value::as_str)
                .map(str::to_string),
            notes: body
                .get("notes")
                .and_then(Value::as_str)
                .map(str::to_string),
            asset_kind: body
                .get("asset_kind")
                .and_then(Value::as_str)
                .map(str::to_string),
            warranty_end: body
                .get("warranty_end")
                .and_then(Value::as_str)
                .map(str::to_string),
            license_key: body
                .get("license_key")
                .and_then(Value::as_str)
                .map(str::to_string),
            license_scope: body
                .get("license_scope")
                .and_then(Value::as_str)
                .map(str::to_string),
            reimburse_status: body
                .get("reimburse_status")
                .and_then(Value::as_str)
                .map(str::to_string),
            subscription_id: subscription_id_update,
            is_addon_or_prorated: is_addon_update,
            auth: auth.clone(),
        });
        if ann_rep.code != EXIT_OK {
            return map_engine_error(&ann_rep);
        }

        // 2. Handle amount fact (manual entry OR auditable correction)
        let facts_rep =
            engine::query_facts(&active.path, Some(source_id.clone()), None, auth.clone());
        let existing_facts = facts_rep.body["facts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let existing_amt_fact = existing_facts
            .iter()
            .find(|f| f["fact_type"] == "stated_amount_paid");
        let existing_per_fact = existing_facts
            .iter()
            .find(|f| f["fact_type"] == "stated_service_period");

        if let Some((opt_cur, norm_amt)) = validated_amount {
            if let Some(fact) = existing_amt_fact {
                let cur_amt = fact["value"]["amount_text"].as_str().unwrap_or("");
                let cur_code = fact["value"]["currency"].as_str().unwrap_or("USD");
                let norm_cur = opt_cur.unwrap_or(cur_code);
                if cur_amt != norm_amt || cur_code != norm_cur {
                    let fact_id = fact["fact_id"].as_str().unwrap_or("").to_string();
                    let rev = fact["revision"].as_i64().unwrap_or(1).to_string();
                    let cmd_id = ids::random_id("corr_").unwrap_or_else(|_| "corr_1".into());
                    let corr = engine::correct_fact(engine::CorrectRequest {
                        vault: active.path.clone(),
                        command_id: cmd_id,
                        fact_id,
                        expected_revision: rev,
                        amount_text: norm_amt,
                        currency: Some(norm_cur.to_string()),
                        actor_id: WORKBENCH_ACTOR_ID.into(),
                        auth: auth.clone(),
                        hooks: Hooks::default(),
                    });
                    if corr.code != EXIT_OK {
                        return map_engine_error(&corr);
                    }
                }
            } else {
                let norm_cur = opt_cur.unwrap_or("USD");
                let cmd_id = ids::random_id("manf_").unwrap_or_else(|_| "manf_1".into());
                let rec = engine::record_manual_fact(engine::ManualFactRequest {
                    vault: active.path.clone(),
                    command_id: cmd_id,
                    source_id: source_id.clone(),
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
            }
        }

        // 3. Handle service period fact (update or auditable clear_period)
        if let Some((ps, pe)) = validated_period {
            let changed = existing_per_fact.is_none_or(|f| {
                f["value"]["period_start"].as_str() != Some(ps.as_str())
                    || f["value"]["period_end"].as_str() != Some(pe.as_str())
            });
            if changed {
                let cmd_id = ids::random_id("manp_").unwrap_or_else(|_| "manp_1".into());
                let rec = engine::record_manual_fact(engine::ManualFactRequest {
                    vault: active.path.clone(),
                    command_id: cmd_id,
                    source_id: source_id.clone(),
                    currency: None,
                    amount_text: None,
                    period_start: Some(ps),
                    period_end: Some(pe),
                    actor_id: WORKBENCH_ACTOR_ID.into(),
                    auth,
                });
                if rec.code != EXIT_OK {
                    return map_engine_error(&rec);
                }
            }
        } else if clear_period {
            if let Some(fact) = existing_per_fact {
                let already_cleared = fact["value"]["period_start"].is_null()
                    && fact["value"]["period_end"].is_null();
                if !already_cleared {
                    let cmd_id = ids::random_id("clrp_").unwrap_or_else(|_| "clrp_1".into());
                    let clr = engine::clear_service_period_fact(engine::ClearPeriodRequest {
                        vault: active.path.clone(),
                        command_id: cmd_id,
                        source_id: source_id.clone(),
                        actor_id: WORKBENCH_ACTOR_ID.into(),
                        auth,
                    });
                    if clr.code != EXIT_OK {
                        return map_engine_error(&clr);
                    }
                }
            }
        }

        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(snap) => HttpResponse::json(200, snap),
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_source_reextract(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
    if source_id.is_empty() {
        return HttpResponse::error(400, "source_id_required", "缺少要重新识别的账单编号");
    }

    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        let rep = engine::reextract_source(engine::ReextractRequest {
            vault: active.path.clone(),
            source_id: Some(source_id),
            auth: active.auth(),
        });
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut snap) => {
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("reextract".into(), rep.body);
                }
                HttpResponse::json(200, snap)
            }
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_source_reimburse(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
    let status = body["reimburse_status"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if source_id.is_empty() {
        return HttpResponse::error(400, "source_id_required", "缺少账单编号");
    }
    if !matches!(
        status.as_str(),
        "none" | "pending" | "submitted" | "reimbursed"
    ) {
        return HttpResponse::error(400, "bad_reimburse_status", "无效的报销状态");
    }

    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        let rep = engine::annotate_source(engine::AnnotateRequest {
            vault: active.path.clone(),
            source_id,
            vendor: None,
            plan_name: None,
            account_label: None,
            billing_cycle: None,
            category: None,
            bill_date: None,
            notes: None,
            asset_kind: None,
            warranty_end: None,
            license_key: None,
            license_scope: None,
            reimburse_status: Some(status),
            subscription_id: None,
            is_addon_or_prorated: None,
            auth: active.auth(),
        });
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(snap) => HttpResponse::json(200, snap),
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_source_delete(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut ids: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if let Some(arr) = body.get("source_ids").and_then(Value::as_array) {
        if arr.len() > 500 {
            return HttpResponse::error(400, "too_many_sources", "单次最多批量删除 500 条记录");
        }
        for v in arr {
            let sid = v.as_str().unwrap_or("").trim();
            if !sid.is_empty() && seen.insert(sid.to_string()) {
                ids.push(sid.to_string());
            }
        }
    } else {
        let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
        if !source_id.is_empty() {
            ids.push(source_id);
        }
    }
    if ids.is_empty() {
        return HttpResponse::error(400, "source_id_required", "缺少要移出的记录编号");
    }
    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        let removed = match engine::delete_sources(&active.path, &ids, &active.auth()) {
            Ok(n) => n,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut updated) => {
                if let Some(obj) = updated.as_object_mut() {
                    obj.insert("removed_count".into(), json!(removed));
                }
                HttpResponse::json(200, updated)
            }
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_fact_undo(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let decision_id = body["decision_id"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let expected_revision = body["expected_revision"]
        .as_i64()
        .map(|n| n.to_string())
        .or_else(|| body["expected_revision"].as_str().map(str::to_string))
        .unwrap_or_default();
    if decision_id.is_empty() || expected_revision.is_empty() {
        return HttpResponse::error(400, "missing_fields", "缺少要撤销的修改记录");
    }

    let today_days = resolve_today_days(Some(req), Some(&body));
    with_active(state, |active| {
        let cmd_id = ids::random_id("undo_").unwrap_or_else(|_| "undo_1".into());
        let rep = engine::undo_decision(engine::UndoRequest {
            vault: active.path.clone(),
            command_id: cmd_id,
            decision_id,
            expected_revision,
            actor_id: WORKBENCH_ACTOR_ID.into(),
            auth: active.auth(),
            hooks: Hooks::default(),
        });
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(snap) => HttpResponse::json(200, snap),
            Err(resp) => resp,
        }
    })
}
