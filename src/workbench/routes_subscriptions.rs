use serde_json::{json, Value};

use crate::engine;

use super::helpers::{map_engine_error, parse_phases_json, resolve_today_days};
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::snapshot::build_workspace_snapshot_for_today;
use super::state::{with_active, ServerState};

pub(super) fn api_subscription_save(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let subscription_id = body
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let vendor = body["vendor"].as_str().unwrap_or("").trim().to_string();
    if vendor.is_empty() {
        return HttpResponse::error(400, "bad_vendor", "请填写商家或服务名称");
    }
    let billing_cycle_hint = body
        .get("billing_cycle")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("monthly");
    let (default_unit, default_count) =
        crate::subscriptions::cadence_from_billing_cycle(billing_cycle_hint);
    let cadence_unit = body
        .get("cadence_unit")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_unit)
        .to_string();
    let cadence_count = match body.get("cadence_count") {
        None | Some(Value::Null) => default_count,
        Some(v) => match v
            .as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        {
            Some(n) => n,
            None => return HttpResponse::error(400, "bad_cadence_count", "计费周期数格式无效"),
        },
    };
    let currency = body
        .get("currency")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("CNY")
        .to_string();
    let auto_renew = body
        .get("auto_renew")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let lifecycle_status = body
        .get("lifecycle_status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("active")
        .to_string();
    let personal_share_ratio = match body.get("personal_share_ratio") {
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
    let phases = match body.get("phases") {
        None | Some(Value::Null) => None,
        Some(v) => match parse_phases_json(v) {
            Ok(ps) => Some(ps),
            Err(resp) => return resp,
        },
    };
    let link_source_ids: Vec<String> = body
        .get("link_source_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let sync_linked_annotations = body
        .get("sync_linked_annotations")
        .and_then(Value::as_bool)
        .unwrap_or(subscription_id.is_some());
    let today_days = resolve_today_days(Some(req), Some(&body));

    with_active(state, |active| {
        let saved = match engine::save_subscription(engine::SaveSubscriptionRequest {
            vault: active.path.clone(),
            auth: active.auth(),
            subscription_id,
            vendor,
            plan_name: body
                .get("plan_name")
                .and_then(Value::as_str)
                .map(str::to_string),
            account_label: body
                .get("account_label")
                .and_then(Value::as_str)
                .map(str::to_string),
            category: body
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_string),
            currency,
            cadence_unit,
            cadence_count,
            auto_renew,
            lifecycle_status,
            anchor_date: body
                .get("anchor_date")
                .and_then(Value::as_str)
                .map(str::to_string),
            next_billing_date_override: body
                .get("next_billing_date_override")
                .or_else(|| body.get("next_billing_date"))
                .and_then(Value::as_str)
                .map(str::to_string),
            cancel_effective_date: body
                .get("cancel_effective_date")
                .and_then(Value::as_str)
                .map(str::to_string),
            commitment_end_date: body
                .get("commitment_end_date")
                .and_then(Value::as_str)
                .map(str::to_string),
            personal_share_ratio,
            notes: body.get("notes").and_then(Value::as_str).map(str::to_string),
            phases,
            link_source_ids,
            sync_linked_annotations,
        }) {
            Ok((sub, _)) => sub,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };

        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut snap) => {
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("subscription_id".into(), json!(saved.subscription_id));
                }
                HttpResponse::json(200, snap)
            }
            Err(resp) => resp,
        }
    })
}

pub(super) fn api_subscription_status(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let subscription_id = body["subscription_id"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let lifecycle_status = body["lifecycle_status"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if subscription_id.is_empty() {
        return HttpResponse::error(400, "bad_subscription_id", "缺少订阅编号");
    }
    if lifecycle_status.is_empty() {
        return HttpResponse::error(400, "bad_lifecycle_status", "缺少订阅状态");
    }
    let cancel_effective_date = body.get("cancel_effective_date").map(|v| {
        v.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });
    let auto_renew = body.get("auto_renew").and_then(Value::as_bool);
    let today_days = resolve_today_days(Some(req), Some(&body));

    with_active(state, |active| {
        let saved = match engine::update_subscription_status(
            engine::UpdateSubscriptionStatusRequest {
                vault: active.path.clone(),
                auth: active.auth(),
                subscription_id,
                lifecycle_status,
                cancel_effective_date,
                auto_renew,
            },
        ) {
            Ok((sub, _)) => sub,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        match build_workspace_snapshot_for_today(active, false, today_days) {
            Ok(mut snap) => {
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("subscription_id".into(), json!(saved.subscription_id));
                }
                HttpResponse::json(200, snap)
            }
            Err(resp) => resp,
        }
    })
}
