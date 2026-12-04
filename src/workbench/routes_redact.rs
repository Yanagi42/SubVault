use serde_json::{json, Value};

use crate::engine;
use crate::model::EXIT_OK;

use super::helpers::map_engine_error;
use super::http::{parse_json_body, HttpRequest, HttpResponse};
use super::state::{with_active, ServerState};

pub(super) fn api_source_redact(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let source_id = body["source_id"].as_str().unwrap_or("").trim().to_string();
    let terms: Vec<String> = body["redact_terms"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    with_active(state, |active| {
        let rep =
            engine::redact_vault_source_in_memory(&active.path, &source_id, terms, &active.auth());
        if rep.code != EXIT_OK {
            return map_engine_error(&rep);
        }
        let total = rep.body["counts"]["total_redactions"]
            .as_u64()
            .or_else(|| rep.body["total_redactions"].as_u64())
            .unwrap_or(0);
        HttpResponse::json(
            200,
            json!({
                "ok": true,
                "input_kind": rep.body["input_kind"].as_str().unwrap_or("text"),
                "redacted_text": rep.body["redacted_text"].as_str().unwrap_or(""),
                "preview_html": rep.body.get("preview_html").and_then(Value::as_str),
                "counts": rep.body["counts"],
                "total_redactions": total,
                "redacted_lines": rep.body["redacted_lines"],
            }),
        )
    })
}
