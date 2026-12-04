use serde_json::{json, Value};

use crate::engine;

use super::helpers::map_engine_error;
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::routes_evidence::extract_source_text_tuple;
use super::state::{with_active, ServerState};

pub(super) fn api_ai_config_get(state: &ServerState) -> HttpResponse {
    with_active(state, |active| {
        match engine::get_ai_assist_config(&active.path, &active.auth()) {
            Ok(cfg) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "ai_config": cfg.to_public_json(),
                }),
            ),
            Err(fail) => map_engine_error(&fail.into_report()),
        }
    })
}

fn merge_ai_config_from_body(
    existing: &crate::ai_assist::AiAssistConfig,
    body: &Value,
) -> crate::ai_assist::AiAssistConfig {
    let mut cfg = existing.clone();
    if let Some(b) = body.get("enabled").and_then(Value::as_bool) {
        cfg.enabled = b;
    }
    if let Some(url) = body.get("endpoint_url").and_then(Value::as_str) {
        cfg.endpoint_url = crate::ai_assist::normalize_chat_endpoint(url);
    }
    if let Some(m) = body
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
    {
        cfg.model = m.to_string();
    }
    if let Some(b) = body.get("allow_remote").and_then(Value::as_bool) {
        cfg.allow_remote = b;
    }
    if body
        .get("clear_api_key")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        cfg.api_key = None;
    } else if let Some(k) = body
        .get("api_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.api_key = Some(k.to_string());
    }
    cfg
}

pub(super) fn api_ai_config_save(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    with_active(state, |active| {
        let existing =
            engine::get_ai_assist_config(&active.path, &active.auth()).unwrap_or_default();
        let next = merge_ai_config_from_body(&existing, &body);
        if next.enabled {
            if let Err((code, msg)) = crate::ai_assist::validate_config(&next) {
                return HttpResponse::error(400, code, &msg);
            }
        } else if !next.endpoint_url.trim().is_empty() {
            if let Err((code, msg)) = crate::ai_assist::parse_endpoint(&next.endpoint_url) {
                return HttpResponse::error(400, code, &msg);
            }
        }
        match engine::save_ai_assist_config(&active.path, &active.auth(), next) {
            Ok(saved) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "ai_config": saved.to_public_json(),
                }),
            ),
            Err(fail) => map_engine_error(&fail.into_report()),
        }
    })
}

pub(super) fn api_ai_test(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    with_active(state, |active| {
        let existing =
            engine::get_ai_assist_config(&active.path, &active.auth()).unwrap_or_default();
        let mut candidate = merge_ai_config_from_body(&existing, &body);
        candidate.enabled = true;
        match crate::ai_assist::test_connection(&candidate) {
            Ok(res) => HttpResponse::json(200, res),
            Err((code, msg)) => HttpResponse::error(400, code, &msg),
        }
    })
}

pub(super) fn api_source_ai_extract(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
    if source_id.is_empty() {
        return HttpResponse::error(400, "source_id_required", "缺少要识别的账单编号");
    }
    with_active(state, |active| {
        let cfg = match engine::get_ai_assist_config(&active.path, &active.auth()) {
            Ok(c) => c,
            Err(fail) => return map_engine_error(&fail.into_report()),
        };
        if !cfg.enabled {
            return HttpResponse::error(
                400,
                "ai_disabled",
                "AI 辅助识别尚未启用，请先在「备份与核对 → AI 辅助识别」中开启并保存配置",
            );
        }
        let ep = match crate::ai_assist::validate_config(&cfg) {
            Ok(e) => e,
            Err((code, msg)) => return HttpResponse::error(400, code, &msg),
        };
        let (kind, _, display_name, text, _) =
            match extract_source_text_tuple(active, &source_id) {
                Ok(t) => t,
                Err(resp) => return resp,
            };
        if matches!(kind, "pdf_empty" | "pdf_unsupported" | "image" | "binary")
            || text.trim().is_empty()
        {
            return HttpResponse::error(
                400,
                "ai_empty_source_text",
                "该原件没有可供 AI 读取的正文或 OCR 文字，请直接对照左侧原件手动补录",
            );
        }
        match crate::ai_assist::extract_bill_with_ai(&cfg, &display_name, &text) {
            Ok((suggestion, grounding, model_used)) => HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "source_id": source_id,
                    "model": model_used,
                    "is_loopback": ep.is_loopback,
                    "endpoint_kind": if ep.is_loopback { "local" } else { "remote_https" },
                    "suggestion": suggestion.to_json(),
                    "grounding": grounding.to_json(),
                }),
            ),
            Err((code, msg)) => HttpResponse::error(400, code, &msg),
        }
    })
}
